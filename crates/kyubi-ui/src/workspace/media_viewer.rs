// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The media viewer (D301;
//! [ui-and-keyboard.md, Media viewer](../../../../docs/ui-and-keyboard.md#media-viewer)):
//! one image, text file or video of a panel's messages, or the picture of a
//! person view, over the whole window, with the keys until it closes. What a
//! text file is drawn as is in `text_page.rs`, and how a video plays in
//! `player_page.rs`.
//!
//! Under the image are the ways to answer its message (D303): they and the
//! timeline's keys for them run the timeline's own actions, on the message
//! shown and not on the one selected under the viewer.
//!
//! It asks the panel's own account for the image whole
//! (`Command::ViewImage`) when it shows it and for no other, and the row's
//! preview stands in until the pixels are there; a text file it asks for with
//! `Command::ViewText`, and a video with `Command::PlayFile` when it is opened
//! or played, and not when it is stepped to. It keeps the message it
//! shows by the interned key of its row, and finds it again among the
//! panel's rows whenever it steps, since a sync may have moved it. Which
//! image is next is the core's `move_selection`, and which scale a step or a
//! click goes to is `kyubi_core::received`'s; where that puts the image is
//! `view_place.rs`.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::{Arc, Weak};

use gpui::{
    Action as _, AnyElement, AppContext as _, Bounds, Context, Div, FocusHandle, Focusable, Hsla,
    InteractiveElement as _, IntoElement, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ParentElement as _, Pixels, Point, Render, Role, ScrollDelta, ScrollEvent,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity,
    Window, canvas, div, fill, point, prelude::FluentBuilder as _, px, size,
};
use image::RgbaImage;
use kyubi_core::layout::PanelId;
use kyubi_core::navigator::{Step, move_selection};
use kyubi_core::received::{ViewZoom, zoom_clicked, zoom_stepped};
use kyubi_core::text_file::TextClaim;
use kyubi_decoder::Palette;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::downloads::{FileKey, NotFetched};
use kyubi_matrix::account::drawings::{CodeText, DrawnAs};
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewPixels};
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowContent, RowKey, TimelineRow};
use kyubi_matrix::account::streams::Streamed;
use kyubi_matrix::account::texts::{NoText, WholeText};
use kyubi_player::NotPlayed;
use tokio::sync::oneshot;

use super::Workspace;
use super::badges::Badged as _;
use super::emoji_picker::For;
use super::key_tip::Words;
use super::media::file_of;
use super::messages_at::MessagesAt;
use super::motions::{Motions, Scene, Source, Spot, UNSAID, facts_of};
use super::player_page::{self, Play};
use super::previews::Place;
use super::rich_rows::document;
use super::row_actions::Act;
use super::text_page::{self, Go, Page, Width};
use super::texts::claims_text;
use super::view_place::{Pair, drawn, expected, fit, kept, on_image, zoomed};
use super::whole_time::{self, SENT};
use crate::a11y::Pressable as _;
use crate::accounts;
use crate::assets::{Icon, icon};
use crate::picture::{
    Cut, LargeMade, Picture, large_made, paint_made, paint_standing, paint_viewed, viewed_size,
};
use crate::snapshot::ViewerSnap;
use crate::theme::shape::Depth as _;
use crate::theme::{OUTLINE, PILL, RADIUS_CONTROL, RADIUS_SMALL, Tokens, scaled, spaced};

/// How far a press may move and still be a click, in pixels.
const CLICK: f32 = 4.;
/// How far a touchpad scrolls for one step of the zoom, in pixels.
const SCROLL: f32 = 50.;
/// The part of the window a key moves the image by.
const PAN: f32 = 0.15;
/// The room left on each side of an image fitted to the window.
const MARGIN: f32 = 12.;
/// The width of each side of the viewer, which steps to the next file.
pub(super) const SIDE: f32 = 44.;

pub mod actions {
    //! The media viewer's actions.
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds an integer"
    )]

    use gpui::{Action, actions};
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open a link of the document in the media viewer, as a link of the
    /// message with the file opens.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media_viewer)]
    pub struct OpenLink {
        /// The link's place among the document's, from 0.
        #[serde(default)]
        pub link: usize,
        /// Whether to ask which browser, whatever the settings say.
        #[serde(default)]
        pub ask: bool,
    }

    /// Jump to a tenth of the media viewer's video.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media_viewer)]
    pub struct JumpToTenth {
        /// Which one, from 0, the start, to 9.
        #[serde(default)]
        pub tenth: u8,
    }

    actions!(
        media_viewer,
        [
            /// Play the media viewer's video, or pause it.
            TogglePlay,
            /// Jump 5 seconds back in the media viewer's video.
            JumpBack,
            /// Jump 5 seconds on in the media viewer's video.
            JumpForward,
            /// Go back to where the media viewer's video was before a jump to
            /// a part that is still loading.
            ReturnFromJump,
            /// Stop the media viewer's video and show the picture before.
            PreviousPicture,
            /// Stop the media viewer's video and show the next picture.
            NextPicture,
            /// Make the media viewer's video louder.
            Louder,
            /// Make the media viewer's video quieter.
            Quieter,
            /// Turn the sound of the media viewer's video off, or on.
            ToggleMute,
            /// Show the image, text file or video before this one in the media
            /// viewer.
            Previous,
            /// Show the image, text file or video after this one in the media
            /// viewer.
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
            /// Look further up in what is larger than the media viewer: an
            /// image, or a text file by a few lines.
            PanUp,
            /// Look further down in what is larger than the media viewer: an
            /// image, or a text file by a few lines.
            PanDown,
            /// Go a page up in the media viewer's text file.
            PageUp,
            /// Go a page down in the media viewer's text file.
            PageDown,
            /// Go half a page up in the media viewer's text file.
            HalfPageUp,
            /// Go half a page down in the media viewer's text file.
            HalfPageDown,
            /// Go to the beginning of the media viewer's text file.
            Top,
            /// Go to the end of the media viewer's text file.
            Bottom,
            /// Copy the text of the media viewer's file, all of it.
            CopyText,
            /// Show the source of the media viewer's Markdown file, or the
            /// document again.
            ToggleSource,
            /// Save the file the media viewer shows.
            Save,
            /// Close the media viewer and show what the image's file gives
            /// away.
            ShowDetails,
            /// Ask once more for what the media viewer could not load.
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

/// Whether the element whose `accessibility_id` is `id` is one of the viewer
/// or of the question it draws over itself.
pub(super) fn holds(id: &str) -> bool {
    // A link of a message is one of its row's.
    let asks = id.starts_with("kyubi.panel.") && id.contains(".link.") && !id.contains(".row.");
    asks || id.starts_with("kyubi.media_viewer.")
}

/// What there is of the image or the file.
pub(super) enum Shown {
    /// Asked for, and not answered yet.
    Loading,
    /// The image.
    Picture(Rc<Picture>),
    /// The text of a file.
    Text(Box<Page>),
    /// A video that plays.
    Video(Box<player_page::Page>),
    /// A video that nobody asked for yet.
    Poster,
    /// A video that can't be played.
    Unplayable(NotPlayed),
    /// It is larger than the viewer shows.
    TooLarge,
    /// The media rules of the room hold it back.
    Held,
    /// It claims to be text, and is not.
    NotText,
    /// It could not be fetched or decoded.
    Failed,
}

impl Shown {
    /// Whether the message's own picture stands in: until an image or a
    /// video's first picture is there, or the video is asked for.
    fn waits(&self) -> bool {
        match self {
            Self::Loading | Self::Poster => true,
            Self::Video(page) => page.waits(),
            _ => false,
        }
    }

    /// The state's name in a snapshot.
    fn name(&self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Picture(_) | Self::Text(_) => "shown",
            Self::Video(page) => page.name(),
            Self::Poster => "ready",
            Self::TooLarge => "too_large",
            Self::Held => "held",
            Self::NotText => "not_text",
            Self::Failed | Self::Unplayable(_) => "failed",
        }
    }

    /// What stands in the place of an image, or of a text file or a video,
    /// which is `other`.
    const fn words(&self, other: bool) -> &'static str {
        match (self, other) {
            (Self::Picture(_) | Self::Text(_) | Self::Video(_) | Self::Poster, _) => "",
            (Self::Unplayable(why), _) => player_page::words(*why).0,
            (Self::Loading, false) => "Loading image",
            (Self::Loading, true) => "Loading file",
            (Self::TooLarge, false) => "This image is too large to show here. It can be saved.",
            (Self::TooLarge, true) => "This file is too large to show here. It can be saved.",
            (Self::Held, false) => "The settings hold this image back",
            (Self::Held, true) => "The settings hold this file back",
            (Self::NotText, _) => "This file is not text that can be shown. It can be saved.",
            (Self::Failed, false) => "The image could not be loaded",
            (Self::Failed, true) => "The file could not be loaded",
        }
    }

    /// The page of a text file, where one is shown.
    pub(super) fn page(&self) -> Option<&Page> {
        match self {
            Self::Text(page) => Some(page),
            _ => None,
        }
    }

    /// The same, to change.
    pub(super) fn page_mut(&mut self) -> Option<&mut Page> {
        match self {
            Self::Text(page) => Some(page),
            _ => None,
        }
    }
}

