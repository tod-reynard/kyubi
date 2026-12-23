// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The media viewer (D301;
//! [ui-and-keyboard.md, Media viewer](../../../../docs/ui-and-keyboard.md#media-viewer)):
//! one image of a panel's messages, or the picture of a person view, over
//! the whole window, with the keys until it closes.
//!
//! Under the image are the ways to answer its message (D303): they and the
//! timeline's keys for them run the timeline's own actions, on the message
//! shown and not on the one selected under the viewer.
//!
//! It asks the panel's own account for the image whole
//! (`Command::ViewImage`) when it shows it and for no other, and the row's
//! preview stands in until the pixels are there. It keeps the message it
//! shows by the interned key of its row, and finds it again among the
//! panel's rows whenever it steps, since a sync may have moved it. Which
//! image is next is the core's `move_selection`, and which scale a step or a
//! click goes to is `kyubi_core::received`'s; where that puts the image is
//! `view_place.rs`.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    Action as _, AnyElement, AppContext as _, Bounds, Context, Div, FocusHandle, Focusable, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, Role, ScrollDelta, ScrollEvent,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity,
    Window, canvas, div, point, prelude::FluentBuilder as _, px, size,
};
use image::RgbaImage;
use kyubi_core::layout::PanelId;
use kyubi_core::navigator::{Step, move_selection};
use kyubi_core::received::{ViewZoom, zoom_clicked, zoom_stepped};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::downloads::FileKey;
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewPixels};
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowContent, RowKey, TimelineRow};
use tokio::sync::oneshot;

use super::Workspace;
use super::emoji_picker::For;
use super::key_tip::Words;
use super::media::file_of;
use super::messages_at::MessagesAt;
use super::motions::{Motions, Scene, Source, Spot, UNSAID, facts_of};
use super::row_actions::Act;
use super::view_place::{Pair, drawn, expected, fit, kept, on_image, zoomed};
use crate::a11y::Pressable as _;
use crate::accounts;
use crate::assets::{Icon, icon};
use crate::picture::{
    Cut, LargeMade, Picture, large_made, paint_made, paint_standing, paint_viewed, viewed_size,
};
use crate::snapshot::ViewerSnap;
use crate::theme::{Tokens, scaled};

/// How far a press may move and still be a click, in pixels.
const CLICK: f32 = 4.;
/// How far a touchpad scrolls for one step of the zoom, in pixels.
const SCROLL: f32 = 50.;
/// The part of the window a key moves the image by.
const PAN: f32 = 0.15;
/// The room left on each side of an image fitted to the window.
const MARGIN: f32 = 12.;

pub mod actions {
    //! The media viewer's actions.
    use gpui::actions;

    actions!(
        media_viewer,
        [
            /// Show the image before this one in the media viewer.
            Previous,
            /// Show the image after this one in the media viewer.
            Next,
            /// Show the media viewer's image a step larger.
            ZoomIn,
            /// Show the media viewer's image a step smaller.
            ZoomOut,
            /// Fit the media viewer's image to the window.
            Fit,
            /// Show one pixel of the media viewer's image for each of the
            /// screen's.
            ActualSize,
            /// Go between the two, as a click on the image does.
            ToggleSize,
            /// Look further left in an image larger than the media viewer.
            PanLeft,
            /// Look further right in an image larger than the media viewer.
            PanRight,
            /// Look further up in an image larger than the media viewer.
            PanUp,
            /// Look further down in an image larger than the media viewer.
            PanDown,
            /// Save the file of the media viewer's image.
            Save,
            /// Ask once more for an image the media viewer could not load.
            Retry,
            /// Play the media viewer's animated image, or pause it.
            PlayPause,
            /// Close the media viewer.
            Close,
        ]
    );
}

/// The key context of the open viewer.
pub(super) const CONTEXT: &str = "MediaViewer";

/// What there is of the image.
enum Shown {
    /// Asked for, and not answered yet.
    Loading,
    /// The image.
    Picture(Rc<Picture>),
    /// It is larger than the viewer shows.
    TooLarge,
    /// The media rules of the room hold it back.
    Held,
    /// It could not be fetched or decoded.
    Failed,
}

impl Shown {
    /// The state's name in a snapshot.
    const fn name(&self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Picture(_) => "shown",
            Self::TooLarge => "too_large",
            Self::Held => "held",
            Self::Failed => "failed",
        }
    }

    /// What stands in the image's place.
    const fn words(&self) -> &'static str {
        match self {
            Self::Loading => "Loading image",
            Self::Picture(_) => "",
            Self::TooLarge => "This image is too large to show here. It can be saved.",
            Self::Held => "The settings hold this image back",
            Self::Failed => "The image could not be loaded",
        }
    }
}

/// An image among a panel's messages, or a person view's one picture, which
/// is no message's.
#[derive(Clone, Copy, PartialEq, Eq)]
struct At {
    row: Option<RowKey>,
    file: FileKey,
}

/// A press on the image: where it began, and the offset it began at.
struct Press {
    from: Point<Pixels>,
    offset: Pair,
    moved: bool,
}

/// The open media viewer.
pub(crate) struct MediaViewer {
    workspace: WeakEntity<Workspace>,
    /// The window's pictures that move, the one shown here among them.
    motions: Rc<Motions>,
    /// The panel whose messages it shows, and its account and room.
    panel: PanelId,
    place: (usize, RoomKey),
    at: At,
    shown: Shown,
    zoom: ViewZoom,
    /// How far the middle of the image is from the middle of the stage.
    offset: Pair,
    /// Where the last frame drew the image's part of the window.
    stage: Rc<Cell<Bounds<Pixels>>>,
    press: Option<Press>,
    /// Whether a press has begun here: the second of a double click that
    /// opened the viewer has not.
    pressed: bool,
    /// Whether a reaction was sent from here, whose question, if it has one,
    /// the panel under the viewer asks.
    reacted: bool,
    /// What a touchpad has scrolled since the last step of the zoom.
    scrolled: f32,
    focus: FocusHandle,
    /// What had the focus when the viewer opened, and gets it back.
    back: Option<FocusHandle>,
    /// Waits for the image. Dropped, it ends the fetch.
    loading: Task<()>,
    _watch: Subscription,
}

