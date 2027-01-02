// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The first lines of a text file on its card (D570;
//! [ui-and-keyboard.md, Files in messages](../../../../docs/ui-and-keyboard.md#files-in-messages)).
//!
//! Drawing a row whose file claims to be text asks for them, as an image's
//! preview is asked for (`previews.rs`): the panel's own account decides
//! through the core whether the file may be fetched, and answers with the
//! lines or with why there are none, where the card stays as it is for any
//! file. The lines are highlighted off the main thread by the file's name.
//!
//! A card of such a file opens it in the media viewer (`text_page.rs`).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;

use gpui::{
    AnyElement, AppContext as _, Context, IntoElement as _, ParentElement as _, Styled as _, div,
};
use kyubi_core::text_file::TextClaim;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::downloads::FileKey;
use kyubi_matrix::account::rows::{RoomKey, RowFile, TimelineRow};
use kyubi_matrix::account::texts::{NoText, TextHead, TextWant};
use tokio::sync::mpsc;

use super::Workspace;
use super::media::file_of;
use super::text_line::line;
use crate::syntax::{self, FILE_TIME, Syntax};
use crate::theme::{OUTLINE, Tokens, fonts, scaled, spaced};

/// How many cards' lines a window keeps. Beyond it the ones drawn longest ago
/// go, and are asked for again when they are drawn again, which the account's
/// media store answers.
const KEPT: usize = 500;

/// A file as one room of one account shows it: whether it loads depends on
/// the room.
type Place = (usize, RoomKey, FileKey);

/// The first lines of a file, highlighted.
struct Head {
    lines: Arc<str>,
    classes: Vec<(Range<usize>, Syntax)>,
    left: usize,
}

/// What a card shows of its text.
#[derive(Clone)]
enum Shown {
    /// Asked for, and not answered yet.
    Loading,
    /// Its first lines.
    Lines(Rc<Head>),
    /// Nothing, and why.
    Nothing(NoText),
}

impl Shown {
    /// The state's name in a snapshot.
    const fn name(&self) -> &'static str {
        match self {
            Self::Loading => "loading",
            Self::Lines(_) => "shown",
            Self::Nothing(why) => why_name(*why),
        }
    }
}

/// The name of `why` in a snapshot.
pub(super) const fn why_name(why: NoText) -> &'static str {
    match why {
        NoText::NotLoaded => "not_loaded",
        NoText::Held => "held",
        NoText::TooLarge => "too_large",
        NoText::NotText => "not_text",
        NoText::Failed => "failed",
    }
}

/// The window's cards of text files.
pub(super) struct TextsUi {
    /// Each answer, with the frame that last drew it.
    answers: HashMap<Place, (Shown, Cell<u64>)>,
    /// What was asked for and is not asked for again, and the file's name.
    /// Drawing only reads the workspace, so it is behind a cell.
    asked: RefCell<HashMap<Place, Arc<str>>>,
    wants: mpsc::UnboundedSender<(usize, TextWant)>,
}

