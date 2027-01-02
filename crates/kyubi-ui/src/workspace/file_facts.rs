// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the files of messages give away (D580 to D582, D584;
//! [ui-and-keyboard.md, Metadata of files](../../../../docs/ui-and-keyboard.md#metadata-of-files)).
//!
//! Drawing a row with a file asks its account's actor to look at the file
//! (`Command::LookAtFiles`), as an image's preview is asked for
//! (`previews.rs`). The actor decides through the core whether it looks, and
//! leaves out every value that may not be shown, so none is ever here.
//!
//! What is said by itself is a line under a message of the account's own,
//! and a note in the head of somebody else's where the user moderates the
//! room and asked for it (`row_notes.rs`). Everything else waits for
//! `media::ShowDetails`. `media::TellSender` puts a draft into the direct
//! chat with the sender that names the kinds; the user sends it, or does not.
//!
//! No value goes into the status line, a snapshot or a `Debug` output.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;
use std::rc::Rc;

use gpui::{
    Action, AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, canvas, div,
    prelude::FluentBuilder as _, px,
};
use jiff::tz::TimeZone;
use kyubi_core::exposure::{TraceKind, marks, may_tell, tally, value_shown, warns};
use kyubi_core::message_edit::{Forwarded, Placed};
use kyubi_matrix::account::actor::{AccountState, Command};
use kyubi_matrix::account::downloads::FileKey;
use kyubi_matrix::account::file_facts::{
    FileAnswer, FileFacts, FileWant, Found, OlderPhotos, OlderPhotosAsk,
};
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::links::LinkedEvent;
use kyubi_matrix::account::members::{ChatError, MembersCommand, chat_reply};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::previews::PreviewKey;
use kyubi_matrix::account::reach::OwnAsked;
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowKey, SendState, TimelineRow};
use kyubi_matrix::account::search::locate_reply;
use tokio::sync::mpsc;

use super::focused_row::{MessagePanel, PanelRow};
use super::forward::behind;
use super::media::file_of;
use super::message_ticks::actions::RowAlone;
use super::page_turns::AskedBy;
use super::saved_layouts::PanelAt;
use super::staged::InPlace as _;
use super::{PanelKind, Workspace, labels};
use crate::assets::{Icon, icon};
use crate::snapshot::MetadataSnap;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// The widest the details and the warning are drawn, in design pixels.
const WIDEST: f32 = 460.;

/// The narrowest a value is drawn beside its kind, in design pixels.
const VALUE: f32 = 96.;

pub mod actions {
    //! The actions on what a file gives away, as the keymap and the palette
    //! name them.
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Show what the file of a message gives away, such as where a picture
    /// was taken, or hide it again. With no arguments, the selected
    /// message's.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct ShowDetails {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
    }

    /// Hide the line that warns of what the user's own file gives away,
    /// until kyubi quits. With no arguments, the selected message's.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct HideWarning {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
    }

    /// Write to the sender of a file about what it gives away: opens the
    /// direct chat with a draft, which the user sends. Where there is no
    /// direct chat it asks first, and done once more it starts one. With no
    /// arguments, the selected message's.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct TellSender {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
    }

    /// Go to the newest message of the user's own whose file was found to
    /// give something away, and show what.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct ShowExposed {
        /// The account's position on the rail, from 1; any account of the
        /// window when absent.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Check the user's own older photos for what they give away: those in
    /// the messages Kyubi has. Each one that is not on this computer is
    /// downloaded for it, one every few seconds, which the homeserver sees.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct CheckOlderPhotos {
        /// The account's position on the rail, from 1; the focused panel's
        /// account when absent.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Stop checking older photos: the download under way ends, and no
    /// further one starts.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = media)]
    pub struct StopCheckingPhotos {
        /// The account's position on the rail, from 1; when absent, every
        /// account of the window whose photos are being checked.
        #[serde(default)]
        pub account: Option<usize>,
    }
}

/// A file as one room of one account shows it: whether it is looked at
/// depends on the room.
type Place = (usize, RoomKey, FileKey);

/// A file of the account's own that was looked at.
struct Seen {
    room: RoomKey,
    /// The message, where the room's timeline had it.
    row: Option<RowKey>,
    /// When it was sent, in milliseconds since the Unix epoch.
    sent: u64,
    kinds: Vec<TraceKind>,
}

/// A question about a new direct chat, or a wait for one.
struct Telling {
    at: PanelAt,
    row: RowKey,
    account: usize,
    /// The user has said yes, or has not been asked yet.
    waits: bool,
    /// What there is to ask of an account of the user's own (D821).
    own: Option<OwnAsked>,
}

/// How many of an account's own files were looked at since kyubi started,
/// for the privacy dashboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct MediaExposure {
    /// How many were looked at.
    pub(super) looked: usize,
    /// How many of these hold a place.
    pub(super) places: usize,
    /// How many of these hold something else, and no place.
    pub(super) others: usize,
}

/// What the window knows of what files give away.
pub(super) struct FileFactsUi {
    answers: HashMap<Place, FileAnswer>,
    /// What was asked for and is not asked for again. Drawing only reads
    /// the workspace, so it is behind a cell.
    asked: RefCell<HashSet<Place>>,
    /// What to ask once more when its answer is in, since the file may have
    /// come meanwhile.
    again: HashSet<Place>,
    /// The messages whose details are open, by panel.
    open: HashMap<(u64, RowKey), Place>,
    /// The details to scroll into view when they are next drawn: just
    /// opened, or grown by the first answer about their file.
    reveal: Rc<Cell<Option<(u64, RowKey)>>>,
    /// The warnings the user hid.
    hidden: HashSet<Place>,
    /// The accounts' own files, whatever became of `answers`.
    seen: HashMap<(usize, FileKey), Seen>,
    /// What a check of each account's older photos would do, or does.
    older: HashMap<usize, OlderPhotos>,
    /// The accounts asked for a check that have not said yet that it runs.
    /// What they say before that is a count made earlier.
    asked_check: HashSet<usize>,
    telling: Option<Telling>,
    wants: mpsc::UnboundedSender<(usize, FileWant)>,
}

impl FileFactsUi {
    /// Nothing yet, with the task that carries the asks to the actors.
    pub(super) fn new(cx: &mut Context<'_, Workspace>) -> Self {
        let (wants, mut asked) = mpsc::unbounded_channel::<(usize, FileWant)>();
        cx.spawn(async move |this, cx| {
            while let Some(first) = asked.recv().await {
                let mut by_account: HashMap<usize, Vec<FileWant>> = HashMap::new();
                let mut next = Some(first);
                while let Some((account, want)) = next {
                    by_account.entry(account).or_default().push(want);
                    next = asked.try_recv().ok();
                }
                let told = this.update(cx, |this, _| {
                    for (account, wants) in by_account {
                        if let Some(model) = this.accounts.get(account).filter(|m| !m.removed) {
                            // A stopped account is asked again once it syncs.
                            let _stopped = model.handle.command(Command::LookAtFiles { wants });
                        }
                    }
                });
                if told.is_err() {
                    break;
                }
            }
        })
        .detach();
        Self {
            answers: HashMap::new(),
            asked: RefCell::default(),
            again: HashSet::new(),
            open: HashMap::new(),
            reveal: Rc::default(),
            hidden: HashSet::new(),
            seen: HashMap::new(),
            older: HashMap::new(),
            asked_check: HashSet::new(),
            telling: None,
            wants,
        }
    }

