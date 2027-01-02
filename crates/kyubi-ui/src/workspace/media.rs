// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The files in messages: saving one, and opening what a message holds
//! (D300, D301;
//! [ui-and-keyboard.md, Files in messages](../../../../docs/ui-and-keyboard.md#files-in-messages)).
//!
//! `media::Save` has the panel's own account fetch the file whole
//! (`Command::FetchFile`), and then asks where it goes in the system's save
//! dialog, under the name the core gives it. Until the dialog opens the
//! message says that the file is being fetched, and the same action gives it
//! up. `media::Open` does what the core answers for the message
//! (`kyubi_core::received::message_opens`): an image, a video and a file that
//! claims to be text open in the viewer (`media_viewer.rs`), another file is saved, and
//! a link opens.
//!
//! No path is logged, put in a snapshot or kept, but for the folder saved to
//! last, until kyubi closes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eyeball_im::Vector;
use gpui::{
    Action, AnyElement, App, Context, FocusHandle, Global, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Task, Window, div, prelude::FluentBuilder as _,
};
use kyubi_core::layout::PanelId;
use kyubi_core::received::{MessageFile, Opens, message_opens};
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::downloads::{
    FileKey, InternetMark, NotFetched, NotSaved, ReceivedFile, Writes,
};
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowFile, RowKey, TimelineRow};
use tokio::sync::oneshot;

use super::Workspace;
use super::drawings::Where;
use super::key_tip::Words;
use super::player_page::{Volume, clock};
use super::previews::in_words;
use super::rich_rows::HIDDEN_LINK;
use super::rich_rows::actions::OpenLink;
use super::several_messages::MessageAct;
use super::sounds::Sound;
use super::status::StatusLine;
use super::tasks::{About, What};
use super::texts::claims_text;
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::theme::{OUTLINE, RADIUS_CONTROL, RADIUS_SMALL, scaled, spaced};

/// The widest a file's card is drawn, in design pixels.
pub(super) const CARD: f32 = 360.;
/// The same of one that shows the file's first lines.
const TEXT_CARD: f32 = 560.;
/// How many files a window saves at once: each is held in memory whole until
/// it is written, also while its dialog waits for the user.
const AT_ONCE: usize = 8;

pub mod actions {
    //! The files' actions, as the keymap and the palette name them.
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers and a string"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Save the file of a message: fetch it, and ask where it goes. While it
    /// is being fetched, stop. With no arguments, the selected message's.
    #[derive(Clone, PartialEq, Eq, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct Save {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
        /// Where to write the file, in place of asking. A file that is there
        /// already is not replaced.
        #[serde(default)]
        pub path: Option<String>,
    }

    impl std::fmt::Debug for Save {
        /// Without the path, which can name the user.
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("Save")
                .field("panel", &self.panel)
                .field("row", &self.row)
                .finish_non_exhaustive()
        }
    }

    /// Open what a message holds: its image, its video, its text file or the
    /// first drawing in its text in the media viewer; or else play its sound,
    /// or pause it; or else save its file; or else open its first link. With
    /// no arguments, the selected
    /// message's.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct Open {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
        /// The place of a drawing among those in the message's text, from 0,
        /// to open it and nothing else (D932).
        #[serde(default)]
        pub drawing: Option<usize>,
    }

    /// Jump in the sound that plays in a message.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct JumpInSound {
        /// How many seconds on, or back where it is negative.
        pub seconds: i32,
    }
}

/// The folder the first save dialog opens in: the user's downloads folder.
/// The binary finds it, since this crate reads no platform directories.
pub struct SaveFolder(pub PathBuf);

impl Global for SaveFolder {}

/// A file as one room of one account shows it.
type Place = (usize, RoomKey, FileKey);

/// Where a save is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Step {
    /// The account fetches the file.
    Fetching,
    /// The system asks the user where it goes.
    Asking,
    /// It is being written.
    Writing,
}