/// What the account was asked for, and will answer; none where it was not
/// there to ask.
enum Asked {
    /// With the theme's colours it is drawn in, should it be a drawing, and
    /// the message of one that another account's key opened (D46).
    Image(
        Option<oneshot::Receiver<PreviewAnswer>>,
        Palette,
        Option<Weak<str>>,
    ),
    Text(Option<oneshot::Receiver<Result<WholeText, NoText>>>),
    Video(Option<oneshot::Receiver<Result<Streamed, NotFetched>>>),
    /// Nothing: a video waits until it is played.
    Nothing,
}

/// An image, a text file, a video or a drawing among a panel's messages, or a
/// person view's one picture, which is no message's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct At {
    pub(super) row: Option<RowKey>,
    what: What,
}

/// What is looked at.
#[derive(Clone, Copy, PartialEq, Eq)]
enum What {
    /// A file, and whether it is a text file, and one of Markdown, by what its
    /// sender says; nothing for an image.
    File(FileKey, TextClaim),
    /// A file that claims to be a drawing (D1376), and whether its text is
    /// looked at in the drawing's place.
    Drawn(FileKey, bool),
    /// A video.
    Video(FileKey),
    /// The drawing at a place among those in the message's text, of the code
    /// that has this key (D932). It has no file to save.
    Drawing(usize, PreviewKey),
}

/// What a message says of an image in it.
struct Told {
    name: Arc<str>,
    caption: Option<String>,
    preview: Option<PreviewKey>,
    /// The size it is said to have.
    declared: Option<(u32, u32)>,
}

impl At {
    /// Whether it is no image.
    fn is_other(self) -> bool {
        self.is_video() || self.is_text()
    }

    const fn is_video(self) -> bool {
        matches!(self.what, What::Video(_))
    }

    fn text(self) -> TextClaim {
        match self.what {
            What::File(_, text) => text,
            What::Drawn(_, true) => TextClaim::Text,
            What::Drawn(_, false) | What::Video(_) | What::Drawing(..) => TextClaim::Nothing,
        }
    }

    fn is_text(self) -> bool {
        self.text() != TextClaim::Nothing
    }

    const fn file(self) -> Option<FileKey> {
        match self.what {
            What::File(file, _) | What::Drawn(file, _) | What::Video(file) => Some(file),
            What::Drawing(..) => None,
        }
    }

    /// Whether it is `other`, whether or not both are looked at as a drawing or
    /// both as its text.
    fn is_same(self, other: Self) -> bool {
        self.with_text(false) == other.with_text(false)
    }

    /// The same, looked at as the text it is with `text`, or as what that
    /// draws. Nothing but a file that is drawn has both.
    const fn with_text(self, text: bool) -> Self {
        match self.what {
            What::Drawn(file, _) => Self {
                row: self.row,
                what: What::Drawn(file, text),
            },
            _ => self,
        }
    }

    /// Of a file that is drawn, whether its text is looked at.
    const fn reads_drawing(self) -> Option<bool> {
        match self.what {
            What::Drawn(_, text) => Some(text),
            _ => None,
        }
    }
}

/// A press on the image: where it began, and the offset it began at.
struct Press {
    from: Point<Pixels>,
    offset: Pair,
    moved: bool,
}

/// The open media viewer.
pub(crate) struct MediaViewer {
    pub(super) workspace: WeakEntity<Workspace>,
    /// The window's pictures that move, the one shown here among them.
    motions: Rc<Motions>,
    /// The panel whose messages it shows, and its account and room.
    pub(super) panel: PanelId,
    pub(super) place: (usize, RoomKey),
    pub(super) at: At,
    pub(super) shown: Shown,
    /// How the image is shown, where it is a drawing, and the theme's colours
    /// it was asked for in.
    drawn: Option<DrawnAs>,
    colours: Palette,
    /// The message of a drawing that another account's key opened: the viewer
    /// closes when that goes (D46).
    source: Option<Weak<str>>,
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
    /// Whether only another account could read the message (D46), as its row
    /// said when it was last loaded.
    pub(super) pooled: bool,
    /// What a touchpad has scrolled since the last step of the zoom.
    scrolled: f32,
    pub(super) focus: FocusHandle,
    /// What had the focus when the viewer opened, and gets it back.
    back: Option<FocusHandle>,
    /// Where the video that is asked for goes on, if not at its start.
    resume: Option<u64>,
    /// Waits for the image. Dropped, it ends the fetch.
    loading: Task<()>,
    _watch: Subscription,
}