    fn ask(&self, place: Place) {
        let (account, room, file) = place;
        let asked = self.open.values().any(|open| *open == place);
        // The task ends only with the workspace.
        let _closed = self.wants.send((account, FileWant { file, room, asked }));
    }

    /// What is known of the file at `place`, having asked if nothing did
    /// since the last reason to.
    fn draw(&self, place: Place) -> Option<&FileAnswer> {
        if self.asked.borrow_mut().insert(place) {
            self.ask(place);
        }
        self.answers.get(&place)
    }

    /// What the file at `place` was found to hold, asking for nothing.
    fn facts(&self, place: Place) -> Option<&FileFacts> {
        match self.answers.get(&place)? {
            FileAnswer::Facts(facts) => Some(facts),
            _ => None,
        }
    }

    /// Lets account `of`'s files, or everyone's where `of` is `None`, be
    /// asked about again when they are drawn: a setting, the account's state
    /// or its power in a room changed. What was said stays until then. One
    /// account's state never makes another ask (D11).
    pub(super) fn ask_again(&self, of: Option<usize>, room: Option<RoomKey>) {
        self.asked.borrow_mut().retain(|(account, at, _)| {
            of.is_some_and(|of| of != *account) || room.is_some_and(|room| room != *at)
        });
    }

    /// Asks once more about the file at `place`, which may be on this
    /// computer only now.
    fn came(&mut self, place: Place) {
        match self.answers.get(&place) {
            Some(FileAnswer::NotHere { .. }) => self.ask(place),
            None if self.asked.borrow().contains(&place) => {
                self.again.insert(place);
            }
            _ => {}
        }
    }

    /// Drops a removed account's files.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.answers.retain(|(of, ..), _| *of != account);
        self.asked.borrow_mut().retain(|(of, ..)| *of != account);
        self.again.retain(|(of, ..)| *of != account);
        self.open.retain(|_, (of, ..)| *of != account);
        self.hidden.retain(|(of, ..)| *of != account);
        self.seen.retain(|(of, _), _| *of != account);
        self.photos_unknown(account);
        self.telling.take_if(|telling| telling.account == account);
    }

    /// Forgets the check of `account`'s older photos and the last count: the
    /// account stopped, which ends a check without a word (D584).
    pub(super) fn photos_unknown(&mut self, account: usize) {
        self.older.remove(&account);
        self.asked_check.remove(&account);
    }

    /// How much is kept, of any account.
    #[cfg(test)]
    pub(super) fn kept(&self) -> usize {
        let by_file = self.answers.len() + self.asked.borrow().len() + self.again.len();
        by_file + self.open.len() + self.hidden.len() + self.seen.len() + self.older.len()
    }

    /// Drops what is kept by the number of a panel that is not in `live`.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.open.retain(|(panel, _), _| live.contains(panel));
        self.telling
            .take_if(|telling| !live.contains(&telling.at.panel.raw()));
    }

    /// Whether the details of row `row` of panel `panel` are open.
    fn is_open(&self, panel: u64, row: RowKey) -> bool {
        self.open.contains_key(&(panel, row))
    }

    fn telling(&self, panel: u64, row: RowKey) -> Option<&Telling> {
        self.telling
            .as_ref()
            .filter(|telling| telling.at.panel.raw() == panel && telling.row == row)
    }
}

/// A kind in words, as it follows "holds".
const fn kind_words(kind: TraceKind) -> &'static str {
    match kind {
        TraceKind::Place => "location",
        TraceKind::Time => "date and time",
        TraceKind::Serial => "serial number or other unique ID",
        TraceKind::Person => "name of a person",
        TraceKind::Software => "software or computer",
        TraceKind::Thumbnail => "small copy of the picture",
        TraceKind::Other => "other hidden data",
        TraceKind::Camera => "camera or phone",
        TraceKind::Lens => "lens",
        TraceKind::Exposure => "exposure",
    }
}

/// A kind's name in a snapshot.
const fn kind_name(kind: TraceKind) -> &'static str {
    match kind {
        TraceKind::Place => "place",
        TraceKind::Time => "time",
        TraceKind::Serial => "serial",
        TraceKind::Person => "person",
        TraceKind::Software => "software",
        TraceKind::Thumbnail => "thumbnail",
        TraceKind::Other => "other",
        TraceKind::Camera => "camera",
        TraceKind::Lens => "lens",
        TraceKind::Exposure => "exposure",
    }
}

/// The kinds in words, in the order they are given.
fn kinds_words(kinds: &[TraceKind]) -> String {
    let words: Vec<_> = kinds.iter().copied().map(kind_words).collect();
    words.join(", ")
}

/// What a file is called.
const fn file_words(kind: FileKind) -> &'static str {
    match kind {
        FileKind::Image => "picture",
        FileKind::Video => "video",
        FileKind::Audio | FileKind::File => "file",
    }
}

/// What the line under a message of the account's own says.
fn warning_words(file: FileKind, kinds: &[TraceKind]) -> String {
    format!(
        "Your {} still holds metadata that others in the room can read: {}.",
        file_words(file),
        kinds_words(kinds)
    )
}

/// The draft that tells the sender of a file, sent at `sent` in milliseconds
/// since the Unix epoch, what it gives away. It holds nothing the sender
/// wrote: the file's name could be a link or a mention, and may come from an
/// encrypted room.
fn draft_words(file: FileKind, kinds: &[TraceKind], sent: Option<u64>) -> String {
    let what = file_words(file);
    let mut text = format!("The {what} you posted");
    if let Some(when) = sent.and_then(|ms| labels::time_text(ms, &TimeZone::UTC)) {
        let _infallible = write!(text, " on {when} UTC");
    }
    let _infallible = write!(
        text,
        " still holds metadata that others can read: {}. You may want to delete it and post it \
         again without.",
        kinds_words(kinds)
    );
    text
}

/// What is said when a check of older photos has ended: `exposed` of the
/// user's files that were looked at give something away, and `missing`
/// photos are still to be downloaded, if that is known.
fn ended_words(exposed: usize, missing: Option<usize>) -> String {
    let found = match exposed {
        0 => "No file of yours that Kyubi has looked at gives anything away".to_owned(),
        1 => "1 file of yours gives something away".to_owned(),
        n => format!("{n} files of yours give something away"),
    };
    let rest = match missing {
        Some(0) => String::new(),
        Some(1) => ". 1 photo was not downloaded, so it is not checked".to_owned(),
        Some(n) => format!(". {n} photos were not downloaded, so they are not checked"),
        None => ". Kyubi could not read every room, so some may not be checked".to_owned(),
    };
    format!("The check has ended. {found}{rest}")
}