impl TextsUi {
    /// Nothing yet, with the task that carries the asks to the actors.
    pub(super) fn new(cx: &mut Context<'_, Workspace>) -> Self {
        let (wants, mut asked) = mpsc::unbounded_channel::<(usize, TextWant)>();
        cx.spawn(async move |this, cx| {
            while let Some(first) = asked.recv().await {
                let mut by_account: HashMap<usize, Vec<TextWant>> = HashMap::new();
                let mut next = Some(first);
                while let Some((account, want)) = next {
                    by_account.entry(account).or_default().push(want);
                    next = asked.try_recv().ok();
                }
                let told = this.update(cx, |this, _| {
                    for (account, wants) in by_account {
                        if let Some(model) = this.accounts.get(account).filter(|m| !m.removed) {
                            // A stopped account's files are asked for again
                            // once it syncs.
                            let _stopped = model.handle.command(Command::PreviewTexts { wants });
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
            wants,
        }
    }

    /// What a card shows for the file `name` at `place`, having asked for it
    /// if nothing did yet. `frame` counts the window's frames.
    fn draw(&self, place: Place, name: &Arc<str>, frame: u64) -> Shown {
        if let Some((shown, drawn)) = self.answers.get(&place) {
            drawn.set(frame);
            return shown.clone();
        }
        let known = self.asked.borrow_mut().insert(place, Arc::clone(name));
        if known.is_none() {
            let (account, room, file) = place;
            // The task ends only with the workspace.
            let _closed = self.wants.send((account, TextWant { file, room }));
        }
        Shown::Loading
    }

    /// Takes the answer for `place`, and drops those drawn longest ago while
    /// there are too many: never one the last frame drew.
    fn answered(&mut self, place: Place, shown: Shown, frame: u64) {
        self.answers.insert(place, (shown, Cell::new(frame)));
        while self.answers.len() > KEPT {
            let oldest = self
                .answers
                .iter()
                .filter(|(_, (_, drawn))| drawn.get().wrapping_add(1) < frame)
                .min_by_key(|(_, (_, drawn))| drawn.get())
                .map(|(place, _)| *place);
            let Some(oldest) = oldest else {
                break;
            };
            self.answers.remove(&oldest);
            self.asked.borrow_mut().remove(&oldest);
        }
    }

    /// Lets what did not load for account `of`, or for any where `of` is
    /// `None`, be asked for again: its state or a setting changed, and either
    /// may be why it did not. One account's state never makes another ask
    /// (D11).
    pub(super) fn ask_again(&mut self, of: Option<usize>) {
        let stays = |(account, ..): &Place, shown: Option<&Shown>| {
            of.is_some_and(|of| of != *account)
                || match shown {
                    Some(Shown::Lines(_) | Shown::Nothing(NoText::NotText)) => true,
                    // It may not be by another setting (D1202).
                    Some(Shown::Nothing(NoText::TooLarge)) => of.is_some(),
                    _ => false,
                }
        };
        self.asked
            .borrow_mut()
            .retain(|place, _| stays(place, self.answers.get(place).map(|(shown, _)| shown)));
        self.answers
            .retain(|place, (shown, _)| stays(place, Some(shown)));
    }

    /// Lets the card at `place` ask again where nothing was loaded for it: the
    /// file was opened since, so its size is known, whatever its event says.
    pub(super) fn opened(&mut self, place: Place) {
        let waits =
            |(shown, _): &(Shown, Cell<u64>)| matches!(shown, Shown::Nothing(NoText::NotLoaded));
        if self.answers.get(&place).is_some_and(waits) {
            self.answers.remove(&place);
            self.asked.borrow_mut().remove(&place);
        }
    }

    /// Drops a removed account's texts and what was asked for it.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.answers.retain(|(of, ..), _| *of != account);
        self.asked.borrow_mut().retain(|(of, ..), _| *of != account);
    }
}

impl Workspace {
    /// Takes the beginning of a text file `account`'s actor was asked for, or
    /// why there is none, and measures the rows that show it again once it
    /// is highlighted.
    pub(super) fn text_answered(
        &mut self,
        place: Place,
        answer: Result<TextHead, NoText>,
        cx: &mut Context<'_, Self>,
    ) {
        let head = match answer {
            Ok(head) => head,
            Err(why) => {
                self.show_text(place, Shown::Nothing(why), cx);
                return;
            }
        };
        // Nobody asks for it any more.
        let Some(name) = self.texts.asked.borrow().get(&place).cloned() else {
            return;
        };
        let read = cx.background_spawn(async move {
            let until = Instant::now() + FILE_TIME;
            let classes = syntax::highlight_file(&name, &head.lines, until);
            (head, classes)
        });
        cx.spawn(async move |this, cx| {
            let (head, classes) = read.await;
            let _closed = this.update(cx, |this, cx| {
                let head = Head {
                    lines: head.lines,
                    classes,
                    left: head.left,
                };
                this.show_text(place, Shown::Lines(Rc::new(head)), cx);
            });
        })
        .detach();
    }

    fn show_text(&mut self, place: Place, shown: Shown, cx: &mut Context<'_, Self>) {
        let (account, room, file) = place;
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            return;
        }
        self.texts.answered(place, shown, self.frames);
        self.remeasure_rows(account, room, &|row| {
            file_of(row).is_some_and(|of| of.file == file)
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// What `row`'s card shows of its text in panel `p`, for the snapshot;
    /// `None` for a row whose file does not claim to be text, and for one whose
    /// drawing stands in its place (D1376).
    pub(super) fn text_state(
        &self,
        p: u64,
        (account, room): (usize, RoomKey),
        row: &TimelineRow,
    ) -> Option<&'static str> {
        let file = file_of(row)
            .filter(|file| claims_text(file))
            .filter(|file| self.file_text_stands(p, (account, room), row.key, file))?
            .file;
        let answer = self.texts.answers.get(&(account, room, file));
        Some(answer.map_or(Shown::Loading.name(), |(shown, _)| shown.name()))
    }

    /// The first lines of `file`, for its card in a row of (`account`,
    /// `room`), or nothing where there are none to show.
    pub(super) fn card_text(
        &self,
        (account, room): (usize, RoomKey),
        file: &RowFile,
    ) -> Option<AnyElement> {
        let place = (account, room, file.file);
        match self.texts.draw(place, &file.name, self.frames) {
            Shown::Lines(head) if !head.lines.is_empty() => Some(draw_head(&head, &self.tokens)),
            _ => None,
        }
    }
}

/// Whether `file` claims to be text, by its name and its declared type: a
/// file that does opens in the viewer, which says so where it is none.
pub(super) fn claims_text(file: &RowFile) -> bool {
    file.text != TextClaim::Nothing
}

/// The lines of `head`, each cut at the card's edge, and how many follow.
fn draw_head(head: &Head, t: &Tokens) -> AnyElement {
    let mut at = 0;
    let rows = head.lines.split('\n').map(|own| {
        let row = line(own, at, None, &head.classes, t);
        at += own.len() + 1;
        div()
            .w_full()
            // An empty line is as high as any other.
            .h(scaled(16.))
            .truncate()
            .child(row.styled())
    });
    let rows: Vec<_> = rows.collect();
    let left = match head.left {
        0 => None,
        1 => Some("1 more line".to_owned()),
        left => Some(format!("{left} more lines")),
    };
    div()
        .w_full()
        .px(scaled(10.))
        .py(spaced(7.))
        .border_t(OUTLINE)
        .border_color(t.divider)
        .bg(t.code_background)
        .flex()
        .flex_col()
        .font_family(fonts::code())
        .text_size(scaled(11.5))
        .line_height(scaled(16.))
        .children(rows)
        .children(left.map(|left| {
            div()
                .pt(spaced(3.))
                .text_color(t.text_muted)
                .text_size(scaled(11.))
                .child(left)
        }))
        .into_any_element()
}