impl Step {
    /// The step's name in a snapshot.
    const fn name(self) -> &'static str {
        match self {
            Self::Fetching => "fetching",
            Self::Asking => "asking",
            Self::Writing => "writing",
        }
    }

    /// What a file's card says of it.
    const fn words(self) -> &'static str {
        match self {
            Self::Fetching => "Fetching the file",
            Self::Asking => "Choose where to save it",
            Self::Writing => "Saving",
        }
    }
}

/// A save under way. Dropped, it ends: nobody waits for the fetch any more,
/// which stops it.
struct Saving {
    step: Step,
    /// Where it is being written.
    target: Option<PathBuf>,
    /// The background task that the fetch is listed as.
    listed: u64,
    _task: Task<()>,
}

/// The window's saves.
#[derive(Default)]
pub(super) struct MediaUi {
    /// How loud files play.
    pub(super) volume: Volume,
    /// The sound of a message that was played last.
    pub(super) sound: Option<Sound>,
    saves: HashMap<Place, Saving>,
    /// The folder a file was last saved to, while kyubi runs.
    folder: Option<PathBuf>,
    pub(super) writes: Writes,
}

impl MediaUi {
    /// Notes the folder that files are saved to now.
    pub(super) fn saves_to(&mut self, folder: PathBuf) {
        self.folder = Some(folder);
    }

    /// Ends what is still being fetched for a removed account. A file that
    /// is there already is saved: the user is being asked where it goes, and
    /// an answer that did nothing would mislead.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.saves
            .retain(|(of, ..), saving| *of != account || saving.step != Step::Fetching);
        if self
            .sound
            .as_ref()
            .is_some_and(|sound| sound.is_of(account))
        {
            self.sound = None;
        }
    }

    /// Removes what is half written, as kyubi quits.
    pub(super) fn abandon(&self) {
        self.writes.abandon();
    }

    /// Has a save of `place` be at writing to `target`, for a view test.
    #[cfg(test)]
    pub(super) fn writing_for_test(&mut self, place: Place, target: &Path) {
        let saving = Saving {
            step: Step::Writing,
            target: Some(target.to_owned()),
            listed: 0,
            _task: Task::ready(()),
        };
        self.saves.insert(place, saving);
    }

    /// Whether another file is being written to `target`.
    fn writes_to(&self, target: &Path) -> bool {
        self.saves
            .values()
            .any(|saving| saving.target.as_deref() == Some(target))
    }
}

/// `name` as macOS's save dialog may be given it. From macOS 15 on, GPUI
/// 0.3.0 takes the last extension off the name the user chose where the name
/// has three parts and the second begins with the third, to undo an
/// extension the system adds at times (`prompt_for_new_path` in
/// `gpui_platform_macos`). `page.html.h` would be written as `page.html`,
/// which is not what the core allowed, over a file the dialog did not ask
/// about. A name of two parts is left alone, so the first full stop goes.
fn for_macos(name: &str) -> String {
    match name.split('.').collect::<Vec<_>>().as_slice() {
        [_, second, third] if second.starts_with(third) => name.replacen('.', "_", 1),
        _ => name.to_owned(),
    }
}

/// The file of a row that has one.
pub(super) fn file_of(row: &TimelineRow) -> Option<&RowFile> {
    row.source.as_deref()?.file.as_ref()
}

/// What a file's card says under its name: what it is and how large.
pub(super) fn card_words(file: &RowFile, step: Option<Step>) -> String {
    if let Some(step) = step {
        return step.words().to_owned();
    }
    let kind = match file.kind {
        FileKind::Image => "Image",
        FileKind::Video => "Video",
        FileKind::Audio => "Audio",
        FileKind::File => "File",
    };
    let length = file.length.map(|ms| clock(ms.saturating_mul(1000)));
    let said = [Some(kind.to_owned()), length, file.bytes.map(in_words)];
    said.into_iter().flatten().collect::<Vec<_>>().join(", ")
}

/// Said of a message that holds neither a file nor a link.
const NOTHING: &str = "Refused: the message has nothing to open";