/// The message a viewer shows, as its panel has it now.
struct Viewed {
    sender: AnyElement,
    said: String,
    time: Option<u64>,
    name: String,
    caption: Option<String>,
    /// The image's place among the panel's, from 1, and how many there are.
    nth: usize,
    count: usize,
    /// The preview the row shows, and the size its sender declares.
    preview: Option<Rc<Picture>>,
    /// Whether that is a drawing which stands on white (DS-11).
    preview_on_white: bool,
    declared: Option<(u32, u32)>,
    /// What it plays as, if it may move.
    scene: Option<Scene>,
    /// The message, where it can be answered from here.
    answered: Option<TimelineRow>,
}

/// The image, the text file or the video of a row that has one the viewer can
/// show.
fn file_at(row: &TimelineRow) -> Option<At> {
    let file = file_of(row)?;
    let text = match file.kind {
        FileKind::Image | FileKind::Video => TextClaim::Nothing,
        _ if claims_text(file) => file.text,
        _ => return None,
    };
    Some(At {
        row: Some(row.key),
        what: if file.kind == FileKind::Video {
            What::Video(file.file)
        } else if file.drawing.is_some() {
            What::Drawn(file.file, false)
        } else {
            What::File(file.file, text)
        },
    })
}

/// The picture of a person view.
const fn picture_at(file: FileKey) -> At {
    At {
        row: None,
        what: What::File(file, TextClaim::Nothing),
    }
}