/// The notes under what a file was found to hold.
fn notes(facts: &FileFacts, file: FileKind) -> Vec<&'static str> {
    let mut notes = Vec::new();
    let has = |which: fn(&Found) -> bool| facts.found.iter().any(which);
    if facts.found.is_empty() {
        notes.push("Kyubi found nothing that gives anything away.");
    }
    if has(|found| found.held) {
        notes.push(
            "Somebody else sent this, so Kyubi names what is in it and does not show what it \
             says. Whoever saves the file can read it.",
        );
    }
    if has(|found| value_shown(found.kind, false)) {
        notes.push(match file {
            FileKind::Image => {
                "Camera, lens and exposure can tell which phone or camera took the picture, and \
                 link it to others by the same person."
            }
            _ => {
                "Camera, lens and exposure can tell which phone or camera made this, and link it \
                 to others by the same person."
            }
        });
    }
    if facts.unread {
        notes.push("It may hold more that Kyubi does not read.");
    }
    if facts.own && !facts.found.is_empty() {
        notes.push("Deleting the message does not reach those who saved the file already.");
    }
    notes
}

/// What the details say where the file was not read.
const fn state_words(answer: Option<&FileAnswer>, file: FileKind) -> &'static str {
    match answer {
        None | Some(FileAnswer::NotLooked) => "Looking at the file",
        Some(FileAnswer::NotHere { waits: true }) => {
            "Kyubi has only a small copy of your picture. It downloads the whole one within a few \
             minutes to check it."
        }
        Some(FileAnswer::NotHere { waits: false }) => match file {
            FileKind::Image => {
                "Kyubi has only a small copy of this picture, which holds no metadata. Open the \
                 picture or save the file to check it."
            }
            _ => "The file is not on this computer. Save it to check it.",
        },
        Some(FileAnswer::NotRead) => "Kyubi does not read the metadata of such files yet.",
        Some(FileAnswer::Facts(_)) => "",
    }
}

/// The answer's name in a snapshot.
const fn state_name(answer: Option<&FileAnswer>) -> &'static str {
    match answer {
        None => "looking",
        Some(FileAnswer::NotLooked) => "not_looked",
        Some(FileAnswer::NotHere { waits: true }) => "waits",
        Some(FileAnswer::NotHere { waits: false }) => "not_here",
        Some(FileAnswer::NotRead) => "not_read",
        Some(FileAnswer::Facts(facts)) if facts.found.is_empty() => "nothing",
        Some(FileAnswer::Facts(_)) => "found",
    }
}

/// Whether a row is a message that others may have, so that its file is
/// worth looking at.
const fn is_sent(row: &TimelineRow) -> bool {
    !matches!(row.send_state, SendState::Sending | SendState::Failed(_))
}

/// The file of a row that was sent, at its place.
fn place_of((account, room): (usize, RoomKey), row: &TimelineRow) -> Option<Place> {
    let file = file_of(row).filter(|_| is_sent(row))?;
    Some((account, room, file.file))
}