/// The first link of message `row` in `panel`.
fn first_link(panel: PanelId, row: RowKey) -> OpenLink {
    OpenLink {
        panel: Some(panel.raw()),
        row: Some(row.0),
        link: 0,
        ask: false,
    }
}

impl Workspace {
    /// The rows `panel` shows of messages, with their account and room, for a
    /// timeline, a thread or an event panel.
    pub(super) fn message_rows(
        &self,
        panel: PanelId,
    ) -> Option<(usize, RoomKey, &Vector<TimelineRow>)> {
        let at = self.message_panel(panel)?;
        Some((at.account, at.room, self.rows_of(at)?))
    }

    /// The message `row` names in the panel `panel` names, or the selected
    /// one in the focused panel ([`Self::message_row`]).
    pub(super) fn find_message(
        &self,
        panel: Option<u64>,
        row: Option<u64>,
    ) -> Result<(PanelId, usize, RoomKey, &TimelineRow), &'static str> {
        let found = self.message_row(panel, row)?;
        let panel = self
            .panel_numbered(found.at.panel)
            .ok_or("Refused: no such panel")?;
        let row = self.row_at(found).ok_or("Refused: no such message")?;
        Ok((panel, found.at.account, found.at.room, row))
    }

    /// What `media::Open` does with the selected message.
    fn opens(&self, panel: PanelId, place: (usize, RoomKey), row: &TimelineRow) -> Opens {
        let file = match file_of(row) {
            // A drawing opens as an image does (D932).
            None if self.drawing_to_open(panel, place, row).is_some() => MessageFile::Image,
            None => MessageFile::None,
            Some(file) if file.kind == FileKind::Image => MessageFile::Image,
            Some(file) if file.kind == FileKind::Video => MessageFile::Video,
            Some(file) if file.kind == FileKind::Audio => MessageFile::Sound,
            Some(file) if claims_text(file) => MessageFile::Text,
            Some(_) => MessageFile::Other,
        };
        message_opens(file, self.find_link(&first_link(panel, row.key)).is_ok())
    }

    /// Whether the selected message holds a file, and whether it holds
    /// anything `media::Open` opens.
    pub(super) fn media_offered(&self) -> (bool, bool) {
        self.find_message(None, None)
            .map_or((false, false), |(panel, account, room, row)| {
                let opens = self.opens(panel, (account, room), row) != Opens::Nothing;
                (file_of(row).is_some(), opens)
            })
    }

    /// `media::Open`: opens what a message holds, as the core answers.
    pub(super) fn open_media(
        &mut self,
        action: &actions::Open,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (panel, row, opens, fetching) = match self.find_message(action.panel, action.row) {
            Ok((panel, account, room, row)) => {
                let saving = file_of(row).and_then(|f| self.saving((account, room, f.file)));
                let fetching = saving == Some(Step::Fetching);
                let opens = match action.drawing {
                    Some(_) => Opens::Viewer,
                    None => self.opens(panel, (account, room), row),
                };
                (panel, row.key, opens, fetching)
            }
            Err(why) => return self.say(why, cx),
        };
        let (raw, key) = (Some(panel.raw()), Some(row.0));
        self.status = None;
        match opens {
            Opens::Viewer => self.open_viewer(panel, (row, action.drawing), window, cx),
            // Opening does not give up what an earlier press began.
            Opens::Play => self.play_sound(panel, row, window, cx),
            Opens::Save if fetching => self.say("The file is being fetched already", cx),
            Opens::Save => {
                let save = actions::Save {
                    panel: raw,
                    row: key,
                    path: None,
                };
                self.save_media(&save, window, cx);
            }
            Opens::Link => {
                self.open_link(&first_link(panel, row), window, cx);
            }
            Opens::Nothing => {
                let hidden = self.find_link(&first_link(panel, row)).err() == Some(HIDDEN_LINK);
                self.say(if hidden { HIDDEN_LINK } else { NOTHING }, cx);
            }
        }
    }

    /// Puts `text` in the status line.
    pub(super) fn say(&mut self, text: impl Into<StatusLine>, cx: &mut Context<'_, Self>) {
        self.status = Some(text.into());
        self.data_revision += 1;
        cx.notify();
    }

    /// Puts `text` in the status line as something that did not succeed: what
    /// the start has to say once the window is open.
    pub fn say_failed(&mut self, text: impl Into<SharedString>, cx: &mut Context<'_, Self>) {
        self.say(StatusLine::failed(text), cx);
    }

    /// `media::Save`: fetches a message's file, asks where it goes, and
    /// writes it there; or gives up one that is still being fetched.
    pub(super) fn save_media(
        &mut self,
        action: &actions::Save,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if *action == actions::Save::default() && self.act_on_ticked(MessageAct::Save, window, cx) {
            return;
        }
        let found =
            self.find_message(action.panel, action.row)
                .and_then(|(_, account, room, row)| {
                    let file = file_of(row).ok_or("Refused: the message has no file")?;
                    Ok(((account, room, file.file), file.bytes))
                });
        let (place, bytes) = match found {
            Ok(found) => found,
            Err(why) => return self.say(why, cx),
        };
        self.status = None;
        match self.saving(place) {
            None => {}
            Some(Step::Fetching) => {
                if let Some(listed) = self.media.saves.get(&place).map(|saving| saving.listed) {
                    self.end_task(listed, cx);
                }
                return;
            }
            Some(Step::Asking | Step::Writing) => {
                return self.say("Refused: the file is being saved already", cx);
            }
        }
        if self.media.saves.len() >= AT_ONCE {
            let text = format!("Refused: {AT_ONCE} files are being saved already");
            return self.say(text, cx);
        }
        let (account, room, file) = place;
        let name = self.file_name(action);
        let (done, answer) = oneshot::channel();
        let fetch = Command::FetchFile { file, room, done };
        let asked = self
            .accounts
            .get(account)
            .filter(|model| !model.removed)
            .is_some_and(|model| model.handle.command(fetch).is_ok());
        if !asked {
            return self.say("Refused: the account is not connected", cx);
        }
        let path = action.path.as_ref().map(PathBuf::from);
        let task = cx.spawn_in(window, async move |this, cx| {
            let outcome = save(&this, place, answer, path, cx).await;
            // The last thing done here: it drops this task.
            let _closed = this.update(cx, |this, cx| {
                if let Some(saving) = this.media.saves.remove(&place)
                    && saving.step == Step::Fetching
                {
                    this.task_heard(saving.listed, 0, Item::Failed, None, cx);
                }
                this.file_came(place);
                match outcome {
                    Some(status) => this.say(status, cx),
                    None => this.moved(cx),
                }
            });
        });
        let what = What::Save {
            name,
            bytes,
            to: super::tasks::FetchedTo::Save,
        };
        let listed = self.begin_task(Some(account), what, vec![About::Unnamed], None, cx);
        let saving = Saving {
            step: Step::Fetching,
            target: None,
            listed,
            _task: task,
        };
        self.media.saves.insert(place, saving);
        self.moved(cx);
    }

    /// Fetches the file of background task `listed` no more.
    pub(super) fn give_up_save(&mut self, listed: u64, cx: &mut Context<'_, Self>) {
        self.media
            .saves
            .retain(|_, saving| saving.listed != listed || saving.step != Step::Fetching);
        self.task_heard(listed, 0, Item::NotSent, None, cx);
        self.say("The file is no longer being fetched", cx);
    }

    /// The name of the file `action` saves, as its row shows it.
    fn file_name(&self, action: &actions::Save) -> String {
        self.find_message(action.panel, action.row)
            .ok()
            .and_then(|(.., row)| Some(file_of(row)?.name.to_string()))
            .unwrap_or_else(|| "a file".to_owned())
    }

    /// Notes that a save goes on to its next step.
    fn moved(&mut self, cx: &mut Context<'_, Self>) {
        self.data_revision += 1;
        cx.notify();
    }

    /// Where the save of the file at `place` is, if there is one.
    pub(super) fn saving(&self, place: Place) -> Option<Step> {
        self.media.saves.get(&place).map(|saving| saving.step)
    }

    /// What the snapshot says of `row`'s file; none for a row without one.
    pub(super) fn file_state(
        &self,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
    ) -> Option<&'static str> {
        let file = file_of(row)?.file;
        Some(
            self.saving((account, room, file))
                .map(Step::name)
                .or_else(|| self.sound_state((account, room, file)))
                .unwrap_or("here"),
        )
    }

    /// What panel `p` shows of a message's file with its `text`, which is its
    /// caption or the file's name: an image's preview, or a card with the
    /// name, the size and a button that saves it.
    pub(super) fn with_media(
        &self,
        p: u64,
        place: (usize, RoomKey),
        row: &TimelineRow,
        asks: bool,
        text: AnyElement,
    ) -> AnyElement {
        // A video whose picture is not here has the card, which plays it.
        let video = file_of(row).is_some_and(|file| file.kind == FileKind::Video);
        if video && self.shows_poster(place, row) {
            return self.with_preview(p, place, row, asks, text);
        }
        match file_of(row) {
            Some(file) if file.kind != FileKind::Image => {
                if !file.captioned {
                    self.body_ends((p, row.key), None);
                }
                div()
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(scaled(4.))
                    .min_w_0()
                    .child(self.file_card(p, place, row.key, file))
                    .when(file.captioned, |d| {
                        d.child(div().w_full().min_w_0().child(text))
                    })
                    .into_any_element()
            }
            _ => self.with_preview(p, place, row, asks, text),
        }
    }

    /// The card of row `key`'s file. One that claims to be text shows its
    /// first lines where they are here, and opens the file where it is
    /// pressed (D570). One that claims to be a drawing has that under it, in
    /// place of its text until the reader asks for it (D1376).
    fn file_card(
        &self,
        p: u64,
        (account, room): (usize, RoomKey),
        key: RowKey,
        file: &RowFile,
    ) -> AnyElement {
        let t = &self.tokens;
        let step = self.saving((account, room, file.file));
        let words = card_words(file, step);
        let view = self.preview_view(p);
        let id = format!("kyubi.panel.{view}.{p}.row.{}", key.0);
        let save = self.focus_handles.get(&p).map(|focus| {
            let act = Box::new(actions::Save::default());
            self.save_button(p, key, step, format!("{id}.file.save"), focus.clone(), act)
        });
        if file.kind == FileKind::Audio && step.is_none() {
            return self.sound_card(p, (account, room), key, file, save);
        }
        let opens = claims_text(file) || file.kind == FileKind::Video;
        let at = Where {
            view,
            p,
            key,
            place: (account, room),
        };
        let drawing = self.render_file_drawing(at, file);
        let text = (claims_text(file) && self.file_text_stands(p, (account, room), key, file))
            .then(|| self.card_text((account, room), file))
            .flatten();
        let card = div()
            .id(SharedString::from(format!("file-{p}-{}", key.0)))
            .debug_selector(|| format!("file-{p}-{}", key.0))
            .w(scaled(if text.is_some() { TEXT_CARD } else { CARD }))
            .max_w_full()
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .bg(t.surface_raised)
            .overflow_hidden();
        let label = format!("{}, {words}", file.name);
        let card = if opens {
            let open = actions::Open {
                panel: Some(p),
                row: Some(key.0),
                drawing: None,
            };
            let hover = t.border;
            card.role(Role::Button)
                .aria_label(format!("Open {label}"))
                .cursor_pointer()
                .hover(move |d| d.border_color(hover))
                .pressable(format!("{id}.file"), move |_, window, cx| {
                    cx.stop_propagation();
                    window.dispatch_action(Box::new(open.clone()), cx);
                })
        } else {
            card.role(Role::Group)
                .aria_label(label)
                .accessibility_id(format!("{id}.file"))
        };
        let which = if file.kind == FileKind::Video {
            Icon::Play
        } else {
            Icon::File
        };
        let head = div()
            .w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(10.))
            .py(spaced(7.))
            .child(icon(which, 20.).text_color(t.text_muted))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .child(crate::emoji::text(file.name.to_string())),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(words),
                    ),
            )
            .children(save);
        let card = card.child(head).children(text);
        let Some(drawing) = drawing else {
            return card.into_any_element();
        };
        div()
            .w_full()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(4.))
            .min_w_0()
            .child(card)
            .child(drawing)
            .into_any_element()
    }

    /// The button that saves the file of row `key` of panel `p`, or gives it
    /// up while it is being fetched. Its tooltip names the key that `act` has
    /// where `focus` is.
    pub(super) fn save_button(
        &self,
        p: u64,
        key: RowKey,
        step: Option<Step>,
        id: String,
        focus: FocusHandle,
        act: Box<dyn Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        let (label, which) = match step {
            Some(Step::Fetching) => ("Stop fetching", Icon::Close),
            _ => ("Save", Icon::Download),
        };
        let save = actions::Save {
            panel: Some(p),
            row: Some(key.0),
            path: None,
        };
        let hover = (t.hover, t.text);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(label)
            .tooltip(self.key_tip_in(Words::say(label), vec![focus], move |_| {
                vec![act.boxed_clone()]
            }))
            .pressable(id, move |_, window, cx| {
                // The press is the button's, and not the row's too.
                cx.stop_propagation();
                window.dispatch_action(Box::new(save.clone()), cx);
            })
            .flex_none()
            .cursor_pointer()
            .p(scaled(5.))
            .rounded(RADIUS_SMALL)
            .text_color(t.text_muted)
            .hover(move |d| d.bg(hover.0).text_color(hover.1))
            .child(icon(which, 16.).text_color(t.text_muted))
            .into_any_element()
    }
}