/// The message a viewer shows, as its panel has it now.
struct Viewed {
    sender: AnyElement,
    said: String,
    time: Option<String>,
    name: String,
    caption: Option<String>,
    /// The image's place among the panel's, from 1, and how many there are.
    nth: usize,
    count: usize,
    /// The preview the row shows, and the size its sender declares.
    preview: Option<Rc<Picture>>,
    declared: Option<(u32, u32)>,
    /// What it plays as, if it may move.
    scene: Option<Scene>,
    /// The message, where it can be answered from here.
    answered: Option<Answered>,
}

/// A message that can be answered from the viewer.
struct Answered {
    row: TimelineRow,
    /// Whether it takes reactions here too: a thread panel's messages take
    /// none anywhere.
    reacts: bool,
}

/// The image of a row that has one the viewer can show.
fn image_at(row: &TimelineRow) -> Option<At> {
    let file = file_of(row).filter(|file| file.kind == FileKind::Image)?;
    Some(At {
        row: Some(row.key),
        file: file.file,
    })
}

impl Workspace {
    /// Opens the media viewer on the image of `row` in `panel`, over one that
    /// is open already.
    pub(super) fn open_viewer(
        &mut self,
        panel: PanelId,
        row: RowKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let found = self.message_rows(panel).and_then(|(account, room, rows)| {
            let row = rows.iter().find(|r| r.key == row)?;
            Some(((account, room), image_at(row)?))
        });
        self.open_viewer_at(panel, found, window, cx);
    }

    /// Opens the media viewer on `file`, the picture person view `panel`
    /// shows through (account, room) `place`.
    pub(super) fn open_picture(
        &mut self,
        panel: u64,
        place: (usize, RoomKey),
        file: FileKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(panel) = self.panel_numbered(panel) {
            let at = At { row: None, file };
            self.open_viewer_at(panel, Some((place, at)), window, cx);
        }
    }

    fn open_viewer_at(
        &mut self,
        panel: PanelId,
        found: Option<((usize, RoomKey), At)>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close_viewer(window, cx);
        self.status = None;
        // The keys come back to the panel the image is in.
        self.activate_panel(panel.raw(), window, cx);
        let Some((place, at)) = found.filter(|_| self.status.is_none()) else {
            return;
        };
        self.menu = None;
        let answer = self.ask_image(place, at.file);
        let workspace = cx.entity();
        let motions = Rc::clone(&self.motions);
        let viewer = cx.new(|cx| {
            let watch = cx.observe_in(&workspace, window, |this: &mut MediaViewer, ws, w, cx| {
                if this.is_gone(ws.read(cx)) {
                    this.close(w, cx);
                }
            });
            let mut viewer = MediaViewer {
                workspace: workspace.downgrade(),
                motions,
                panel,
                place,
                at,
                shown: Shown::Loading,
                zoom: ViewZoom::Fit,
                offset: (0., 0.),
                stage: Rc::default(),
                press: None,
                pressed: false,
                reacted: false,
                scrolled: 0.,
                focus: cx.focus_handle(),
                back: window.focused(cx),
                loading: Task::ready(()),
                _watch: watch,
            };
            viewer.show(at, answer, window, cx);
            viewer
        });
        window.focus(&viewer.focus_handle(cx), cx);
        self.viewer = Some(viewer);
        self.data_revision += 1;
        cx.notify();
    }

    /// Asks the account at `place` for `file` whole; nothing where it has
    /// stopped.
    fn ask_image(
        &self,
        (account, room): (usize, RoomKey),
        file: FileKey,
    ) -> Option<oneshot::Receiver<PreviewAnswer>> {
        let (done, answer) = oneshot::channel();
        let model = self.accounts.get(account).filter(|m| !m.removed)?;
        let view = Command::ViewImage { file, room, done };
        model.handle.command(view).ok().map(|()| answer)
    }

    /// The images `panel` has loaded, in the order it shows them.
    fn images(&self, panel: PanelId) -> Vec<At> {
        if let Some((_, details)) = self.person_picture(panel) {
            let whole = details.whole.map(|file| At { row: None, file });
            return whole.into_iter().collect();
        }
        self.message_rows(panel)
            .into_iter()
            .flat_map(|(_, _, rows)| rows.iter().filter_map(image_at))
            .collect()
    }

    /// The image a step from `at` in `panel`; none where that is `at` itself,
    /// at either end, or `at` is not among them any more.
    fn image_beside(&self, panel: PanelId, at: At, step: Step) -> Option<At> {
        let images = self.images(panel);
        let place = images.iter().position(|image| *image == at)?;
        let (place, count) = (
            u32::try_from(place).ok()?,
            u32::try_from(images.len()).ok()?,
        );
        let next = move_selection(Some(place), count, step)?;
        let next = *images.get(usize::try_from(next).ok()?)?;
        (next != at).then_some(next)
    }

    /// What there is to say of the image at `at` in `panel` now.
    fn viewed(&self, panel: PanelId, at: At) -> Option<Viewed> {
        let Some(row) = at.row else {
            return self.viewed_person(panel);
        };
        let (account, room, rows) = self.message_rows(panel)?;
        let row = rows.iter().find(|r| r.key == row)?;
        let file = file_of(row)?;
        let images = self.images(panel);
        let caption = match &row.content {
            RowContent::Message { body, .. } if file.captioned => {
                Some(super::rich_rows::plain_body(row, body))
            }
            _ => None,
        };
        let image = row.source.as_deref()?.image;
        let scene = image.map(|image| {
            let source = Source::Image((account, room, image.preview));
            Scene::of(&self.motions, source, facts_of(&image), Spot::Viewer)
        });
        Some(Viewed {
            sender: super::id_draw::name_or_id(&row.sender_name, row.named_by_id())
                .into_any_element(),
            said: accounts::sender_label(row).to_owned(),
            time: row.time.and_then(super::labels::moment),
            name: file.name.to_string(),
            caption,
            nth: images.iter().position(|image| *image == at)? + 1,
            count: images.len(),
            preview: image.and_then(|image| self.preview_picture((account, room, image.preview))),
            declared: image.and_then(|image| image.size),
            scene,
            answered: self
                .messages_at(panel)
                .filter(|_| !self.reads_only(panel))
                .map(|at| Answered {
                    row: row.clone(),
                    reacts: at.thread.is_none(),
                }),
        })
    }