impl Workspace {
    /// Takes what came of looking at a file of `account`, unless the account
    /// has been removed since, and measures the rows that show it again.
    pub(super) fn file_looked_at(
        &mut self,
        account: usize,
        room: RoomKey,
        file: FileKey,
        answer: FileAnswer,
        cx: &mut Context<'_, Self>,
    ) {
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            return;
        }
        let place = (account, room, file);
        if let FileAnswer::Facts(facts) = &answer
            && facts.own
        {
            let row = self
                .accounts
                .get(account)
                .and_then(|m| m.timelines.get(&room))
                .into_iter()
                .flatten()
                .find(|row| file_of(row).is_some_and(|f| f.file == file))
                .map(|row| (row.key, row.time));
            let sent = row.and_then(|(_, time)| time).or(facts.sent);
            let seen = Seen {
                room,
                row: row.map(|(key, _)| key),
                sent: sent.unwrap_or_default(),
                kinds: facts.kinds(),
            };
            let kinds = seen.kinds.clone();
            let before = self.file_facts.seen.insert((account, file), seen);
            // The privacy dashboard counts the own files by what they hold.
            if before.is_none_or(|before| before.kinds != kinds) {
                self.privacy_changed(cx);
            }
        }
        if self.file_facts.answers.get(&place) == Some(&answer) {
            self.file_facts.again.remove(&place);
            return;
        }
        let first = !self.file_facts.answers.contains_key(&place);
        let mut open = self.file_facts.open.iter();
        let opened = open.find(|(_, open)| **open == place).map(|(at, _)| *at);
        self.file_facts.answers.insert(place, answer);
        if self.file_facts.again.remove(&place) {
            self.file_facts.came(place);
        }
        if first && opened.is_some() {
            self.file_facts.reveal.set(opened);
            self.say_details(place);
        }
        self.remeasure_file(place);
        self.data_revision += 1;
    }

    /// A file of a message came to this computer: its image was shown, or it
    /// was saved.
    pub(super) fn file_came(&mut self, place: Place) {
        self.file_facts.came(place);
    }

    /// The preview of an image came, which may be the file itself.
    pub(super) fn preview_came(&mut self, account: usize, room: RoomKey, preview: PreviewKey) {
        let files: HashSet<FileKey> = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .into_iter()
            .flatten()
            .filter_map(|row| row.source.as_deref())
            .filter(|source| source.image.is_some_and(|image| image.preview == preview))
            .filter_map(|source| source.file.as_ref())
            .map(|file| file.file)
            .collect();
        for file in files {
            self.file_facts.came((account, room, file));
        }
    }

    fn remeasure_file(&self, (account, room, file): Place) {
        self.remeasure_rows(account, room, &|row| {
            file_of(row).is_some_and(|f| f.file == file)
        });
    }

    /// Whether the line that warns of the file at `place`, which holds
    /// `facts`, stands under its message.
    fn is_warned(&self, place: Place, facts: &FileFacts) -> bool {
        let hidden = self.file_facts.hidden.contains(&place);
        warns(facts.own, facts.check_own, hidden, &facts.kinds())
    }

    /// The kinds a moderator's note in the head of `row` names (D582), if it
    /// has one.
    pub(super) fn marked_kinds(&self, at: (usize, RoomKey), row: &TimelineRow) -> Option<String> {
        let facts = self.file_facts.facts(place_of(at, row)?)?;
        let kinds = facts.kinds();
        marks(facts.own, facts.mark, facts.may_delete, &kinds).then(|| kinds_words(&kinds))
    }

    /// What the snapshot says of what `row`'s file gives away in panel `p`:
    /// kinds alone, and only those the window shows.
    pub(super) fn metadata_snap(
        &self,
        p: u64,
        at: (usize, RoomKey),
        row: &TimelineRow,
    ) -> Option<MetadataSnap> {
        let place = place_of(at, row)?;
        let answer = self.file_facts.answers.get(&place);
        let facts = self.file_facts.facts(place);
        let open = self.file_facts.is_open(p, row.key);
        let warned = facts.is_some_and(|facts| self.is_warned(place, facts));
        let marked = self.marked_kinds(at, row).is_some();
        let kinds = facts
            .filter(|_| open || warned || marked)
            .map_or_else(Vec::new, FileFacts::kinds);
        Some(MetadataSnap {
            state: if open || warned || marked {
                state_name(answer)
            } else {
                "closed"
            },
            open,
            warned,
            marked,
            asks_chat: self
                .file_facts
                .telling(p, row.key)
                .is_some_and(|telling| !telling.waits),
            kinds: kinds.into_iter().map(kind_name).collect(),
        })
    }

    /// `body`, what panel `p` shows of `row`'s message, with what its file
    /// gives away under it: the details where they are open, or else the
    /// warning where the core says so.
    pub(super) fn with_file_facts(
        &self,
        p: u64,
        at: (usize, RoomKey),
        row: &TimelineRow,
        body: AnyElement,
    ) -> AnyElement {
        let (Some(place), Some(file)) = (place_of(at, row), file_of(row)) else {
            return body;
        };
        let answer = self.file_facts.draw(place);
        let below = if self.file_facts.is_open(p, row.key) {
            Some(self.render_details(p, row, file.kind, answer))
        } else {
            self.file_facts
                .facts(place)
                .filter(|facts| self.is_warned(place, facts))
                .map(|facts| self.render_warning(p, row, file.kind, facts))
        };
        let Some(below) = below else {
            return body;
        };
        div()
            .w_full()
            .min_w_0()
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(6.))
            .child(body)
            .child(below)
            .into_any_element()
    }

    /// Draws nothing, and scrolls the list around it until the details of
    /// row `key` are in view, once after they were opened: under a tall
    /// picture they would open below the edge of the panel.
    ///
    /// Not with `Window::request_autoscroll`: the list then draws its rows
    /// twice in one frame, and gpui 0.3.0 keeps the accessibility nodes of
    /// the first time, which stops a development build at a duplicate.
    fn reveal_details(&self, p: u64, key: RowKey) -> impl gpui::IntoElement + use<> {
        let reveal = Rc::clone(&self.file_facts.reveal);
        let list = self
            .panel_numbered(p)
            .and_then(|panel| self.message_panel(panel))
            .and_then(|at| self.list_at(at).cloned());
        canvas(
            move |details, window, cx| {
                if reveal.get() != Some((p, key)) {
                    return;
                }
                reveal.set(None);
                let view = window.content_mask().bounds;
                let below = details.bottom() - view.bottom();
                let above = details.top() - view.top();
                // Of details taller than the panel, the top.
                let by = below.max(px(0.)).min(above);
                if let Some(list) = list
                    && by != px(0.)
                {
                    // The list is being drawn, and cannot be moved until
                    // that is done.
                    window.defer(cx, move |window, _| {
                        list.scroll_by(by);
                        window.refresh();
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .size_full()
    }

    /// The box the warning and the details are drawn in.
    fn facts_box(
        &self,
        p: u64,
        key: RowKey,
        name: &str,
        label: String,
    ) -> gpui::Stateful<gpui::Div> {
        let t = &self.tokens;
        let view = self.preview_view(p);
        let selector = format!("{name}-{p}-{}", key.0);
        div()
            .id(SharedString::from(selector.clone()))
            .debug_selector(move || selector)
            .role(Role::Group)
            .aria_label(label)
            .accessibility_id(format!("kyubi.panel.{view}.{p}.row.{}.{name}", key.0))
            .w(scaled(WIDEST))
            .max_w_full()
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .px(scaled(10.))
            .py(spaced(8.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .bg(t.surface_raised)
            .text_size(scaled(12.5))
    }

    /// A button under a file, that acts on row `key` of panel `p`.
    fn facts_button(
        &self,
        p: u64,
        key: RowKey,
        name: &str,
        label: &'static str,
        act: Vec<Box<dyn Action>>,
    ) -> AnyElement {
        let view = self.preview_view(p);
        let id = format!("kyubi.panel.{view}.{p}.row.{}.{name}", key.0);
        let selector = format!("{name}-{p}-{}", key.0);
        div()
            .flex_none()
            .debug_selector(move || selector)
            .child(self.text_button_for(p, id, label, false, act))
            .into_any_element()
    }

    /// The button that asks to delete the message `row` of panel `p`, where
    /// it may be deleted from there: that message alone, whatever is ticked.
    fn delete_button(&self, p: u64, row: &TimelineRow) -> Option<AnyElement> {
        let at = self.messages_at(self.panel_numbered(p)?)?;
        if !self.offers_deletion(at, row) {
            return None;
        }
        let key = row.key.0;
        let select: Box<dyn Action> = if at.thread.is_some() {
            Box::new(super::threads::actions::SelectRow { row: key })
        } else {
            Box::new(crate::accounts::SelectRow { row: key })
        };
        let alone = Box::new(RowAlone { row: key });
        let delete = Box::new(super::message_edit::actions::DeleteMessage);
        let id = format!(
            "kyubi.panel.{}.{p}.row.{key}.metadata.delete",
            self.preview_view(p)
        );
        let acts: Vec<Box<dyn Action>> = vec![alone, select, delete];
        let button = self.text_button_for(p, id, "Delete message", false, acts);
        Some(
            div()
                .flex_none()
                .debug_selector(move || format!("metadata.delete-{p}-{key}"))
                .child(button)
                .into_any_element(),
        )
    }

    fn details_button(&self, p: u64, key: RowKey, label: &'static str) -> AnyElement {
        let show = actions::ShowDetails {
            panel: Some(p),
            row: Some(key.0),
        };
        self.facts_button(p, key, "metadata.details", label, vec![Box::new(show)])
    }

    /// The line under a message of the account's own.
    fn render_warning(
        &self,
        p: u64,
        row: &TimelineRow,
        file: FileKind,
        facts: &FileFacts,
    ) -> AnyElement {
        let t = &self.tokens;
        let words = warning_words(file, &facts.kinds());
        let hide = actions::HideWarning {
            panel: Some(p),
            row: Some(row.key.0),
        };
        self.facts_box(p, row.key, "exposed", words.clone())
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(scaled(8.))
                    .child(icon(Icon::Warning, 15.).flex_none().text_color(t.warning))
                    .child(div().flex_1().min_w_0().child(words)),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(6.))
                    .child(self.details_button(p, row.key, "Show details"))
                    .children(self.delete_button(p, row))
                    .child(self.facts_button(
                        p,
                        row.key,
                        "metadata.hide",
                        "Hide",
                        vec![Box::new(hide)],
                    )),
            )
            .into_any_element()
    }

    /// The details of a message's file.
    fn render_details(
        &self,
        p: u64,
        row: &TimelineRow,
        file: FileKind,
        answer: Option<&FileAnswer>,
    ) -> AnyElement {
        let t = &self.tokens;
        let facts = match answer {
            Some(FileAnswer::Facts(facts)) => Some(facts),
            _ => None,
        };
        let found = facts.map_or(&[][..], |facts| &facts.found);
        let mut notes = facts.map_or_else(Vec::new, |facts| notes(facts, file));
        if facts.is_none() {
            notes.push(state_words(answer, file));
        }
        let lines: Vec<(&'static str, Option<String>)> = found
            .iter()
            .map(|found| {
                let says = if found.held {
                    Some("not shown".to_owned())
                } else {
                    (!found.values.is_empty()).then(|| found.values.join(", "))
                };
                (kind_words(found.kind), says)
            })
            .collect();
        let mut label = "Metadata of the file".to_owned();
        for (kind, says) in &lines {
            let _infallible = write!(label, ". {kind}");
            if let Some(says) = says {
                let _infallible = write!(label, ": {says}");
            }
        }
        for note in &notes {
            let _infallible = write!(label, ". {note}");
        }
        let muted = |text: String| div().text_color(t.text_muted).child(text);
        let told = self.file_facts.telling(p, row.key);
        let asks = told.is_some_and(|telling| !telling.waits);
        let own = told.and_then(|telling| Some((telling.account, telling.own?)));
        let own = own.map(|(account, asked)| {
            let id = format!("metadata-{p}-{}", row.key.0);
            let (line, says) = self.own_ask_line(&id, account, asked, row.sender_id.as_deref());
            let _infallible = write!(label, ". {says}");
            line
        });
        let tells = facts.is_some_and(|facts| self.may_tell_of(p, row, facts));
        let tell = actions::TellSender {
            panel: Some(p),
            row: Some(row.key.0),
        };
        // The viewer does not draw every type of picture, HEIC for one, so
        // the file can always be saved instead.
        let away = matches!(answer, Some(FileAnswer::NotHere { waits: false }));
        let (panel, key) = (Some(p), Some(row.key.0));
        let open = (away && file == FileKind::Image).then(|| {
            let open = super::media::actions::Open {
                panel,
                row: key,
                drawing: None,
            };
            let act: Vec<Box<dyn Action>> = vec![Box::new(open)];
            self.facts_button(p, row.key, "metadata.open", "Open picture", act)
        });
        let save = away.then(|| {
            let save = super::media::actions::Save {
                panel,
                row: key,
                path: None,
            };
            let act: Vec<Box<dyn Action>> = vec![Box::new(save)];
            self.facts_button(p, row.key, "metadata.save", "Save file", act)
        });
        self.facts_box(p, row.key, "metadata", label)
            .relative()
            .child(self.reveal_details(p, row.key))
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Metadata"),
            )
            .children(lines.into_iter().enumerate().map(|(i, (kind, says))| {
                div()
                    .flex()
                    .flex_row()
                    // In a narrow panel the value goes under its kind.
                    .flex_wrap()
                    .items_start()
                    .gap_x(scaled(10.))
                    .child(
                        muted(super::trust_mark::capitalised(kind))
                            .flex_none()
                            .w(scaled(150.))
                            .max_w_full(),
                    )
                    .children(says.map(|says| {
                        let selector = format!("metadata.value-{p}-{}-{i}", row.key.0);
                        div()
                            .debug_selector(move || selector)
                            .flex_1()
                            .min_w(scaled(VALUE))
                            .max_w_full()
                            .child(crate::emoji::text(says))
                    }))
            }))
            .children(notes.into_iter().map(|note| muted(note.to_owned())))
            .when(asks, |d| {
                d.child(div().child(
                    "You have no direct chat with the sender yet. Start one? Nothing is sent to \
                     them but the invitation until you send the draft.",
                ))
            })
            .children(own)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(6.))
                    .children(open)
                    .children(save)
                    .children(tells.then(|| {
                        let label = if asks {
                            "Start a direct chat"
                        } else {
                            "Tell the sender"
                        };
                        let act: Vec<Box<dyn Action>> = vec![Box::new(tell)];
                        self.facts_button(p, row.key, "metadata.tell", label, act)
                    }))
                    .children(
                        facts
                            .filter(|facts| facts.own && !facts.found.is_empty())
                            .and_then(|_| self.delete_button(p, row)),
                    )
                    .child(self.details_button(p, row.key, "Close")),
            )
            .into_any_element()
    }

    /// Whether `media::TellSender` may write to the sender of `row` in panel
    /// `p` (MX-6). A message another account decrypted has no sender to
    /// write to here: this account could not have read it (D46).
    fn may_tell_of(&self, p: u64, row: &TimelineRow, facts: &FileFacts) -> bool {
        let known = row.sender.is_some() && row.pool.is_none();
        let open = self.file_facts.is_open(p, row.key);
        may_tell(row.own || facts.own, open, known, &facts.kinds())
    }

    /// The row `panel` and `row` name, with the place of its file.
    fn file_row(
        &self,
        panel: Option<u64>,
        row: Option<u64>,
    ) -> Result<(PanelRow, Place, &TimelineRow), &'static str> {
        let found = self.message_row(panel, row)?;
        let row = self.row_at(found).ok_or("Refused: no such message")?;
        let place = place_of((found.at.account, found.at.room), row)
            .ok_or("Refused: the message has no file that was sent")?;
        Ok((found, place, row))
    }

    /// What the palette offers of the selected message's file: its details,
    /// hiding its warning, and telling its sender.
    pub(super) fn file_facts_offered(&self) -> (bool, bool, bool) {
        let Ok((found, place, row)) = self.file_row(None, None) else {
            return (false, false, false);
        };
        let facts = self.file_facts.facts(place);
        (
            true,
            facts.is_some_and(|facts| self.is_warned(place, facts)),
            facts.is_some_and(|facts| self.may_tell_of(found.at.panel, row, facts)),
        )
    }

    /// `media::ShowDetails`: shows what a message's file gives away, or
    /// hides it again.
    pub(super) fn show_file_details(
        &mut self,
        action: &actions::ShowDetails,
        cx: &mut Context<'_, Self>,
    ) {
        let (found, place) = match self.file_row(action.panel, action.row) {
            Ok((found, place, _)) => (found, place),
            Err(why) => return self.say(why, cx),
        };
        let at = (found.at.panel, found.row);
        self.status = None;
        if self.file_facts.open.remove(&at).is_some() {
            // Kyubi stops looking at a file nobody asks about any more.
            self.file_facts.ask(place);
            if self.file_facts.telling(at.0, at.1).is_some() {
                self.file_facts.telling = None;
            }
            self.remeasure_row(found);
            self.data_revision += 1;
            cx.notify();
        } else {
            self.open_details(found, place, cx);
        }
    }

    /// Shows the details of `found`, whose file is at `place`.
    fn open_details(&mut self, found: PanelRow, place: Place, cx: &mut Context<'_, Self>) {
        self.file_facts
            .open
            .insert((found.at.panel, found.row), place);
        let known = matches!(
            self.file_facts.answers.get(&place),
            Some(FileAnswer::Facts(_) | FileAnswer::NotRead)
        );
        if !known {
            self.file_facts.answers.remove(&place);
        }
        // Asked for now, the file may be looked at though it was not before;
        // and what is known may still be taken back by the answer to an
        // earlier look, which this one's follows.
        self.file_facts.asked.borrow_mut().insert(place);
        self.file_facts.ask(place);
        self.say_details(place);
        self.file_facts
            .reveal
            .set(Some((found.at.panel, found.row)));
        self.bring_near(found);
        self.remeasure_row(found);
        self.data_revision += 1;
        cx.notify();
    }

    /// Shows the details of row `row` of `panel`, which the media viewer
    /// showed.
    pub(super) fn open_details_of(&mut self, panel: u64, row: RowKey, cx: &mut Context<'_, Self>) {
        match self.file_row(Some(panel), Some(row.0)) {
            Ok((found, place, _)) => self.open_details(found, place, cx),
            Err(why) => self.say(why, cx),
        }
    }

    /// Says in the status line what the file at `place` holds, by kind: the
    /// details may be drawn where nobody looks, and a screen reader reads
    /// the line.
    fn say_details(&mut self, place: Place) {
        let kind = |facts: &FileFacts| match facts.found.as_slice() {
            [] => "Kyubi found nothing in the file that gives anything away".to_owned(),
            _ => format!("The file holds: {}", kinds_words(&facts.kinds())),
        };
        self.status = match self.file_facts.answers.get(&place) {
            Some(FileAnswer::Facts(facts)) => Some(kind(facts).into()),
            Some(FileAnswer::NotRead) => {
                Some("Kyubi does not read the metadata of such files yet".into())
            }
            Some(FileAnswer::NotHere { .. }) => Some("The whole file is not here yet".into()),
            Some(FileAnswer::NotLooked) | None => None,
        };
    }

    /// `media::HideWarning`: hides the line under a message of the account's
    /// own until kyubi quits.
    pub(super) fn hide_file_warning(
        &mut self,
        action: &actions::HideWarning,
        cx: &mut Context<'_, Self>,
    ) {
        let place = match self.file_row(action.panel, action.row) {
            Ok((_, place, _)) => place,
            Err(why) => return self.say(why, cx),
        };
        let warned = self
            .file_facts
            .facts(place)
            .is_some_and(|facts| self.is_warned(place, facts));
        if !warned {
            return self.say("Refused: the message has no warning about its file", cx);
        }
        self.file_facts.hidden.insert(place);
        self.remeasure_file(place);
        self.say("Hidden until Kyubi quits", cx);
    }

    /// `media::TellSender`: opens the direct chat with the sender of a file
    /// and puts a draft there that names what the file gives away. Where
    /// there is no chat, it asks first, and starts one when it is done again.
    pub(super) fn tell_sender(
        &mut self,
        action: &actions::TellSender,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        const NOTHING: &str = "Refused: open the metadata of somebody else's file that holds any \
                               first";
        const STARTING: &str = "The direct chat is being opened already";
        if self.viewer_covers(cx) {
            return;
        }
        let asked = self
            .file_row(action.panel, action.row)
            .and_then(|(found, place, row)| {
                let facts = self
                    .file_facts
                    .facts(place)
                    .filter(|facts| self.may_tell_of(found.at.panel, row, facts))
                    .ok_or(NOTHING)?;
                let member = row.sender.ok_or(NOTHING)?;
                let kind = file_of(row).ok_or(NOTHING)?.kind;
                let draft = draft_words(kind, &facts.kinds(), row.time);
                Ok((found, member, draft))
            });
        let (found, member, draft) = match asked {
            Ok(asked) => asked,
            Err(why) => return self.say(why, cx),
        };
        let agreed = match self.file_facts.telling(found.at.panel, found.row) {
            Some(telling) if telling.waits => return self.say(STARTING, cx),
            Some(telling) => Some(telling.own),
            None => None,
        };
        let create = agreed.is_some();
        let Some(panel) = self.panel_numbered(found.at.panel) else {
            return;
        };
        let account = found.at.account;
        let (done, answer) = chat_reply();
        let command = match agreed {
            Some(own) => MembersCommand::StartChat { member, own, done },
            None => MembersCommand::OpenChat { member, done },
        };
        let sent = self
            .accounts
            .get(account)
            .filter(|model| !model.removed)
            .is_some_and(|m| m.handle.command(Command::Members(command)).is_ok());
        if !sent {
            self.end_telling();
            return self.say("Refused: the account is not connected", cx);
        }
        let at = self.panel_at(panel);
        self.end_telling();
        self.file_facts.telling = Some(Telling {
            at,
            row: found.row,
            account,
            waits: true,
            own: None,
        });
        self.remeasure_row(found);
        self.status = create.then(|| "Starting the direct chat".into());
        self.data_revision += 1;
        cx.notify();
        let focused = self.layout.focused_panel();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _closed = this.in_place(cx, |this, window, cx| {
                // An answer that comes late takes nobody away from what they
                // went on to.
                let here = this.shows(at)
                    && this.layout.focused_panel() == focused
                    && this
                        .file_facts
                        .telling(at.panel.raw(), found.row)
                        .is_some_and(|telling| telling.waits);
                if here {
                    this.end_telling();
                }
                match outcome {
                    Ok(Ok(room)) if here => {
                        this.draft_to_sender((account, room), &draft, window, cx);
                    }
                    Ok(Ok(_)) if create => {
                        this.status = Some("The direct chat was started".into());
                    }
                    Ok(Err(ChatError::NoChat(own))) if here && (!create || own.is_some()) => {
                        this.file_facts.telling = Some(Telling {
                            at,
                            row: found.row,
                            account,
                            waits: false,
                            own,
                        });
                        this.remeasure_message(found);
                        this.status = Some(
                            if own.is_some() {
                                "The sender may be another account of yours: read the question, \
                                 and do it again to start a chat"
                            } else {
                                "You have no direct chat with the sender. Do it again to start one"
                            }
                            .into(),
                        );
                    }
                    Ok(Err(ChatError::NoChat(_))) if create => {
                        this.status = Some("No direct chat was started".into());
                    }
                    Ok(Ok(_) | Err(ChatError::NoChat(_))) => {}
                    Ok(Err(e)) => this.status = Some(format!("Refused: {e}").into()),
                    Err(_gone) => {
                        this.status = Some("Refused: the account is not connected".into());
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Drops the question about a direct chat, or the wait for one.
    fn end_telling(&mut self) {
        let Some(telling) = self.file_facts.telling.take() else {
            return;
        };
        if self.shows(telling.at)
            && let Ok(found) = self.message_row(Some(telling.at.panel.raw()), Some(telling.row.0))
        {
            self.remeasure_row(found);
        }
    }

    /// Measures the row of `found` again, wherever it is now.
    fn remeasure_message(&self, found: PanelRow) {
        if let Ok(now) = self.message_row(Some(found.at.panel), Some(found.row.0)) {
            self.remeasure_row(now);
        }
    }

    /// Opens the direct chat `room` and puts `text` behind the draft there,
    /// where its composer can take it (ME-12).
    fn draft_to_sender(
        &mut self,
        (account, room): (usize, RoomKey),
        text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        const NOT_OPEN: &str = "The direct chat is not in the room list yet. Tell the sender once \
                                more when it is";
        self.status = None;
        self.show_room_later(account, room, window, cx);
        let panel = self.layout.focused_panel();
        if self.panel_kind(panel) != PanelKind::Timeline(account, room) {
            return self.say(NOT_OPEN, cx);
        }
        if self.refuse_read_only(panel, cx) {
            return;
        }
        self.reconcile_composers(window, cx);
        let Some(at) = self.message_panel(panel) else {
            return self.say(NOT_OPEN, cx);
        };
        let why = match self.place(Forwarded::Text, at) {
            Placed::Draft => return self.append_draft(at, text, window, cx),
            Placed::Editing => {
                "Refused: you are editing a message in that chat. Finish the edit, then tell the \
                 sender again"
            }
            Placed::Waits => {
                "Refused: a message in that chat is still being sent. Tell the sender again once \
                 it is"
            }
            Placed::Reviewing | Placed::Review | Placed::Nothing => {
                "Refused: that chat cannot take a draft now"
            }
        };
        self.say(why, cx);
    }

    /// Puts `text` behind the draft of the room of `at`.
    fn append_draft(
        &mut self,
        at: MessagePanel,
        text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(composer) = self.composers.get(&at.panel).cloned() else {
            return self.say("Refused: that chat has no message field", cx);
        };
        // A panel opened just now shows the room's draft first.
        self.mirror_drafts(window, cx);
        let before = self.draft_in(&composer, at.account, cx);
        let mut draft = DraftText::from(behind(&before.text, text).as_str());
        let kept = before.text.trim_end().len();
        let mentions = before.mentions.iter();
        let mentions = mentions.filter(|mention| mention.range.end <= kept);
        draft.mentions = mentions.cloned().collect();
        self.put_draft(&composer, at.account, &draft, window, cx);
        // A draft keeps the panel (D99).
        self.keep_used(at.panel, cx);
        self.focus_composer_of(at.panel, window, cx);
        self.say(
            "Not sent yet: read the draft, and send it if you want to",
            cx,
        );
    }

    /// How many of `account`'s own files were looked at since kyubi started
    /// and what they hold; `None` where none was. A message that is loaded
    /// and lost its file since, as a deleted one does, is not counted.
    pub(super) fn media_exposure(&self, account: usize) -> Option<MediaExposure> {
        let files: Vec<Vec<TraceKind>> = self
            .file_facts
            .seen
            .iter()
            .filter(|((of, file), seen)| *of == account && self.is_still_there(*of, *file, seen))
            .map(|(_, seen)| seen.kinds.clone())
            .collect();
        let counted = tally(&files);
        (counted.looked > 0).then_some(MediaExposure {
            looked: counted.looked,
            places: counted.places,
            others: counted.others,
        })
    }

    /// Forgets the files of `account` whose message in `room` was deleted,
    /// and says whether there was one.
    pub(super) fn forget_deleted_files(&mut self, account: usize, room: RoomKey) -> bool {
        let seen = self.file_facts.seen.iter();
        let gone: Vec<_> = seen
            .filter(|((of, file), seen)| {
                *of == account && seen.room == room && !self.is_still_there(*of, *file, seen)
            })
            .map(|(place, _)| *place)
            .collect();
        for place in &gone {
            self.file_facts.seen.remove(place);
        }
        !gone.is_empty()
    }

    /// Whether nothing says that the message of `seen` no longer has `file`.
    fn is_still_there(&self, account: usize, file: FileKey, seen: &Seen) -> bool {
        let Some(key) = seen.row else {
            return true;
        };
        self.accounts
            .get(account)
            .and_then(|m| m.timelines.get(&seen.room))
            .and_then(|rows| rows.iter().find(|row| row.key == key))
            .is_none_or(|row| file_of(row).is_some_and(|f| f.file == file))
    }

    /// The newest message of `account`'s own, or of any account's, whose
    /// file was found to give something away, or to say a place.
    fn newest_exposed(
        &self,
        account: Option<usize>,
        only_places: bool,
    ) -> Option<(usize, FileKey, &Seen)> {
        self.file_facts
            .seen
            .iter()
            .filter(|((of, file), seen)| {
                account.is_none_or(|account| account == *of)
                    && !seen.kinds.is_empty()
                    && (!only_places || seen.kinds.contains(&TraceKind::Place))
                    && self.is_still_there(*of, *file, seen)
            })
            .max_by_key(|((of, file), seen)| (seen.sent, *of, *file))
            .map(|((of, file), seen)| (*of, *file, seen))
    }

    /// Whether [`Self::show_exposed`] has a message to go to.
    pub(super) fn has_exposed(&self) -> bool {
        self.newest_exposed(None, false).is_some()
    }

    /// `media::ShowExposed`: goes to the newest message of the account's own
    /// whose file gives something away, and shows what.
    pub(super) fn show_exposed(
        &mut self,
        action: &actions::ShowExposed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match action.account {
            None => self.show_newest_exposed(None, false, window, cx),
            // There is no account 0, and none has the last index.
            Some(number) => {
                let account = number.checked_sub(1).unwrap_or(usize::MAX);
                self.show_newest_exposed(Some(account), false, window, cx);
            }
        }
    }

    /// [`Self::show_exposed`], of `account` or of any, and of those that say
    /// a place alone where `only_places`.
    pub(super) fn show_newest_exposed(
        &mut self,
        account: Option<usize>,
        only_places: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.viewer_covers(cx) {
            return;
        }
        let newest = self.newest_exposed(account, only_places);
        let newest = newest.map(|(account, file, seen)| (account, file, seen.room, seen.row));
        let Some((account, file, room, row)) = newest else {
            return self.say(
                "No file of yours that Kyubi has looked at since it started gives anything away",
                cx,
            );
        };
        self.status = None;
        let Some(row) = row else {
            return self.find_exposed((account, room, file), window, cx);
        };
        self.show_room(account, room, window, cx);
        let panel = self.layout.focused_panel();
        if self.panel_kind(panel) != PanelKind::Timeline(account, room)
            || !self.select_key(panel, row, AskedBy::Press, cx)
        {
            return self.say(
                "The message is further back than what is loaded of this room",
                cx,
            );
        }
        self.open_details_of(panel.raw(), row, cx);
    }

    /// Goes to the message of a file that no timeline has shown, as a check
    /// of older photos finds them: the account says where it is.
    fn find_exposed(&self, place: Place, window: &Window, cx: &mut Context<'_, Self>) {
        let (account, room, file) = place;
        let (done, answer) = locate_reply();
        if let Some(model) = self.accounts.get(account) {
            // A stopped account drops the sender, which says so below.
            let _stopped = model
                .handle
                .command(Command::LocateFile { file, room, done });
        }
        let from = self.layout.focused_panel();
        let at = self.panel_at(from);
        cx.spawn_in(window, async move |this, cx| {
            let found = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                // The user went elsewhere while the answer was under way.
                if !this.shows(at) || this.layout.focused_panel() != from {
                    return;
                }
                match found {
                    Ok(Some((room, event @ LinkedEvent::Row(row)))) => {
                        this.show_room_later(account, room, window, cx);
                        this.go_to_linked(account, room, Some(event), window, cx);
                        let panel = this.layout.focused_panel();
                        this.open_details_of(panel.raw(), row, cx);
                    }
                    Ok(Some((room, LinkedEvent::NotLoaded(key)))) => {
                        this.open_focused(from, account, room, FocusTarget::Link(key), window, cx);
                    }
                    Ok(None) => {
                        // Deleted, so it is no longer counted either.
                        this.file_facts.seen.remove(&(account, file));
                        this.privacy_changed(cx);
                        this.data_revision += 1;
                        this.say("That message is not here any more", cx);
                    }
                    Err(_gone) => this.say("Refused: the account has stopped", cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What a check of `account`'s older photos would do, or does; `None`
    /// until it was counted.
    pub(super) fn older_photos(&self, account: usize) -> Option<OlderPhotos> {
        self.file_facts.older.get(&account).copied()
    }

    /// The state of `account` is `state` now: one whose actor has ended, or
    /// ends, checks nothing any more.
    pub(super) fn photos_follow(
        &mut self,
        account: usize,
        state: AccountState,
        cx: &mut Context<'_, Self>,
    ) {
        use AccountState as S;
        match state {
            S::Starting | S::WaitingForTor | S::Syncing | S::Offline | S::Error => {}
            S::Locked
            | S::Paused
            | S::Unsupported
            | S::SoftLoggedOut
            | S::SignedOut
            | S::Stopped => {
                self.file_facts.photos_unknown(account);
                self.photos_gone(account, cx);
            }
        }
    }

    /// Has the photos counted that a check of `account`'s older ones would
    /// download, for [`Self::older_photos`]. Downloads nothing.
    pub(super) fn count_older_photos(&self, account: usize) {
        // Nothing is shown of an account that does not run.
        let _runs = self.ask_photos(account, OlderPhotosAsk::Count);
    }

    /// Whether the account runs, and was asked.
    pub(super) fn ask_photos(&self, account: usize, ask: OlderPhotosAsk) -> bool {
        let model = self.accounts.get(account).filter(|m| !m.removed);
        model.is_some_and(|m| m.handle.command(Command::OlderPhotos(ask)).is_ok())
    }

    /// The accounts of the window whose older photos are being checked.
    fn checking_photos(&self) -> Vec<usize> {
        let older = self.file_facts.older.iter();
        let running = older.filter(|(_, older)| older.running);
        running.map(|(account, _)| *account).collect()
    }

    /// Whether `media::StopCheckingPhotos` has a check to stop.
    pub(super) fn checks_photos(&self) -> bool {
        !self.checking_photos().is_empty()
    }

    /// The account whose photos are checked where none is named: that of the
    /// focused panel (in the account manager and on the privacy dashboard,
    /// the selected one), or else the only one there is.
    pub(super) fn photos_account(&self) -> Option<usize> {
        let from = self.layout.focused_panel();
        let account = self
            .panel_account(from)
            .or_else(|| self.manager_selection(from.raw()))
            .or_else(|| {
                let on_dashboard = self.panel_kind(from)
                    == PanelKind::View(crate::views::ViewKind::PrivacyDashboard);
                self.privacy_only_account().filter(|_| on_dashboard)
            });
        let account = account.or_else(|| match self.live_accounts().as_slice() {
            [only] => Some(*only),
            _ => None,
        });
        account.filter(|account| self.accounts.get(*account).is_some_and(|m| !m.removed))
    }

    /// `media::CheckOlderPhotos`: checks the photos of the account named, or
    /// else of [`Self::photos_account`].
    pub(super) fn check_older_photos(
        &mut self,
        action: &actions::CheckOlderPhotos,
        cx: &mut Context<'_, Self>,
    ) {
        let account = match action.account {
            Some(number) => number
                .checked_sub(1)
                .filter(|account| self.accounts.get(*account).is_some_and(|m| !m.removed)),
            None => self.photos_account(),
        };
        let Some(account) = account else {
            return self.say(
                "Refused: select an account first, or open a panel of one",
                cx,
            );
        };
        if self.checking_photos().contains(&account) {
            return self.say("The older photos are being checked already", cx);
        }
        // Each download would fail, and the photo not be tried again before
        // the next check.
        let state = self.accounts.get(account).map(|model| model.state);
        if state != Some(AccountState::Syncing) {
            return self.say("Refused: the account is not connected", cx);
        }
        if !self.ask_photos(account, OlderPhotosAsk::Check) {
            return self.say("Refused: the account is not running", cx);
        }
        // Said by the account only when it comes to the command, and a stop
        // must not wait for that. It answers unless it stops before
        // ([`FileFactsUi::photos_unknown`]).
        self.file_facts.asked_check.insert(account);
        self.file_facts.older.entry(account).or_default().running = true;
        self.photos_begin(account, cx);
        self.data_revision += 1;
        self.say(
            "Checking your older photos. Those that are not on this computer are downloaded, \
             which your homeserver sees",
            cx,
        );
    }

    /// `media::StopCheckingPhotos`: stops the check of the account named, or
    /// every one that runs.
    pub(super) fn stop_checking_photos(
        &mut self,
        action: &actions::StopCheckingPhotos,
        cx: &mut Context<'_, Self>,
    ) {
        let mut checking = self.checking_photos();
        if let Some(number) = action.account {
            checking.retain(|account| Some(*account) == number.checked_sub(1));
        }
        if checking.is_empty() {
            return self.say("No older photos are being checked", cx);
        }
        for account in checking {
            // Its task asks the account. One whose task is being cancelled
            // already was asked.
            self.photos_stop(account, cx);
        }
        self.say("Stopped: no further photo is downloaded to be checked", cx);
    }

    /// Takes what a check of `account`'s older photos would do, or does.
    pub(super) fn older_photos_counted(
        &mut self,
        account: usize,
        older: OlderPhotos,
        cx: &mut Context<'_, Self>,
    ) {
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            return;
        }
        if older.running {
            self.file_facts.asked_check.remove(&account);
        } else if self.file_facts.asked_check.contains(&account) {
            // A count that was under way at the press: the check comes yet.
            return;
        }
        let before = self.file_facts.older.insert(account, older);
        self.photos_moved(account, older, cx);
        self.data_revision += 1;
        if before.is_some_and(|before| before.running) && !older.running {
            let exposed = self
                .media_exposure(account)
                .map_or(0, |found| found.places + found.others);
            self.say(ended_words(exposed, older.missing), cx);
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL: [TraceKind; 10] = [
        TraceKind::Place,
        TraceKind::Time,
        TraceKind::Serial,
        TraceKind::Person,
        TraceKind::Software,
        TraceKind::Thumbnail,
        TraceKind::Other,
        TraceKind::Camera,
        TraceKind::Lens,
        TraceKind::Exposure,
    ];

    fn facts(own: bool, kinds: &[TraceKind], unread: bool) -> FileFacts {
        FileFacts {
            own,
            found: kinds
                .iter()
                .map(|kind| Found {
                    kind: *kind,
                    values: Vec::new(),
                    held: !value_shown(*kind, own),
                })
                .collect(),
            unread,
            check_own: None,
            mark: None,
            may_delete: false,
            sent: None,
        }
    }

    /// Two kinds that read alike could not be told apart.
    #[test]
    fn each_kind_has_words_and_a_name_of_its_own() {
        let words: HashSet<_> = ALL.into_iter().map(kind_words).collect();
        let names: HashSet<_> = ALL.into_iter().map(kind_name).collect();
        assert_eq!((words.len(), names.len()), (ALL.len(), ALL.len()));
    }

    #[test]
    fn the_draft_says_which_file_and_what_it_holds() {
        assert_eq!(
            draft_words(
                FileKind::Image,
                &[TraceKind::Place, TraceKind::Camera],
                Some(1_000_000_000_000)
            ),
            "The picture you posted on 2001-09-09 01:46 UTC still holds metadata that others can \
             read: location, camera or phone. You may want to delete it and post it again without."
        );
        assert!(
            draft_words(FileKind::Video, &[TraceKind::Place], None)
                .starts_with("The video you posted still holds")
        );
    }

    /// The risk of camera data is named wherever such data is shown, and
    /// what is held back is said to be.
    #[test]
    fn the_notes_fit_what_was_found() {
        let text = |facts: &FileFacts| notes(facts, FileKind::Image).join(" ");
        let camera = text(&facts(false, &[TraceKind::Camera], false));
        assert!(camera.contains("which phone or camera"));
        assert!(!camera.contains("does not show"));
        let place = text(&facts(false, &[TraceKind::Place], false));
        assert!(place.contains("does not show"));
        assert!(!place.contains("which phone or camera"));
        let own = text(&facts(true, &[TraceKind::Place], false));
        assert!(own.contains("saved the file already") && !own.contains("does not show"));
        let nothing = text(&facts(true, &[], true));
        assert!(nothing.contains("found nothing") && nothing.contains("may hold more"));
    }
}