/// Waits for the file at `place`, asks where it goes unless `path` says so,
/// and writes it. What to say of it, or nothing when the user closed the
/// dialog.
async fn save(
    this: &gpui::WeakEntity<Workspace>,
    place: Place,
    answer: oneshot::Receiver<Result<ReceivedFile, NotFetched>>,
    path: Option<PathBuf>,
    cx: &mut gpui::AsyncWindowContext,
) -> Option<StatusLine> {
    const NO_DIALOG: &str = "The file was not saved: the save dialog could not be opened";
    let file = match answer.await {
        Ok(Ok(file)) => file,
        Ok(Err(why)) => return Some(not_saved(&why)),
        Err(_stopped) => return Some(not_saved(&"the account is not connected")),
    };
    let asks = path.is_none();
    let target = if let Some(path) = path {
        path
    } else {
        let asked = this.update(cx, |this, cx| {
            this.step(place, Step::Asking, cx);
            let name = if cfg!(target_os = "macos") {
                for_macos(file.name())
            } else {
                file.name().to_owned()
            };
            cx.prompt_for_new_path(&this.save_folder(cx), Some(&name))
        });
        match asked.ok()?.await {
            Ok(Ok(Some(path))) => path,
            Ok(Ok(None)) => return None,
            Ok(Err(_)) | Err(_) => return Some(StatusLine::failed(NO_DIALOG)),
        }
    };
    let writing = this.update(cx, |this, cx| {
        if this.media.writes_to(&target) {
            return Err(NotSaved::Exists);
        }
        this.step(place, Step::Writing, cx);
        if let Some(saving) = this.media.saves.get_mut(&place) {
            saving.target = Some(target.clone());
        }
        let (target, writes) = (target.clone(), this.media.writes.clone());
        Ok(cx.background_executor().spawn(async move {
            // The dialog asks before it gives the name of a file that is
            // there. One that comes after its answer is not replaced.
            let replace = asks && target.try_exists().unwrap_or(false);
            file.save(&target, replace, &writes)
        }))
    });
    let written = match writing.ok()? {
        Ok(writing) => writing.await,
        Err(why) => Err(why),
    };
    if written.is_ok() && asks {
        let folder = target.parent().map(Path::to_path_buf);
        let _closed = this.update(cx, |this, _| this.media.folder = folder);
    }
    Some(match written {
        Ok(mark) => saved(mark),
        Err(why) => not_saved(&why),
    })
}