    /// The same of the picture of person view `panel`.
    fn viewed_person(&self, panel: PanelId) -> Option<Viewed> {
        let ((account, person), details) = self.person_picture(panel)?;
        let name = self.person_name(account, person);
        let picture = details.picture;
        Some(Viewed {
            said: name
                .clone()
                .unwrap_or_else(|| accounts::UNNAMED_PERSON.to_owned()),
            sender: match name {
                Some(name) => super::id_draw::name_or_id(&name, false),
                None => super::id_draw::name_or_id(&details.user_id, true),
            }
            .into_any_element(),
            time: None,
            name: "Profile picture".to_owned(),
            caption: None,
            nth: 1,
            count: 1,
            preview: picture
                .and_then(|picture| self.preview_picture((account, person.room, picture))),
            declared: None,
            scene: picture.map(|picture| {
                let source = Source::Image((account, person.room, picture));
                Scene::of(&self.motions, source, UNSAID, Spot::Viewer)
            }),
            answered: None,
        })
    }

    /// The open viewer, for the snapshot.
    pub(super) fn viewer_snap(&self, cx: &gpui::App) -> Option<ViewerSnap> {
        let viewer = self.viewer.as_ref()?.read(cx);
        let images = self.images(viewer.panel);
        Some(ViewerSnap {
            panel: viewer.panel.raw(),
            row: viewer.at.row.map(|row| row.0),
            image: viewer.shown.name(),
            motion: self.motions.state(&Spot::Viewer),
            scale: match viewer.zoom {
                ViewZoom::Fit => None,
                ViewZoom::Scale(scale) => Some(scale),
            },
            nth: images
                .iter()
                .position(|at| *at == viewer.at)
                .map(|at| at + 1),
            count: images.len(),
        })
    }