impl Workspace {
    /// Opens the media viewer on what `row` in `panel` holds first, or on the
    /// `drawing` in its text, over one that is open already.
    pub(super) fn open_viewer(
        &mut self,
        panel: PanelId,
        (row, drawing): (RowKey, Option<usize>),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let found = self.message_rows(panel).and_then(|(account, room, rows)| {
            let row = rows.iter().find(|r| r.key == row)?;
            let drawing = drawing.or_else(|| {
                let place = (account, room);
                let none = file_at(row).is_none();
                none.then(|| self.drawing_to_open(panel, place, row))?
            });
            let all = self
                .viewed_at(panel, (account, room), row, true)
                .into_iter();
            let wanted = |at: &At| match (drawing, at.what) {
                (None, _) => true,
                (Some(wanted), What::Drawing(nth, _)) => nth == wanted,
                (Some(_), What::File(..) | What::Drawn(..) | What::Video(_)) => false,
            };
            Some(((account, room), all.into_iter().find(wanted)?))
        });
        self.prepare_drawings(panel, cx);
        if found.is_none() && drawing.is_some() {
            return self.say("Refused: the message has no such drawing", cx);
        }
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
            let at = picture_at(file);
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
        let answer = self.ask_whole(panel, place, at);
        let workspace = cx.entity();
        let motions = Rc::clone(&self.motions);
        let viewer = cx.new(|cx| {
            let watch = cx.observe_in(&workspace, window, |this: &mut MediaViewer, ws, w, cx| {
                let ws = ws.read(cx);
                this.pooled = this.is_pooled(ws).unwrap_or(this.pooled);
                if this.is_gone(ws) {
                    this.close(w, cx);
                } else {
                    let panel = this.panel;
                    let colours = this.workspace.update(cx, |ws, cx| {
                        ws.prepare_drawings(panel, cx);
                        ws.previews.palette()
                    });
                    if let Ok(colours) = colours {
                        this.follow_theme(colours, w, cx);
                    }
                }
            });
            let mut viewer = MediaViewer {
                workspace: workspace.downgrade(),
                motions,
                panel,
                place,
                at,
                shown: Shown::Loading,
                drawn: None,
                colours: Palette::PAPER,
                source: None,
                zoom: ViewZoom::Fit,
                offset: (0., 0.),
                stage: Rc::default(),
                press: None,
                pressed: false,
                reacted: false,
                pooled: true,
                scrolled: 0.,
                focus: cx.focus_handle(),
                back: window.focused(cx),
                resume: None,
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

    /// Asks the account at `place` for what is at `at` in `panel`, whole.
    fn ask_whole(&mut self, panel: PanelId, (account, room): (usize, RoomKey), at: At) -> Asked {
        let palette = self.previews.palette();
        let ask = |view| {
            let model = self.accounts.get(account).filter(|m| !m.removed)?;
            model.handle.command(view).ok()
        };
        let file = match at.what {
            What::File(file, TextClaim::Nothing) | What::Drawn(file, false) => file,
            What::File(file, _) | What::Drawn(file, true) => {
                let (done, answer) = oneshot::channel();
                return Asked::Text(ask(Command::ViewText { file, room, done }).map(|()| answer));
            }
            What::Video(file) => {
                let (done, answer) = oneshot::channel();
                let asked = ask(Command::PlayFile { file, room, done }).map(|()| answer);
                // The two would be heard at once.
                if let Some(sound) = &mut self.media.sound {
                    sound.pause();
                }
                return Asked::Video(asked);
            }
            What::Drawing(nth, _) => {
                let (done, answer) = oneshot::channel();
                let view = at
                    .row
                    .and_then(|row| self.drawing_code(panel, row, nth))
                    .map(|text| Command::ViewDrawing {
                        text: CodeText(text),
                        room,
                        palette,
                        done,
                    });
                let pooled = self.message_rows(panel).and_then(|(_, _, rows)| {
                    let row = rows.iter().find(|row| Some(row.key) == at.row)?;
                    row.pooled_html.as_ref().map(Arc::downgrade)
                });
                return Asked::Image(view.and_then(ask).map(|()| answer), palette, pooled);
            }
        };
        let (done, answer) = oneshot::channel();
        let view = Command::ViewImage {
            file,
            room,
            palette,
            done,
        };
        Asked::Image(ask(view).map(|()| answer), palette, None)
    }

    /// What the viewer can show of `row` in `panel`: its image, its text file
    /// or its video, and then the drawings in its text that no spoiler hides (D932).
    /// With `now` its text is parsed on the spot if it has to be; else one
    /// that is not parsed yet has no drawings.
    fn viewed_at(
        &self,
        panel: PanelId,
        place: (usize, RoomKey),
        row: &TimelineRow,
        now: bool,
    ) -> Vec<At> {
        let drawings = self.row_drawings(panel.raw(), place, row, now).into_iter();
        let drawings = drawings
            .filter(|drawn| !drawn.facts.masked)
            .map(|drawn| At {
                row: Some(row.key),
                what: What::Drawing(drawn.drawing.nth, drawn.drawing.key),
            });
        // A file that is drawn opens as its card stands (D1376).
        let as_text = file_of(row)
            .is_some_and(|file| self.file_opens_as_text(panel.raw(), place, row.key, file));
        let file = file_at(row).map(|at| at.with_text(as_text));
        file.into_iter().chain(drawings).collect()
    }

    /// The images, text files, videos and drawings `panel` has loaded, in the
    /// order it shows them. Of the messages that are not parsed yet, that of row
    /// `shown` alone is at once: the others come as the background has them
    /// ([`Workspace::prepare_drawings`]).
    fn images(&self, panel: PanelId, shown: Option<RowKey>) -> Vec<At> {
        if let Some((_, details)) = self.person_picture(panel) {
            let whole = details.whole.map(picture_at);
            return whole.into_iter().collect();
        }
        self.message_rows(panel)
            .into_iter()
            .flat_map(|(account, room, rows)| {
                let rows = rows.iter();
                rows.flat_map(move |row| {
                    let now = Some(row.key) == shown;
                    self.viewed_at(panel, (account, room), row, now)
                })
            })
            .collect()
    }

    /// The image a step from `at` in `panel`; none where that is `at` itself,
    /// at either end, or `at` is not among them any more.
    fn image_beside(&self, panel: PanelId, at: At, step: Step) -> Option<At> {
        let images = self.images(panel, at.row);
        let place = images.iter().position(|image| image.is_same(at))?;
        let (place, count) = (
            u32::try_from(place).ok()?,
            u32::try_from(images.len()).ok()?,
        );
        let next = move_selection(Some(place), count, step)?;
        let next = *images.get(usize::try_from(next).ok()?)?;
        (!next.is_same(at)).then_some(next)
    }

    /// What there is to say of the image at `at` in `panel` now.
    fn viewed(&self, panel: PanelId, at: At) -> Option<Viewed> {
        let Some(row) = at.row else {
            return self.viewed_person(panel);
        };
        let (account, room, rows) = self.message_rows(panel)?;
        let row = rows.iter().find(|r| r.key == row)?;
        let images = self.images(panel, at.row);
        let file = match at.what {
            What::File(..) | What::Drawn(..) | What::Video(_) => {
                let file = file_of(row)?;
                let caption = match &row.content {
                    RowContent::Message { body, .. } if file.captioned => {
                        Some(super::rich_rows::plain_body(row, body))
                    }
                    _ => None,
                };
                let image = row.source.as_deref()?.image;
                Told {
                    name: Arc::clone(&file.name),
                    caption,
                    preview: image.map(|image| image.preview).or(file.drawing),
                    declared: image.and_then(|image| image.size),
                }
            }
            What::Drawing(_, key) => Told {
                name: "Drawing".into(),
                caption: None,
                preview: Some(key),
                declared: None,
            },
        };
        // A drawing stands still, whatever its message says of it, and so does
        // a video's own picture.
        let image = match at.what {
            What::File(..) => row.source.as_deref()?.image,
            What::Drawn(..) | What::Video(_) | What::Drawing(..) => None,
        };
        let scene = image
            .filter(|image| {
                let place = (account, room, image.preview);
                !image.drawing && self.previews.drawn_as(place).is_none()
            })
            .map(|image| {
                let source = Source::Image((account, room, image.preview));
                Scene::of(&self.motions, source, facts_of(&image), Spot::Viewer)
            });
        let caption = file.caption;
        let preview = file.preview.map(|preview| (account, room, preview));
        // Only a part of one that goes on below what the message shows can
        // not stand in for all of it.
        let whole = |place: &Place| {
            self.previews
                .drawn_as(*place)
                .is_none_or(|drawn| !drawn.cut)
        };
        let preview = preview.filter(whole);
        let preview_on_white = preview
            .and_then(|place| self.previews.drawn_as(place))
            .is_some_and(|drawn| self.drawing_on_white(drawn));
        Some(Viewed {
            sender: super::id_draw::name_on_one_line(&row.sender_name, row.named_by_id())
                .into_any_element(),
            said: accounts::sender_label(row).to_owned(),
            time: row.time,
            name: file.name.to_string(),
            caption,
            nth: images.iter().position(|image| image.is_same(at))? + 1,
            count: images.len(),
            preview: preview.and_then(|place| self.preview_picture(place)),
            preview_on_white,
            declared: file.declared,
            scene,
            answered: self
                .messages_at(panel)
                .filter(|_| !self.reads_only(panel))
                .map(|_| row.clone()),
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
                Some(name) => super::id_draw::name_on_one_line(&name, false),
                None => super::id_draw::name_on_one_line(&details.user_id, true),
            }
            .into_any_element(),
            time: None,
            name: "Profile picture".to_owned(),
            caption: None,
            nth: 1,
            count: 1,
            preview: picture
                .and_then(|picture| self.preview_picture((account, person.room, picture))),
            preview_on_white: false,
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
        let images = self.images(viewer.panel, viewer.at.row);
        Some(ViewerSnap {
            panel: viewer.panel.raw(),
            row: viewer.at.row.map(|row| row.0),
            image: viewer.shown.name(),
            motion: self.motions.state(&Spot::Viewer),
            text: viewer.shown.page().map(Page::name),
            line: viewer.shown.page().and_then(Page::top_line),
            time: match &viewer.shown {
                Shown::Video(page) => Some(page.time()),
                _ => None,
            },
            volume: viewer
                .at
                .is_video()
                .then_some((self.media.volume.level, self.media.volume.muted)),
            scale: match viewer.zoom {
                ViewZoom::Fit => None,
                ViewZoom::Scale(scale) => Some(scale),
            },
            nth: images
                .iter()
                .position(|at| at.is_same(viewer.at))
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
    /// key goes to what is not seen, and with a message that another account's
    /// key opened.
    pub(super) fn reconcile_viewer(&self, window: &Window, cx: &mut Context<'_, Self>) {
        let Some(viewer) = &self.viewer else {
            return;
        };
        // Another account's key opened the message, which is gone (D46). The
        // cache of parsed bodies has let it go before this in the frame.
        let message = viewer.read(cx).source.as_ref();
        if message.is_some_and(|message| message.strong_count() == 0) {
            cx.defer_in(window, Self::close_viewer);
            return;
        }
        let (panel, reacted) = (viewer.read(cx).panel, viewer.read(cx).reacted);
        let asks = self.threads.waits(panel.raw())
            || self
                .timeline_ui
                .get(&panel.raw())
                .is_some_and(|ui| ui.confirm.is_some() || ui.send_confirm.is_some());
        if reacted && asks {
            // The question must be seen to be answered.
            cx.defer_in(window, Self::close_viewer);
            return;
        }
        if self.emoji_picker.is_some() || self.hints.running() {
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

    /// The same, to react to it.
    fn viewed_to_react(&mut self, cx: &mut Context<'_, Self>) -> Option<(MessagesAt, TimelineRow)> {
        let found = self.viewed_message(cx)?;
        if let Some(viewer) = &self.viewer {
            viewer.update(cx, |viewer, _| viewer.reacted = true);
        }
        Some(found)
    }

    /// `timeline::React` in the viewer: adds the reaction `key` to the message
    /// of its image, or takes it back.
    fn react_to_viewed(&mut self, key: String, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some((at, row)) = self.viewed_to_react(cx) {
            self.react_at(at, key, &row, window, cx);
        }
    }

    /// `timeline::QuickReact` in the viewer: the same with the `nth` of the
    /// user's quick reactions.
    fn quick_react_to_viewed(
        &mut self,
        nth: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((at, row)) = self.viewed_to_react(cx) {
            self.quick_react_to(at, nth, &row, window, cx);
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
    /// Shows the file at `at`, which `answer` brings.
    fn show(&mut self, at: At, answer: Asked, window: &Window, cx: &mut Context<'_, Self>) {
        self.at = at;
        self.resume = None;
        self.source = None;
        self.shown = Shown::Loading;
        self.motions.forget(&Spot::Viewer);
        self.drawn = None;
        self.zoom = ViewZoom::Fit;
        self.offset = (0., 0.);
        self.press = None;
        self.scrolled = 0.;
        match answer {
            Asked::Image(answer, palette, pooled) => {
                self.colours = palette;
                self.source = pooled;
                self.show_image(at, answer, window, cx);
            }
            Asked::Text(answer) => self.show_text(at, answer, window, cx),
            Asked::Video(answer) => self.show_video(answer, window, cx),
            Asked::Nothing => {
                self.shown = Shown::Poster;
                self.loading = Task::ready(());
                cx.notify();
            }
        }
    }

    /// Shows the image or the drawing at `at`, which `answer` brings, in place
    /// of what is shown.
    fn show_image(
        &mut self,
        at: At,
        answer: Option<oneshot::Receiver<PreviewAnswer>>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.loading = cx.spawn_in(window, async move |this, cx| {
            let answer = match answer {
                Some(answer) => answer.await.unwrap_or(PreviewAnswer::Failed),
                None => PreviewAnswer::Failed,
            };
            if matches!(answer, PreviewAnswer::Failed) {
                let _closed = this.update(cx, |this, cx| {
                    if crate::picture::decoder(cx).is_of_another_version() {
                        let _gone = this.workspace.update(cx, Workspace::say_updated);
                    }
                });
            }
            let drawn = match &answer {
                PreviewAnswer::Drawn(_, drawn) => Some(*drawn),
                _ => None,
            };
            let shown = match answer {
                // What stands in stays until the image can be drawn, so that
                // no frame is without either (B246).
                PreviewAnswer::Loaded(pixels) | PreviewAnswer::Drawn(pixels, _) => {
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
                // The account keeps the file it fetched for this.
                let here = matches!(shown, Shown::Picture(_));
                if let Some(file) = at.file().filter(|_| here) {
                    let place = (this.place.0, this.place.1, file);
                    let _gone = this.workspace.update(cx, |ws, _| ws.file_came(place));
                }
                this.shown = shown;
                this.drawn = drawn;
                this.tell(cx);
            });
        });
        cx.notify();
    }

    /// Shows the video that `answer` brings, and plays it.
    fn show_video(
        &mut self,
        answer: Option<oneshot::Receiver<Result<Streamed, NotFetched>>>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.loading = cx.spawn_in(window, async move |this, cx| {
            let answer = match answer {
                Some(answer) => answer.await.unwrap_or(Err(NotFetched::Failed)),
                None => Err(NotFetched::Failed),
            };
            let _closed = this.update_in(cx, |this, window, cx| {
                let resume = this.resume.take();
                this.shown = match answer {
                    Ok(streamed) => {
                        let volume = this.volume(cx);
                        player_page::Page::start(streamed, this.stage.get(), volume, window, cx)
                            .map_or(Shown::Unplayable(NotPlayed::Unavailable), |page| {
                                if let Some(at) = resume {
                                    page.resume(at);
                                }
                                Shown::Video(Box::new(page))
                            })
                    }
                    Err(why) => player_page::not_there(why),
                };
                this.look(window, cx);
                this.tell(cx);
            });
        });
        cx.notify();
    }

    /// Asks for the video that is shown, and plays it from its start or from
    /// `resume`.
    pub(super) fn start(
        &mut self,
        resume: Option<u64>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (panel, place, at) = (self.panel, self.place, self.at);
        let asked = self
            .workspace
            .update(cx, |ws, _| ws.ask_whole(panel, place, at));
        if let Ok(answer) = asked {
            self.show(at, answer, window, cx);
            self.resume = resume;
            self.tell(cx);
        }
    }

    /// Shows the text file at `at`, which `answer` brings, once it has been
    /// read whole: its lines cut, coloured, and drawn up as the document it
    /// is.
    fn show_text(
        &mut self,
        at: At,
        answer: Option<oneshot::Receiver<Result<WholeText, NoText>>>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.loading = cx.spawn_in(window, async move |this, cx| {
            let answer = match answer {
                Some(answer) => answer.await.unwrap_or(Err(NoText::Failed)),
                None => Err(NoText::Failed),
            };
            let read = match answer {
                Ok(WholeText(text)) => {
                    let Ok((name, width, theme)) =
                        this.update_in(cx, |this, window, cx| this.to_read(at, window, cx))
                    else {
                        return;
                    };
                    let read = async move { text_page::read(text, &name, width, theme) };
                    Ok(cx.background_executor().spawn(read).await)
                }
                Err(NoText::TooLarge) => Err(Shown::TooLarge),
                Err(NoText::NotText) => Err(Shown::NotText),
                Err(NoText::Held | NoText::NotLoaded) => Err(Shown::Held),
                Err(NoText::Failed) => Err(Shown::Failed),
            };
            let _closed = this.update_in(cx, |this, window, cx| {
                if read.is_ok() {
                    let panel = this.panel;
                    let _gone = this.workspace.update(cx, |ws, cx| {
                        if let (Some((account, room, _)), Some(file)) =
                            (ws.message_rows(panel), at.file())
                        {
                            ws.texts.opened((account, room, file));
                            cx.notify();
                        }
                    });
                }
                this.shown = match read {
                    Ok(read) => Shown::Text(Box::new(Page::new(read, window))),
                    Err(shown) => shown,
                };
                this.tell(cx);
            });
        });
        cx.notify();
    }

    /// What the text file at `at` is read with: its name, the width there is
    /// for it, and for Markdown the theme.
    fn to_read(
        &self,
        at: At,
        window: &Window,
        cx: &gpui::App,
    ) -> (String, Width, Option<kyubi_core::rich_text::Theme>) {
        let ws = self.workspace.upgrade();
        let ws = ws.as_ref().map(|ws| ws.read(cx));
        let viewed = ws.and_then(|ws| ws.viewed(self.panel, at));
        let markdown = ws.filter(|_| at.text() == TextClaim::Markdown);
        (
            viewed.map_or_default(|viewed| viewed.name),
            Width::of(window),
            markdown.map(|ws| document::theme(&ws.tokens)),
        )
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
    pub(super) fn tell(&self, cx: &mut Context<'_, Self>) {
        let _closed = self.workspace.update(cx, |ws, cx| {
            ws.data_revision += 1;
            cx.notify();
        });
        cx.notify();
    }

    /// Whether only another account could read the message; none where its
    /// row is not loaded. A picture of a person view is no message's.
    fn is_pooled(&self, ws: &Workspace) -> Option<bool> {
        let Some(key) = self.at.row else {
            return Some(false);
        };
        let (_, _, rows) = ws.message_rows(self.panel)?;
        let row = rows.iter().find(|row| row.key == key)?;
        Some(row.pool.is_some())
    }

    /// Whether the image is no longer the message's, as after it is deleted
    /// or its account is removed. A message that has only left the loaded
    /// rows is still shown.
    fn is_gone(&self, ws: &Workspace) -> bool {
        let Some(row) = self.at.row else {
            // A person view's, whose picture may have changed.
            return ws.accounts.get(self.place.0).is_none_or(|m| m.removed)
                || !ws.images(self.panel, None).contains(&self.at);
        };
        let Some((account, _, rows)) = ws.message_rows(self.panel) else {
            return true;
        };
        let row = rows.iter().find(|r| r.key == row);
        ws.accounts.get(account).is_none_or(|m| m.removed)
            || row.is_some_and(|row| {
                let there = ws.viewed_at(self.panel, self.place, row, true);
                !there.iter().any(|at| at.is_same(self.at))
            })
    }

    /// Has a drawing that uses the theme's colours drawn again once they are
    /// others (D933). The old one stands as it is until then, and for good
    /// where the message has left the loaded rows and its code with it.
    fn follow_theme(&mut self, palette: Palette, window: &Window, cx: &mut Context<'_, Self>) {
        let follows = self.drawn.is_some_and(|drawn| drawn.follows_theme);
        if !follows || self.colours == palette {
            return;
        }
        let (panel, place, at) = (self.panel, self.place, self.at);
        cx.defer_in(window, move |this, window, cx| {
            if this.at != at || this.colours == palette {
                return;
            }
            let asked = this
                .workspace
                .update(cx, |ws, _| ws.ask_whole(panel, place, at));
            this.colours = palette;
            if let Ok(Asked::Image(Some(answer), ..)) = asked {
                this.show_image(at, Some(answer), window, cx);
            }
        });
    }

    fn close(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.ask(Workspace::close_viewer, window, cx);
    }

    /// Has the workspace do `what`, once it can read this viewer again.
    pub(super) fn ask(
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
            // A video plays only when somebody plays it.
            let answer = if next.is_video() {
                Asked::Nothing
            } else {
                ws.ask_whole(panel, place, next)
            };
            Some((next, answer))
        });
        if let Ok(Some((next, answer))) = next {
            self.show(next, answer, window, cx);
            self.tell(cx);
        }
    }

    /// `media_viewer::ToggleSource`: shows the source of a document or the
    /// document again, or the text of a file that is drawn or its drawing
    /// (D1376).
    fn toggle_source(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if let Some(text) = self.at.reads_drawing() {
            let (panel, place, at) = (self.panel, self.place, self.at.with_text(!text));
            let asked = self
                .workspace
                .update(cx, |ws, _| ws.ask_whole(panel, place, at));
            if let Ok(answer) = asked {
                self.show(at, answer, window, cx);
                self.tell(cx);
            }
        } else if let Some(page) = self.shown.page_mut() {
            page.toggle_source();
            self.tell(cx);
        }
    }

    /// Saves the image's file, or gives it up while it is being fetched.
    fn save(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(row) = self.at.row.filter(|_| self.at.file().is_some()) else {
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

    /// `media_viewer::ShowDetails`: the details stand under the message, so
    /// the viewer goes.
    fn show_details(&self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let (panel, row) = (self.panel.raw(), self.at.row);
        let show =
            move |ws: &mut Workspace, window: &mut Window, cx: &mut Context<'_, Workspace>| {
                let Some(row) = row else {
                    return ws.say("Refused: this picture is no message's", cx);
                };
                ws.close_viewer(window, cx);
                ws.open_details_of(panel, row, cx);
            };
        self.ask(show, window, cx);
    }

    fn retry(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if matches!(self.shown, Shown::Failed) {
            self.start(None, window, cx);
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

    /// Moves the text file that is shown.
    fn go(&self, go: Go, window: &Window, cx: &mut Context<'_, Self>) {
        if let Some(page) = self.shown.page() {
            page.go(go, window);
            self.tell(cx);
        }
    }

    /// Looks further by a part of the stage: `across` to the right and `down`;
    /// in a text file by a few lines.
    fn pan(&mut self, across: f32, down: f32, window: &Window, cx: &mut Context<'_, Self>) {
        if self.shown.page().is_some() {
            if down != 0. {
                self.go(Go::Lines(down > 0.), window, cx);
            }
            return;
        }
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
        let on_video = match &self.shown {
            Shown::Video(page) => page.is_on(event.position, self.stage.get(), window),
            other => matches!(other, Shown::Poster),
        };
        if on_video {
            self.play(Play::Toggle, window, cx);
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

    /// Whether the wheel zooms here. Over a page of text it scrolls.
    pub(super) fn zooms(&self) -> bool {
        self.shown.page().is_none()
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
        if self.shown.page().is_some() {
            return self.render_page(t, cx);
        }
        let other = self.at.is_other();
        // The image, or what stands in, and the size it is drawn as.
        let (standing, picture) = match &self.shown {
            Shown::Picture(picture) => (false, Some((Rc::clone(picture), picture.dimensions()))),
            shown if shown.waits() => {
                let preview = viewed.and_then(|v| Some((v.preview.clone()?, v.declared)));
                let sized = preview.map(|(preview, declared)| {
                    let size = expected(declared, preview.dimensions());
                    (preview, size)
                });
                (true, sized)
            }
            _ => (false, None),
        };
        let words = picture.is_none().then(|| self.shown.words(other));
        let more = match self.shown {
            Shown::Unplayable(why) => Some(player_page::words(why).1),
            _ => None,
        };
        let failed = matches!(self.shown, Shown::Failed);
        let stage = Rc::clone(&self.stage);
        let (zoom, offset) = (self.zoom, self.offset);
        let scene = viewed.and_then(|v| v.scene.clone());
        let moves = scene.as_ref().map_or_default(Scene::marks);
        // What a drawing made for paper stands on (DS-11).
        let white = if standing {
            viewed.is_some_and(|viewed| viewed.preview_on_white)
        } else {
            self.drawn.is_some_and(|drawn| {
                let ws = self.workspace.upgrade();
                ws.is_some_and(|ws| ws.read(cx).drawing_on_white(drawn))
            })
        };
        div()
            .id("media-viewer-stage")
            .debug_selector(|| "media-viewer-stage".to_owned())
            .role(Role::Image)
            .aria_label(match &self.shown {
                Shown::Picture(_) if moves.badge || moves.moving => "Animated image",
                Shown::Picture(_) => "Image",
                Shown::Video(_) | Shown::Poster => "Video",
                shown => shown.words(other),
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
                            if white {
                                window.paint_quad(fill(at, gpui::white()));
                            }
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
            .children(more.map(|more| {
                div()
                    .max_w(scaled(460.))
                    .text_center()
                    .text_color(t.text_muted)
                    .child(more)
            }))
            .children(self.render_video(t))
            .when(matches!(self.shown, Shown::Poster), |d| {
                d.child(player_page::big_play(t))
            })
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
                        .py(spaced(4.))
                        .rounded(RADIUS_SMALL)
                        .border(OUTLINE)
                        .border_color(t.border)
                        .child("Try again"),
                )
            })
            .into_any_element()
    }

    /// A button of the viewer, drawn by the caller.
    pub(super) fn button(
        id: &str,
        label: impl Into<SharedString>,
        action: Box<dyn gpui::Action>,
        ws: &Workspace,
        focus: &FocusHandle,
    ) -> gpui::Stateful<Div> {
        let selector = format!("media-viewer-{id}");
        let label = label.into();
        let tipped = action.boxed_clone();
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .role(Role::Button)
            .aria_label(label.clone())
            .key_tipped(
                ws.badge_tip_in(Words::say(label), vec![focus.clone()], move |_| {
                    vec![tipped.boxed_clone()]
                }),
            )
            .pressable(format!("kyubi.media_viewer.{id}"), move |_, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx);
            })
            .cursor_pointer()
    }

    /// A side of the viewer: a button as high as the window that goes to the
    /// next file that way, or nothing where there is none.
    fn render_side(
        &self,
        there: bool,
        (id, label, which): (&'static str, &'static str, Icon),
        action: Box<dyn gpui::Action>,
        ws: &Workspace,
        t: &Tokens,
    ) -> AnyElement {
        // Beside a text there is nothing to keep in the middle, and its
        // scroll bar stands at the window's edge where nothing else does.
        if !there && id == "next" && self.at.is_text() {
            return div().into_any_element();
        }
        let side = |d: Div| d.flex_none().w(scaled(SIDE)).h_full();
        if !there {
            return side(div()).into_any_element();
        }
        let hover = t.hover;
        Self::button(id, label, action, ws, &self.focus)
            .flex_none()
            .w(scaled(SIDE))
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
    fn render_answers(
        &self,
        row: &TimelineRow,
        ws: &Workspace,
        t: &Tokens,
        cx: &gpui::App,
    ) -> AnyElement {
        let (hover, text) = (t.hover, t.text);
        let named = |id, label, which, action| {
            Self::button(id, label, action, ws, &self.focus)
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(6.))
                .px(scaled(8.))
                .py(spaced(4.))
                .rounded(RADIUS_SMALL)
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
        // Those the message has stand beside them already (D515).
        let quick = ws.messages_at(self.panel).map_or_else(Vec::new, |at| {
            let has = row.reactions.iter().map(|r| r.key.as_str());
            ws.quick_reactions(at, has, cx)
        });
        let ids = super::quick_reactions::ids(&quick);
        let quick = ids.into_iter().zip(quick).map(|(id, quick)| {
            let selector = format!("media-viewer-{id}");
            let focus = Some(self.focus.clone());
            ws.quick_button(&selector, &quick, self.place, focus)
                .role(Role::Button)
                .debug_selector(move || selector)
                .pressable(format!("kyubi.media_viewer.{id}"), move |_, window, cx| {
                    window.dispatch_action(Box::new(quick.action()), cx);
                })
                .px(scaled(7.))
                // As high as the menu has it, which is no higher than
                // "Reply": the row under the image grows for neither.
                .h(scaled(28.))
                .rounded(PILL)
                .hover(move |d| d.bg(hover))
        });
        let reactions = {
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
                .child(
                    div()
                        .min_w_0()
                        .overflow_hidden()
                        .flex()
                        .flex_row()
                        .children(quick),
                )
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
        };
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .justify_center()
            .gap(scaled(10.))
            .px(scaled(12.))
            .py(spaced(5.))
            .border_t(OUTLINE)
            .border_color(t.divider)
            .bg(t.overlay)
            .child(named(
                "reply",
                "Reply",
                Icon::Reply,
                Box::new(accounts::Reply),
            ))
            .child(reactions)
            .into_any_element()
    }

    /// Who sent the file and its name, then where it is among the others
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
                .rounded(RADIUS_SMALL)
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
        let file = self.at.file();
        let step = file.and_then(|file| ws.saving((self.place.0, self.place.1, file)));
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
                .children(v.time.and_then(|at| {
                    let short = super::labels::moment(at)?;
                    let id = "viewer-time";
                    Some(whole_time::timed(muted(short), id, SENT, Some(at)))
                }))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(v.name)),
                )
        });
        let save = self.at.row.filter(|_| file.is_some()).map(|row| {
            ws.save_button(
                self.panel.raw(),
                row,
                step,
                "kyubi.media_viewer.save".to_owned(),
                self.focus.clone(),
                Box::new(actions::Save),
            )
        });
        // An image has a size, and a text file what is done with its text.
        let sizes = (!self.at.is_other()).then(|| {
            let size = Self::button(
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
            .child(scale.map_or_else(String::new, |s| format!("{} %", s.div_ceil(10))));
            let (out, closer) = (Box::new(actions::ZoomOut), Box::new(actions::ZoomIn));
            div()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(6.))
                .child(small(Icon::Minus, "zoom_out", "Zoom out", out))
                .child(size)
                .child(small(Icon::Plus, "zoom_in", "Zoom in", closer))
        });
        let of_text = self.shown.page().map(|page| {
            let (which, label) = if page.name() == "document" {
                (Icon::Source, "Show the source")
            } else {
                (Icon::Eye, "Show the document")
            };
            let toggle = Box::new(actions::ToggleSource);
            let toggle = page
                .has_both()
                .then(|| small(which, "toggle_source", label, toggle));
            let copy = Box::new(actions::CopyText);
            div()
                .flex_none()
                .flex()
                .flex_row()
                .gap(scaled(6.))
                .children(toggle)
                .child(small(Icon::Copy, "copy_text", "Copy all of the text", copy))
        });
        // A file that is drawn has both, whichever is looked at (D1376).
        let of_drawing = self.at.reads_drawing().map(|text| {
            let (which, label) = if text {
                (Icon::Eye, "Show the drawing")
            } else {
                (Icon::Source, "Show the text")
            };
            small(
                which,
                "toggle_source",
                label,
                Box::new(actions::ToggleSource),
            )
        });
        div()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .pl(scaled(12.))
            .py(spaced(5.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .bg(t.overlay)
            .children(of_message)
            .children(count.map(muted))
            .children(play)
            .children(of_drawing)
            .children(of_text)
            .children(sizes)
            .children(save)
            .children(self.at.row.map(|_| {
                small(
                    Icon::Info,
                    "show_details",
                    "Metadata",
                    Box::new(actions::ShowDetails),
                )
            }))
            .child(
                // The space round it, up to the window's corner, is part of
                // it (D812).
                Self::button("close", "Close", Box::new(actions::Close), ws, &self.focus)
                    .group("media-viewer-close")
                    .flex_none()
                    .my(scaled(-5.))
                    .py(scaled(5.))
                    .pr(scaled(12.))
                    .child(
                        div()
                            .p(scaled(6.))
                            .rounded(RADIUS_SMALL)
                            .group_hover("media-viewer-close", |d| d.bg(t.hover))
                            .child(icon(Icon::Close, 16.).text_color(t.text_muted)),
                    ),
            )
            .into_any_element()
    }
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
        let t = workspace.read(cx).tokens.clone();
        self.keep_page(&t, window, cx);
        self.fit_video(self.stage.get(), window);
        let ws = workspace.read(cx);
        let viewed = ws.viewed(self.panel, self.at);
        let beside = |step| ws.image_beside(self.panel, self.at, step).is_some();
        let label = match &viewed {
            Some(v) if self.at.is_text() => {
                format!("Text file from {}, {} of {}", v.said, v.nth, v.count)
            }
            Some(v) if self.at.is_video() => {
                format!("Video from {}, {} of {}", v.said, v.nth, v.count)
            }
            Some(v) => format!("Image from {}, {} of {}", v.said, v.nth, v.count),
            None => "Media viewer".to_owned(),
        };
        let note = self.shown.page().and_then(Page::note);
        let under = [
            note.map(ToOwned::to_owned),
            viewed.as_ref().and_then(|v| v.caption.clone()),
        ];
        // The status bar's, which the viewer covers. It comes and goes by
        // itself, so it lies over the file and takes no room from it (B247).
        let message = ws.viewer_message().map(|message| {
            div()
                .debug_selector(|| "media-viewer-message".to_owned())
                .absolute()
                .bottom(scaled(12.))
                .left(scaled(48.))
                .right(scaled(48.))
                .flex()
                .flex_row()
                .justify_center()
                .child(
                    div()
                        .min_w_0()
                        .block_mouse_except_scroll()
                        .p(scaled(4.))
                        .rounded(RADIUS_CONTROL)
                        .border(OUTLINE)
                        .border_color(t.divider)
                        .bg(t.overlay)
                        .floats()
                        .text_size(scaled(12.))
                        .child(message),
                )
        });
        let previous = self.render_side(
            beside(Step::Prev),
            ("previous", "Previous file", Icon::ChevronLeft),
            Box::new(actions::Previous),
            ws,
            &t,
        );
        let next = self.render_side(
            beside(Step::Next),
            ("next", "Next file", Icon::ChevronRight),
            Box::new(actions::Next),
            ws,
            &t,
        );
        let cover: Hsla = t.background;
        let stage = self.render_stage(viewed.as_ref(), &t, cx);
        let bars = self.render_bars(&workspace, &t, cx);
        let ws = workspace.read(cx);
        let answers = viewed
            .as_ref()
            .and_then(|v| v.answered.as_ref())
            .map(|answered| self.render_answers(answered, ws, &t, cx));
        // A press beside the open picker closes it, and does no more.
        let picking = ws.emoji_picker.is_some();
        let ask = ws.render_link_ask(self.panel.raw(), true);
        let mut context = gpui::KeyContext::default();
        context.add(CONTEXT);
        if self.at.is_text() {
            context.add("text_file");
        }
        if self.at.reads_drawing() == Some(false) {
            context.add("drawn_file");
        }
        if self.at.is_video() {
            context.add("video");
        }
        if ws.link_asking(self.panel.raw()) {
            let words = ["link_asking", "link_browsers", "link_copied"];
            context.add("link_asking");
            context.add(ws.link_context(words, self.panel.raw()));
        }
        let head = self.render_head(viewed, window.scale_factor(), ws, &t);
        let under = under.into_iter().flatten().map(|text| {
            div()
                .flex_none()
                .max_h(scaled(96.))
                .overflow_hidden()
                .px(scaled(16.))
                .py(spaced(6.))
                .text_center()
                .child(crate::emoji::text(text))
        });
        div()
            .id("media-viewer")
            .role(Role::Dialog)
            .aria_label(label)
            .accessibility_id("kyubi.media_viewer")
            .debug_selector(|| "media-viewer".to_owned())
            .key_context(context)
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
            // A bar in hand is moved wherever the mouse goes.
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, w, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag_bar(event.position, w, cx);
                } else {
                    this.let_go();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.let_go()),
            )
            .on_action(cx.listener(|this, _: &actions::TogglePlay, w, cx| {
                this.play(Play::Toggle, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::JumpBack, w, cx| {
                this.play(Play::Jump { on: false }, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::JumpForward, w, cx| {
                this.play(Play::Jump { on: true }, w, cx);
            }))
            .on_action(cx.listener(|this, to: &actions::JumpToTenth, w, cx| {
                this.play(Play::Tenth(to.tenth), w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ReturnFromJump, w, cx| {
                this.play(Play::Return, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::PreviousPicture, w, cx| {
                this.play(Play::Picture { next: false }, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::NextPicture, w, cx| {
                this.play(Play::Picture { next: true }, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Louder, w, cx| {
                this.play(Play::Volume { louder: true }, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Quieter, w, cx| {
                this.play(Play::Volume { louder: false }, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleMute, w, cx| {
                this.play(Play::Mute, w, cx);
            }))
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
            .on_action(
                cx.listener(|this, _: &actions::PageUp, w, cx| this.go(Go::Pages(-1.), w, cx)),
            )
            .on_action(
                cx.listener(|this, _: &actions::PageDown, w, cx| this.go(Go::Pages(1.), w, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::HalfPageUp, w, cx| {
                this.go(Go::Pages(-0.5), w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::HalfPageDown, w, cx| {
                this.go(Go::Pages(0.5), w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Top, w, cx| this.go(Go::End(false), w, cx)))
            .on_action(
                cx.listener(|this, _: &actions::Bottom, w, cx| this.go(Go::End(true), w, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::CopyText, _, cx| this.copy_file(cx)))
            .on_action(cx.listener(|this, _: &gpui_base::input::Copy, w, cx| {
                this.copy_selected(w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleSource, w, cx| {
                this.toggle_source(w, cx);
            }))
            .on_action(cx.listener(|this, link: &actions::OpenLink, w, cx| {
                this.open_link(link, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Save, w, cx| this.save(w, cx)))
            .on_action(cx.listener(|this, _: &actions::ShowDetails, w, cx| {
                this.show_details(w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Retry, w, cx| this.retry(w, cx)))
            .on_action(cx.listener(|this, _: &actions::PlayPause, w, cx| {
                if this.at.is_video() {
                    this.play(Play::Toggle, w, cx);
                } else {
                    this.play_pause(cx);
                }
            }))
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| this.close(w, cx)))
            .on_action(cx.listener(|this, _: &accounts::Reply, w, cx| {
                this.ask(Workspace::reply_to_viewed, w, cx);
            }))
            .on_action(cx.listener(|this, react: &accounts::React, w, cx| {
                let key = react.key.clone();
                this.ask(|ws, w, cx| ws.react_to_viewed(key, w, cx), w, cx);
            }))
            .on_action(cx.listener(|this, quick: &accounts::QuickReact, w, cx| {
                let nth = quick.nth;
                this.ask(move |ws, w, cx| ws.quick_react_to_viewed(nth, w, cx), w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::PickReaction, w, cx| {
                this.ask(Workspace::pick_for_viewed, w, cx);
            }))
            .child(head)
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_row()
                    .child(previous)
                    .child(stage)
                    .child(next)
                    .children(message),
            )
            .children(bars)
            .children(under)
            .children(ask.map(|ask| div().flex_none().px(scaled(12.)).pb(spaced(8.)).child(ask)))
            .children(answers)
            .when(picking, |d| d.child(div().absolute().inset_0().occlude()))
            .into_any_element()
    }
}