/// What is said of a file that was saved. That it carries no mark of a file
/// from the internet is said only where it could have carried one (D304).
fn saved(mark: InternetMark) -> StatusLine {
    match mark {
        InternetMark::Set | InternetMark::NoRoom | InternetMark::Unknown => "File saved".into(),
        InternetMark::Refused(_) => {
            "File saved, but the system could not mark it as coming from the internet".into()
        }
    }
}

/// What is said of a file that was not saved.
fn not_saved(why: &dyn std::fmt::Display) -> StatusLine {
    StatusLine::failed(format!("The file was not saved: {why}"))
}

impl Workspace {
    /// Notes the step the save at `place` is at.
    fn step(&mut self, place: Place, step: Step, cx: &mut Context<'_, Self>) {
        if let Some(saving) = self.media.saves.get_mut(&place) {
            let fetched = saving.step == Step::Fetching;
            saving.step = step;
            let listed = saving.listed;
            if fetched {
                self.task_heard(listed, 0, Item::Done, None, cx);
            }
        }
        self.moved(cx);
    }

    /// The folder the save dialog opens in.
    pub(super) fn save_folder(&self, cx: &App) -> PathBuf {
        let first = || cx.try_global::<SaveFolder>().map(|folder| folder.0.clone());
        self.media.folder.clone().or_else(first).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::{FileKind, InternetMark, RowFile, Step, card_words, for_macos, saved};
    use kyubi_core::text_file::TextClaim;
    use kyubi_matrix::account::downloads::FileKey;

    /// GPUI's rule, and names it leaves alone.
    #[test]
    fn a_name_loses_nothing_in_macos_dialog() {
        let shortened = |name: &str| match name.split('.').collect::<Vec<_>>()[..] {
            [_, second, third] => second.starts_with(third),
            _ => false,
        };
        for (name, offered) in [
            ("notes.txt.txt", "notes_txt.txt"),
            ("page.html.h", "page_html.h"),
            (".binrc.bin", "_binrc.bin"),
            ("a.tar.gz", "a.tar.gz"),
            ("a.b.txt.txt", "a.b.txt.txt"),
            ("notes.txt", "notes.txt"),
            ("photo", "photo"),
        ] {
            assert_eq!(for_macos(name), offered);
            assert!(!shortened(offered), "{offered}");
        }
    }

    /// Only a mark that could have been set and was not is worth a word
    /// (D304).
    #[test]
    fn a_disk_with_no_room_for_the_mark_is_not_warned_of() {
        for mark in [
            InternetMark::Set,
            InternetMark::NoRoom,
            InternetMark::Unknown,
        ] {
            assert_eq!(saved(mark).text().as_ref(), "File saved");
        }
        let refused = saved(InternetMark::Refused(Some(5)));
        assert!(refused.text().contains("could not mark it"));
    }

    #[test]
    fn a_card_says_what_the_file_is_until_it_is_being_saved() {
        let file = |kind, bytes| RowFile {
            file: FileKey(1),
            kind,
            name: "notes.txt".into(),
            bytes,
            length: None,
            captioned: false,
            text: TextClaim::Nothing,
            drawing: None,
        };
        let words = |kind, bytes| card_words(&file(kind, bytes), None);
        assert_eq!(words(FileKind::File, Some(2_300)), "File, 2 kB");
        assert_eq!(words(FileKind::Video, Some(12_300_000)), "Video, 12.3 MB");
        assert_eq!(words(FileKind::Audio, None), "Audio");
        assert_eq!(
            card_words(&file(FileKind::File, Some(1)), Some(Step::Fetching)),
            "Fetching the file"
        );
    }
}