    /// Closes the viewer, if it is open, and gives the focus back to where it
    /// was.
    pub(super) fn close_viewer(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(viewer) = self.viewer.take() else {
            return;
        };
        // Its picker goes with it.
        self.emoji_picker = None;
        // What took the focus meanwhile keeps it.
        let (had, back) = {
            let viewer = viewer.read(cx);
            (
                viewer.focus.contains_focused(window, cx),
                viewer.back.clone(),
            )
        };
        match back {
            Some(back) if had => window.focus(&back, cx),
            None if had => self.sync_focus(window, cx),
            _ => {}
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether the viewer is open, over what a menu's key or hint mode would
    /// act on. It says so.
    pub(super) fn viewer_covers(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let covers = self.viewer.is_some();
        if covers {
            self.status = Some("Refused: the media viewer is open".into());
            self.data_revision += 1;
            cx.notify();
        }
        covers
    }

    /// Closes the viewer once something it covers has the focus, so that no
    /// key goes to what is not seen.
    pub(super) fn reconcile_viewer(&self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(viewer) = &self.viewer else {
            return;
        };
        let (panel, reacted) = (viewer.read(cx).panel, viewer.read(cx).reacted);
        let asks = self
            .timeline_ui
            .get(&panel.raw())
            .is_some_and(|ui| ui.confirm.is_some() || ui.send_confirm.is_some());
        if reacted && asks {
            // The question must be seen to be answered.
            cx.defer_in(window, Self::close_viewer);
            return;
        }
        if self.emoji_picker.is_some() {
            // It lies over the viewer, and is not drawn there yet when it has
            // just opened.
            return;
        }
        let focus = viewer.read(cx).focus.clone();
        let elsewhere = window
            .focused(cx)
            .is_some_and(|focused| !focus.contains(&focused, window));
        if elsewhere {
            cx.defer_in(window, Self::close_viewer);
        }
    }

    /// The message of the open viewer's image, to be answered, or none, with
    /// the reason in the status line, which the viewer shows too.
    fn viewed_message(&mut self, cx: &mut Context<'_, Self>) -> Option<(MessagesAt, TimelineRow)> {
        let viewer = self.viewer.as_ref()?.read(cx);
        let (panel, row) = (viewer.panel, viewer.at.row);
        if self.refuse_read_only(panel, cx) {
            return None;
        }
        let found = match (self.messages_at(panel), row) {
            (_, None) => Err("Refused: a profile picture is no message"),
            (None, _) => Err("Refused: open the room to answer this message"),
            (Some(at), Some(key)) => self
                .row_of(at, key)
                .map(|row| (at, row.clone()))
                .ok_or("Refused: the message is no longer loaded"),
        };
        match found {
            Ok(found) => Some(found),
            Err(why) => {
                self.refuse(why, cx);
                None
            }
        }
    }

    /// `timeline::Reply` in the viewer: closes it, selects the message of its
    /// image and goes to the composer, which answers it (D303).
    fn reply_to_viewed(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((at, row)) = self.viewed_message(cx) else {
            return;
        };
        self.close_viewer(window, cx);
        self.choose_message(at, row.key, cx);
        if at.thread.is_some() {
            // What is written there answers the thread.
            self.focus_composer_at(at, window, cx);
        } else {
            let here = (at.panel.raw(), at.account, at.room);
            self.act_on(here, Act::Reply, &row, window, cx);
        }
    }

    /// The same of a message that takes reactions here.
    fn viewed_to_react(&mut self, cx: &mut Context<'_, Self>) -> Option<(MessagesAt, TimelineRow)> {
        let found = self.viewed_message(cx)?;
        if found.0.thread.is_some() {
            self.refuse("Refused: a thread's messages take no reactions here", cx);
            return None;
        }
        if let Some(viewer) = &self.viewer {
            viewer.update(cx, |viewer, _| viewer.reacted = true);
        }
        Some(found)
    }

    /// `timeline::React` in the viewer: adds the reaction `key` to the message
    /// of its image, or takes it back.
    fn react_to_viewed(&mut self, key: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some((at, row)) = self.viewed_to_react(cx) {
            let here = (at.panel.raw(), at.account, at.room);
            self.act_on(here, Act::React(key), &row, window, cx);
        }
    }

    /// `timeline::PickReaction` in the viewer: opens the emoji picker over it.
    fn pick_for_viewed(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some((at, row)) = self.viewed_to_react(cx) {
            self.open_emoji_picker(at, For::Reaction(row.key), window, cx);
        }
    }

    /// Moves the open viewer's message to the key it has in a list made anew.
    pub(super) fn carry_viewer(
        &self,
        place: (usize, RoomKey),
        moved: &impl Fn(&mut RowKey),
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(viewer) = &self.viewer {
            viewer.update(cx, |viewer, _| {
                if viewer.place == place
                    && let Some(row) = &mut viewer.at.row
                {
                    moved(row);
                }
            });
        }
    }

    /// Whether the open viewer keeps the keys: it does while its panel is the
    /// focused one. An edit that moves the focus elsewhere closes it.
    pub(super) fn viewer_stays(&self, cx: &gpui::App) -> bool {
        self.viewer
            .as_ref()
            .is_some_and(|viewer| viewer.read(cx).panel == self.layout.focused_panel())
    }
}

impl MediaViewer {
    /// Shows the image at `at`, which `answer` brings; none where the account
    /// was not there to ask.
    fn show(
        &mut self,
        at: At,
        answer: Option<oneshot::Receiver<PreviewAnswer>>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.at = at;
        self.shown = Shown::Loading;
        self.motions.forget(&Spot::Viewer);
        self.zoom = ViewZoom::Fit;
        self.offset = (0., 0.);
        self.press = None;
        self.scrolled = 0.;
        self.loading = cx.spawn_in(window, async move |this, cx| {
            let answer = match answer {
                Some(answer) => answer.await.unwrap_or(PreviewAnswer::Failed),
                None => PreviewAnswer::Failed,
            };
            let shown = match answer {
                // What stands in stays until the image can be drawn, so that
                // no frame is without either (B246).
                PreviewAnswer::Loaded(pixels) => {
                    let own = (pixels.width, pixels.height);
                    if let Some(moves) = pixels.moves {
                        let _closed = this.update(cx, |this, cx| this.learn(moves, cx));
                    }
                    let Ok(size) = this.update_in(cx, |this, window, _| this.first(own, window))
                    else {
                        return;
                    };
                    cx.background_executor()
                        .spawn(async move { ready(pixels, size) })
                        .await
                        .map_or(Shown::Failed, |made| {
                            Shown::Picture(Rc::new(Picture::large_at(made)))
                        })
                }
                PreviewAnswer::Held => Shown::Held,
                PreviewAnswer::TooLarge => Shown::TooLarge,
                PreviewAnswer::Failed | PreviewAnswer::Refused => Shown::Failed,
            };
            let _closed = this.update(cx, |this, cx| {
                this.shown = shown;
                this.tell(cx);
            });
        });
        cx.notify();
    }

    /// Has the workspace remember whether the image at hand moves.
    fn learn(&self, moves: bool, cx: &gpui::App) {
        let Some(workspace) = self.workspace.upgrade() else {
            return;
        };
        let viewed = workspace.read(cx).viewed(self.panel, self.at);
        if let Some(scene) = viewed.and_then(|viewed| viewed.scene) {
            scene.learn(moves);
        }
    }

    /// Plays the image, or pauses it. One that does not move is left alone.
    fn play_pause(&self, cx: &mut Context<'_, Self>) {
        let _closed = self.workspace.update(cx, |ws, cx| {
            let scene = ws.viewed(self.panel, self.at).and_then(|v| v.scene);
            let done = match scene {
                Some(scene) if matches!(self.shown, Shown::Picture(_)) => scene.press(),
                _ => Err("Refused: the image is not loaded"),
            };
            ws.status = done.err().map(Into::into);
            ws.data_revision += 1;
            cx.notify();
        });
        cx.notify();
    }

    /// The size to make an image of `own` pixels at for its first frame, in
    /// which it is fitted: that of the stage as it is, or as good as the
    /// whole window before the stage was drawn. Another size is made once it
    /// is drawn at one, and this one stands in for it.
    fn first(&self, own: (u32, u32), window: &Window) -> (u32, u32) {
        let mut stage = self.stage.get();
        if stage.is_empty() {
            stage.size = window.viewport_size();
        }
        let at = image_bounds(own, ViewZoom::Fit, (0., 0.), stage, window);
        viewed_size(own, at, window).unwrap_or(own)
    }

    /// Draws again, and moves the revision a waiting script looks at.
    fn tell(&self, cx: &mut Context<'_, Self>) {
        let _closed = self.workspace.update(cx, |ws, cx| {
            ws.data_revision += 1;
            cx.notify();
        });
        cx.notify();
    }

    /// Whether the image is no longer the message's, as after it is deleted
    /// or its account is removed. A message that has only left the loaded
    /// rows is still shown.
    fn is_gone(&self, ws: &Workspace) -> bool {
        let Some(row) = self.at.row else {
            // A person view's, whose picture may have changed.
            return ws.accounts.get(self.place.0).is_none_or(|m| m.removed)
                || !ws.images(self.panel).contains(&self.at);
        };
        let Some((account, _, rows)) = ws.message_rows(self.panel) else {
            return true;
        };
        let row = rows.iter().find(|r| r.key == row);
        ws.accounts.get(account).is_none_or(|m| m.removed)
            || row.is_some_and(|row| image_at(row) != Some(self.at))
    }

    fn close(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.ask(Workspace::close_viewer, window, cx);
    }

    /// Has the workspace do `what`, once it can read this viewer again.
    fn ask(
        &self,
        what: impl FnOnce(&mut Workspace, &mut Window, &mut Context<'_, Workspace>) + 'static,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let workspace = self.workspace.clone();
        window.defer(cx, move |window, cx| {
            let _gone = workspace.update(cx, |ws, cx| what(ws, window, cx));
        });
    }

    fn step(&mut self, step: Step, window: &Window, cx: &mut Context<'_, Self>) {
        let (panel, place, at) = (self.panel, self.place, self.at);
        let next = self.workspace.update(cx, |ws, _| {
            let next = ws.image_beside(panel, at, step)?;
            Some((next, ws.ask_image(place, next.file)))
        });
        if let Ok(Some((next, answer))) = next {
            self.show(next, answer, window, cx);
            self.tell(cx);
        }
    }

    /// Saves the image's file, or gives it up while it is being fetched.
    fn save(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(row) = self.at.row else {
            let _closed = self.workspace.update(cx, |ws, cx| {
                ws.say("Refused: only the file of a message can be saved", cx);
            });
            return;
        };
        let save = super::media::actions::Save {
            panel: Some(self.panel.raw()),
            row: Some(row.0),
            path: None,
        };
        window.dispatch_action(Box::new(save), cx);
    }

    fn retry(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if !matches!(self.shown, Shown::Failed) {
            return;
        }
        let (place, at) = (self.place, self.at);
        if let Ok(answer) = self
            .workspace
            .update(cx, |ws, _| ws.ask_image(place, at.file))
        {
            self.show(at, answer, window, cx);
            self.tell(cx);
        }
    }

    /// The image's pixels a side, and the stage it was last drawn in; none
    /// until it is there.
    fn drawn_in(&self) -> Option<((u32, u32), Pair)> {
        let Shown::Picture(picture) = &self.shown else {
            return None;
        };
        let stage = self.stage.get().size;
        Some((
            picture.dimensions(),
            (stage.width.into(), stage.height.into()),
        ))
    }

    /// The size of what stands in for an image that is not there yet.
    fn standing(&self, cx: &gpui::App) -> Option<(u32, u32)> {
        let workspace = self.workspace.upgrade()?;
        let viewed = workspace.read(cx).viewed(self.panel, self.at)?;
        let preview = viewed.preview?;
        Some(expected(viewed.declared, preview.dimensions()))
    }

    /// `at` from the middle of the stage.
    fn off_middle(&self, at: Point<Pixels>) -> Pair {
        let from = at - self.stage.get().center();
        (from.x.into(), from.y.into())
    }

    /// Goes to the zoom `to` gives for the scale shown and the one that fits,
    /// keeping what is under `pointer`, or in the middle, where it is.
    fn zoom_to(
        &mut self,
        pointer: Option<Point<Pixels>>,
        to: impl FnOnce(u32, u32) -> ViewZoom,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((image, stage)) = self.drawn_in() else {
            return;
        };
        let display = window.scale_factor();
        let fitted = fitting(image, stage, display);
        let from = scale_of(self.zoom, fitted);
        self.zoom = to(from, fitted);
        let scale = scale_of(self.zoom, fitted);
        let pointer = pointer.map_or((0., 0.), |at| self.off_middle(at));
        self.offset = kept(
            zoomed(self.offset, pointer, from, scale),
            drawn(image, scale, display),
            stage,
        );
        self.tell(cx);
    }

    fn zoom_by(
        &mut self,
        closer: bool,
        pointer: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.zoom_to(
            pointer,
            |from, fitted| zoom_stepped(from, fitted, closer),
            window,
            cx,
        );
    }

    fn toggle_size(
        &mut self,
        pointer: Option<Point<Pixels>>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let zoom = self.zoom;
        self.zoom_to(pointer, |_, fitted| zoom_clicked(zoom, fitted), window, cx);
    }

    /// Moves the image to `offset`, as far as it goes.
    fn move_to(&mut self, offset: Pair, window: &Window, cx: &mut Context<'_, Self>) {
        let Some((image, stage)) = self.drawn_in() else {
            return;
        };
        let display = window.scale_factor();
        let scale = scale_of(self.zoom, fitting(image, stage, display));
        self.offset = kept(offset, drawn(image, scale, display), stage);
        cx.notify();
    }

    /// Looks further by a part of the stage: `across` to the right and `down`.
    fn pan(&mut self, across: f32, down: f32, window: &Window, cx: &mut Context<'_, Self>) {
        let stage = self.stage.get().size;
        let offset = (
            f32::from(stage.width).mul_add(-across * PAN, self.offset.0),
            f32::from(stage.height).mul_add(-down * PAN, self.offset.1),
        );
        self.move_to(offset, window, cx);
    }

    fn pressed(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        window.focus(&self.focus, cx);
        if event.click_count > 1 && !self.pressed {
            return;
        }
        self.pressed = true;
        self.press = Some(Press {
            from: event.position,
            offset: self.offset,
            moved: false,
        });
    }

    fn dragged(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(press) = &mut self.press else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.press = None;
            return;
        }
        let by = event.position - press.from;
        let (across, down): Pair = (by.x.into(), by.y.into());
        press.moved |= across.abs().max(down.abs()) > CLICK;
        if press.moved {
            let offset = (press.offset.0 + across, press.offset.1 + down);
            self.move_to(offset, window, cx);
        }
    }

    /// Ends a press. One that did not move is a click: on the image it goes
    /// between the two sizes, and beside it it closes the viewer.
    fn released(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(press) = self.press.take() else {
            return;
        };
        if press.moved {
            return;
        }
        let image = match &self.shown {
            Shown::Picture(picture) => Some(picture.dimensions()),
            Shown::Loading => self.standing(cx),
            _ => None,
        };
        let on = image.is_some_and(|image| {
            let stage = self.stage.get().size;
            let stage = (stage.width.into(), stage.height.into());
            let display = window.scale_factor();
            let scale = scale_of(self.zoom, fitting(image, stage, display));
            let size = drawn(image, scale, display);
            on_image(self.off_middle(event.position), self.offset, size)
        });
        if on {
            self.toggle_size(Some(event.position), window, cx);
        } else {
            self.close(window, cx);
        }
    }

    /// Zooms round the pointer: a step for each notch of a wheel, and for
    /// each [`SCROLL`] a touchpad scrolls.
    fn wheel(&mut self, event: &ScrollEvent, window: &Window, cx: &mut Context<'_, Self>) {
        self.scrolled += match event.delta {
            ScrollDelta::Lines(lines) if lines.y == 0. => 0.,
            ScrollDelta::Lines(lines) => SCROLL.copysign(lines.y),
            ScrollDelta::Pixels(by) => f32::from(by.y),
        };
        if self.scrolled.abs() >= SCROLL {
            let closer = self.scrolled > 0.;
            self.scrolled = 0.;
            self.zoom_by(closer, Some(event.position), window, cx);
        }
    }

    /// The part of the window the image is drawn in, with its preview in the
    /// place of one that is not there yet.
    fn render_stage(
        &self,
        viewed: Option<&Viewed>,
        t: &Tokens,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        // The image, or what stands in, and the size it is drawn as.
        let (standing, picture) = match &self.shown {
            Shown::Picture(picture) => (false, Some((Rc::clone(picture), picture.dimensions()))),
            Shown::Loading => {
                let preview = viewed.and_then(|v| Some((v.preview.clone()?, v.declared)));
                let sized = preview.map(|(preview, declared)| {
                    let size = expected(declared, preview.dimensions());
                    (preview, size)
                });
                (true, sized)
            }
            _ => (false, None),
        };
        let words = picture.is_none().then(|| self.shown.words());
        let failed = matches!(self.shown, Shown::Failed);
        let stage = Rc::clone(&self.stage);
        let (zoom, offset) = (self.zoom, self.offset);
        let scene = viewed.and_then(|v| v.scene.clone());
        let moves = scene.as_ref().map_or_default(Scene::marks);
        div()
            .id("media-viewer-stage")
            .debug_selector(|| "media-viewer-stage".to_owned())
            .role(Role::Image)
            .aria_label(match &self.shown {
                Shown::Picture(_) if moves.badge || moves.moving => "Animated image",
                Shown::Picture(_) => "Image",
                other => other.words(),
            })
            .accessibility_id("kyubi.media_viewer.image")
            .relative()
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(scaled(8.))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::pressed))
            .on_mouse_move(cx.listener(|this, event, w, cx| this.dragged(event, w, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::released))
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.press = None),
            )
            .on_scroll(cx.listener(|this, event, w, cx| this.wheel(event, w, cx)))
            .child(
                canvas(
                    move |bounds, _, _| stage.set(bounds),
                    move |bounds, (), window, cx| {
                        if let Some((picture, image)) = &picture {
                            let at = image_bounds(*image, zoom, offset, bounds, window);
                            if standing {
                                paint_standing(picture, at, window);
                            } else if let Some(frame) =
                                scene.as_ref().and_then(|s| s.frame(at, false, window, cx))
                            {
                                paint_made(frame, Cut::Square, at, window);
                            } else {
                                paint_viewed(picture, at, window, cx);
                            }
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .children(words.map(|words| div().text_color(t.text_muted).child(words)))
            .when(failed, |d| {
                d.child(
                    div()
                        .id("media-viewer-retry")
                        .role(Role::Button)
                        .aria_label("Try again")
                        // The press is the button's, and not the stage's.
                        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                        .pressable(
                            "kyubi.media_viewer.retry",
                            cx.listener(|this, _, w, cx| this.retry(w, cx)),
                        )
                        .cursor_pointer()
                        .px(scaled(10.))
                        .py(scaled(4.))
                        .rounded(scaled(3.))
                        .border_1()
                        .border_color(t.border)
                        .child("Try again"),
                )
            })
            .into_any_element()
    }

    /// A button of the viewer, drawn by the caller.
    fn button(
        id: &str,
        label: &'static str,
        action: Box<dyn gpui::Action>,
        ws: &Workspace,
        focus: &FocusHandle,
    ) -> gpui::Stateful<Div> {
        let selector = format!("media-viewer-{id}");
        let tipped = action.boxed_clone();
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .role(Role::Button)
            .aria_label(label)
            .tooltip(
                ws.key_tip_in(Words::say(label), vec![focus.clone()], move |_| {
                    vec![tipped.boxed_clone()]
                }),
            )
            .pressable(format!("kyubi.media_viewer.{id}"), move |_, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx);
            })
            .cursor_pointer()
    }

    /// A side of the viewer: a button as high as the window that goes to the
    /// next image that way, or nothing where there is none.
    fn render_side(
        &self,
        there: bool,
        (id, label, which): (&'static str, &'static str, Icon),
        action: Box<dyn gpui::Action>,
        ws: &Workspace,
        t: &Tokens,
    ) -> AnyElement {
        let side = |d: Div| d.flex_none().w(scaled(44.)).h_full();
        if !there {
            return side(div()).into_any_element();
        }
        let hover = t.hover;
        Self::button(id, label, action, ws, &self.focus)
            .flex_none()
            .w(scaled(44.))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .hover(move |d| d.bg(hover))
            .child(icon(which, 20.).text_color(t.text_muted))
            .into_any_element()
    }

    /// What answers the message under its image: a reply, the reactions it
    /// has, the quick ones it has not, and the emoji picker (D303).
    fn render_answers(&self, answered: &Answered, ws: &Workspace, t: &Tokens) -> AnyElement {
        let Answered { row, reacts } = answered;
        let (hover, text) = (t.hover, t.text);
        let named = |id, label, which, action| {
            Self::button(id, label, action, ws, &self.focus)
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(6.))
                .px(scaled(8.))
                .py(scaled(4.))
                .rounded(scaled(3.))
                .text_color(t.text_muted)
                .hover(move |d| d.bg(hover).text_color(text))
                .child(icon(which, 15.).text_color(t.text_muted))
                .child(label)
        };
        let panel = self.panel.raw();
        let pills = row.reactions.iter().enumerate().map(|(i, reaction)| {
            let react = accounts::React {
                key: reaction.key.clone(),
            };
            ws.reaction_pill(panel, row, i, reaction)
                .debug_selector(move || format!("media-viewer-reaction-{}", i + 1))
                .pressable(
                    format!("kyubi.media_viewer.reaction.{}", i + 1),
                    move |_, window, cx| window.dispatch_action(react.boxed_clone(), cx),
                )
        });
        let has = |key: &str| row.reactions.iter().any(|r| same_emoji(&r.key, key));
        let quick = accounts::QUICK_REACTIONS
            .iter()
            .filter(|quick| !has(quick.reaction))
            .map(|quick| {
                let react = accounts::React {
                    key: quick.reaction.to_owned(),
                };
                let id = quick.name.to_lowercase().replace(' ', "_");
                Self::button(&id, quick.name, Box::new(react), ws, &self.focus)
                    .flex_none()
                    .px(scaled(7.))
                    .py(scaled(3.))
                    .rounded_full()
                    .hover(move |d| d.bg(hover))
                    .text_size(scaled(14.))
                    .child(crate::emoji::reaction_key(quick.reaction.to_owned()))
            });
        let reactions = reacts.then(|| {
            div()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(5.))
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .gap(scaled(5.))
                        .children(pills.map(gpui::Styled::flex_none)),
                )
                .children(quick)
                .child(
                    // One item, so that the open picker's line adds no gap
                    // and moves no button.
                    div()
                        .flex_none()
                        .flex()
                        .flex_row()
                        .child(named(
                            "react",
                            "React",
                            Icon::React,
                            Box::new(accounts::PickReaction),
                        ))
                        .children(ws.render_emoji_picker(panel, true)),
                )
        });
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(scaled(10.))
            .px(scaled(12.))
            .py(scaled(5.))
            .border_t_1()
            .border_color(t.divider)
            .bg(t.overlay)
            .child(named(
                "reply",
                "Reply",
                Icon::Reply,
                Box::new(accounts::Reply),
            ))
            .children(reactions)
            .into_any_element()
    }

    /// Who sent the image and its name, then where it is among the others
    /// and what can be done with it.
    fn render_head(
        &self,
        viewed: Option<Viewed>,
        display: f32,
        ws: &Workspace,
        t: &Tokens,
    ) -> AnyElement {
        let small = |which, id, label, action: Box<dyn gpui::Action>| {
            let (hover, colour) = (t.hover, t.text_muted);
            Self::button(id, label, action, ws, &self.focus)
                .flex_none()
                .p(scaled(6.))
                .rounded(scaled(3.))
                .hover(move |d| d.bg(hover))
                .child(icon(which, 16.).text_color(colour))
        };
        let muted = |text: String| {
            div()
                .flex_none()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(text)
        };
        let scale = self
            .drawn_in()
            .map(|(image, stage)| scale_of(self.zoom, fitting(image, stage, display)));
        let step = ws.saving((self.place.0, self.place.1, self.at.file));
        let marks = viewed
            .as_ref()
            .and_then(|v| v.scene.as_ref())
            .map(Scene::marks);
        let marks = marks.filter(|_| matches!(self.shown, Shown::Picture(_)));
        let play = marks
            .filter(|marks| marks.badge || marks.moving)
            .map(|marks| {
                let (which, label) = if marks.moving {
                    (Icon::Pause, "Pause animation")
                } else {
                    (Icon::Play, "Play animation")
                };
                small(which, "play_pause", label, Box::new(actions::PlayPause))
            });
        let count = viewed
            .as_ref()
            .filter(|v| v.count > 1)
            .map(|v| format!("{} of {}", v.nth, v.count));
        let of_message = viewed.map(|v| {
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(10.))
                .child(
                    div()
                        .flex_none()
                        .max_w(scaled(260.))
                        .truncate()
                        .child(v.sender),
                )
                .children(v.time.map(muted))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(v.name)),
                )
        });
        let save = self.at.row.map(|row| {
            ws.save_button(
                self.panel.raw(),
                row,
                step,
                "kyubi.media_viewer.save".to_owned(),
                self.focus.clone(),
                Box::new(actions::Save),
            )
        });
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .px(scaled(12.))
            .py(scaled(5.))
            .border_b_1()
            .border_color(t.divider)
            .bg(t.overlay)
            .children(of_message)
            .children(count.map(muted))
            .children(play)
            .child(small(
                Icon::Minus,
                "zoom_out",
                "Zoom out",
                Box::new(actions::ZoomOut),
            ))
            .child(
                Self::button(
                    "toggle_size",
                    "Fit or actual size",
                    Box::new(actions::ToggleSize),
                    ws,
                    &self.focus,
                )
                .flex_none()
                .w(scaled(44.))
                .text_center()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(scale.map_or_else(String::new, |s| format!("{} %", s.div_ceil(10)))),
            )
            .child(small(
                Icon::Plus,
                "zoom_in",
                "Zoom in",
                Box::new(actions::ZoomIn),
            ))
            .children(save)
            .child(small(
                Icon::Close,
                "close",
                "Close",
                Box::new(actions::Close),
            ))
            .into_any_element()
    }
}

/// Whether two reactions are one emoji. Some clients send it without the
/// selector that asks for its picture.
fn same_emoji(a: &str, b: &str) -> bool {
    a.trim_end_matches('\u{fe0f}') == b.trim_end_matches('\u{fe0f}')
}

/// The scale `zoom` shows, where `fitted` is the one that fits.
const fn scale_of(zoom: ViewZoom, fitted: u32) -> u32 {
    match zoom {
        ViewZoom::Fit => fitted,
        ViewZoom::Scale(scale) => scale,
    }
}

/// The scale at which `stage` holds the whole image and a margin round it.
fn fitting(image: (u32, u32), stage: Pair, display: f32) -> u32 {
    let held = |side: f32| (side - 2. * MARGIN).max(side / 2.);
    fit(image, (held(stage.0), held(stage.1)), display)
}

/// The picture of `pixels`, made at `size`; none where they are not as many
/// as they say.
fn ready(pixels: PreviewPixels, size: (u32, u32)) -> Option<LargeMade> {
    let image = RgbaImage::from_raw(pixels.width, pixels.height, pixels.rgba)?;
    Some(large_made(image, size))
}

/// Where an image of `image` pixels is drawn in `stage`, from a whole device
/// pixel, so that at one for one none falls between two.
fn image_bounds(
    image: (u32, u32),
    zoom: ViewZoom,
    offset: Pair,
    stage: Bounds<Pixels>,
    window: &Window,
) -> Bounds<Pixels> {
    let display = window.scale_factor();
    let held: Pair = (stage.size.width.into(), stage.size.height.into());
    let of = drawn(
        image,
        scale_of(zoom, fitting(image, held, display)),
        display,
    );
    let offset = kept(offset, of, held);
    let middle = stage.center();
    let whole = |at: f32| px((at * display).round() / display);
    Bounds {
        origin: point(
            whole(f32::from(middle.x) + offset.0 - of.0 / 2.),
            whole(f32::from(middle.y) + offset.1 - of.1 / 2.),
        ),
        size: size(px(of.0), px(of.1)),
    }
}

impl Focusable for MediaViewer {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for MediaViewer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let Some(workspace) = self.workspace.upgrade() else {
            return div().into_any_element();
        };
        let ws = workspace.read(cx);
        let t = ws.tokens.clone();
        let viewed = ws.viewed(self.panel, self.at);
        let beside = |step| ws.image_beside(self.panel, self.at, step).is_some();
        let label = match &viewed {
            Some(v) => format!("Image from {}, {} of {}", v.said, v.nth, v.count),
            None => "Image".to_owned(),
        };
        let under = [
            viewed.as_ref().and_then(|v| v.caption.clone()),
            ws.status.as_ref().map(ToString::to_string),
        ];
        let previous = self.render_side(
            beside(Step::Prev),
            ("previous", "Previous image", Icon::ChevronLeft),
            Box::new(actions::Previous),
            ws,
            &t,
        );
        let next = self.render_side(
            beside(Step::Next),
            ("next", "Next image", Icon::ChevronRight),
            Box::new(actions::Next),
            ws,
            &t,
        );
        let cover: Hsla = t.background;
        let stage = self.render_stage(viewed.as_ref(), &t, cx);
        let ws = workspace.read(cx);
        let answers = viewed
            .as_ref()
            .and_then(|v| v.answered.as_ref())
            .map(|answered| self.render_answers(answered, ws, &t));
        // A press beside the open picker closes it, and does no more.
        let picking = ws.emoji_picker.is_some();
        let head = self.render_head(viewed, window.scale_factor(), ws, &t);
        let under = under.into_iter().flatten().map(|text| {
            div()
                .flex_none()
                .max_h(scaled(96.))
                .overflow_hidden()
                .px(scaled(16.))
                .py(scaled(6.))
                .text_center()
                .child(crate::emoji::text(text))
        });
        div()
            .id("media-viewer")
            .role(Role::Dialog)
            .aria_label(label)
            .accessibility_id("kyubi.media_viewer")
            .debug_selector(|| "media-viewer".to_owned())
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .absolute()
            .inset_0()
            .child(crate::paint::overlay_mark())
            .occlude()
            .flex()
            .flex_col()
            .bg(cover)
            .text_color(t.text)
            .text_size(scaled(13.))
            .on_action(
                cx.listener(|this, _: &actions::Previous, w, cx| this.step(Step::Prev, w, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::Next, w, cx| this.step(Step::Next, w, cx)))
            .on_action(cx.listener(|this, _: &actions::ZoomIn, w, cx| {
                this.zoom_by(true, None, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ZoomOut, w, cx| {
                this.zoom_by(false, None, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Fit, w, cx| {
                this.zoom_to(None, |_, _| ViewZoom::Fit, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ActualSize, w, cx| {
                this.zoom_to(None, |_, _| ViewZoom::Scale(1000), w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleSize, w, cx| {
                this.toggle_size(None, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::PanLeft, w, cx| this.pan(-1., 0., w, cx)))
            .on_action(cx.listener(|this, _: &actions::PanRight, w, cx| this.pan(1., 0., w, cx)))
            .on_action(cx.listener(|this, _: &actions::PanUp, w, cx| this.pan(0., -1., w, cx)))
            .on_action(cx.listener(|this, _: &actions::PanDown, w, cx| this.pan(0., 1., w, cx)))
            .on_action(cx.listener(|this, _: &actions::Save, w, cx| this.save(w, cx)))
            .on_action(cx.listener(|this, _: &actions::Retry, w, cx| this.retry(w, cx)))
            .on_action(cx.listener(|this, _: &actions::PlayPause, _, cx| this.play_pause(cx)))
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| this.close(w, cx)))
            .on_action(cx.listener(|this, _: &accounts::Reply, w, cx| {
                this.ask(Workspace::reply_to_viewed, w, cx);
            }))
            .on_action(cx.listener(|this, react: &accounts::React, w, cx| {
                let key = react.key.clone();
                this.ask(|ws, w, cx| ws.react_to_viewed(key, w, cx), w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::PickReaction, w, cx| {
                this.ask(Workspace::pick_for_viewed, w, cx);
            }))
            .child(head)
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(previous)
                    .child(stage)
                    .child(next),
            )
            .children(under)
            .children(answers)
            .when(picking, |d| d.child(div().absolute().inset_0().occlude()))
            .into_any_element()
    }
}
