// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The fonts that a theme brings (D1006): reading the files of one, having
//! the locked-down process clean them (D1005), and handing what comes back
//! to the system. What is done next is the core's to say
//! (`kyubi_core::theme_fonts`), from what the user answered for exactly
//! these files.
//!
//! GPUI adds a font for the whole process and never takes one out. So what
//! is known of them is one for the process too, on the main thread, and
//! files that were cleaned once are not cleaned again.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, AsyncApp, Global, SharedString};
use kyubi_core::theme_fonts::{Answer, Cleaning, FontStep, font_step};
use kyubi_decoder::NotDecoded;
use kyubi_settings::theme::{FontFiles, ThemeFont, read_font};

use super::behind::UNTIL_AGAIN;
use super::live::config_dir;

thread_local! {
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// What is known of the fonts that themes bring.
#[derive(Default)]
struct Known {
    folders: BTreeMap<PathBuf, Folder>,
    /// Each by its place, which is its number for the cleaner.
    fonts: Vec<Font>,
    /// How often the themes were read. What was read of a folder before the
    /// last time counts no more.
    readings: u64,
}

enum Folder {
    Reading,
    /// It is the font whose files have this digest.
    Read(String),
    NoFont(&'static str),
}

struct Font {
    digest: String,
    /// The files as they were read, until they are cleaned.
    files: Option<Arc<[Vec<u8>]>>,
    cleaning: Cleaning,
    /// What the cleaner made of them, until the system has it.
    cleaned: Vec<Vec<u8>>,
    /// Why it can't be used, where it was refused.
    why: &'static str,
}

/// A font changed how far it is, or the pictures are to be read again, so
/// every window looks at its own again.
#[derive(Default)]
pub(crate) struct AssetsLooked;

impl Global for AssetsLooked {}

/// How far a font of a theme is.
pub(super) enum Found {
    /// It is drawn in this family.
    Drawn(SharedString),
    /// Kyubi's own is, and nothing is to be said or done.
    Own,
    /// Kyubi's own is, until this is done.
    Work(Work),
    /// The font can't be used.
    Fault(&'static str),
}

/// What is done off the main thread for a font.
pub(crate) enum Work {
    /// Reads the folder.
    Read(PathBuf, u64),
    /// Has the font of this number cleaned.
    Clean(u32, Arc<[Vec<u8>]>),
}

/// How far `font` is, with the user's `answers` by the digests of the files.
/// Also gives what the answer for this one is kept under, and the answer,
/// once its files were read.
pub(super) fn find(
    font: &ThemeFont,
    answers: &BTreeMap<String, bool>,
    cx: &App,
) -> (Option<(String, Option<bool>)>, Found) {
    KNOWN.with_borrow_mut(|known| {
        let digest = match known.folders.get(&font.folder) {
            None => return (None, known.read(&font.folder)),
            Some(Folder::Reading) => return (None, Found::Own),
            Some(Folder::NoFont(why)) => return (None, Found::Fault(why)),
            Some(Folder::Read(digest)) => digest.clone(),
        };
        let answer = answers.get(&digest).copied();
        let found = known.step(&font.folder, &digest, answer, cx);
        (Some((digest, answer)), found)
    })
}

/// Reads every folder again, and tries again the fonts that can't be used.
/// What is drawn stays until a folder is read and holds other files.
pub(crate) fn read_again(cx: &App) {
    let work = KNOWN.with_borrow_mut(|known| {
        known.readings += 1;
        for font in &mut known.fonts {
            if font.cleaning == Cleaning::Refused {
                font.cleaning = Cleaning::NotYet;
            }
        }
        let folders = known.folders.keys();
        folders
            .map(|folder| Work::Read(folder.clone(), known.readings))
            .collect()
    });
    start(work, cx);
}

impl Known {
    /// Does the next thing for the font in `folder` whose files have
    /// `digest`, as far as it is done here.
    fn step(&mut self, folder: &Path, digest: &str, answer: Option<bool>, cx: &App) -> Found {
        let Some((number, one)) = self.font(digest) else {
            return self.read(folder);
        };
        let answer = answer.map(|yes| if yes { Answer::Yes } else { Answer::No });
        match font_step(answer, one.cleaning) {
            FontStep::Ask | FontStep::KeepOwn => {
                // A yes has them read again, so nothing is kept for it.
                one.files = None;
                Found::Own
            }
            FontStep::Wait => Found::Own,
            FontStep::Unusable => Found::Fault(one.why),
            FontStep::Clean => match one.files.take() {
                None => self.read(folder),
                Some(files) => {
                    one.cleaning = Cleaning::Underway;
                    Found::Work(Work::Clean(number, files))
                }
            },
            FontStep::Draw => {
                let cleaned = std::mem::take(&mut one.cleaned);
                if !cleaned.is_empty() {
                    let cleaned = cleaned.into_iter().map(Into::into).collect();
                    if cx.text_system().add_fonts(cleaned).is_err() {
                        one.cleaning = Cleaning::Refused;
                        one.why = "your system can't read it";
                        return Found::Fault(one.why);
                    }
                }
                Found::Drawn(kyubi_fonts::family(number).into())
            }
        }
    }

    fn read(&mut self, folder: &Path) -> Found {
        self.folders.insert(folder.to_path_buf(), Folder::Reading);
        Found::Work(Work::Read(folder.to_path_buf(), self.readings))
    }

    fn font(&mut self, digest: &str) -> Option<(u32, &mut Font)> {
        let at = self.fonts.iter().position(|font| font.digest == digest)?;
        Some((u32::try_from(at).ok()?, self.fonts.get_mut(at)?))
    }

    /// Takes in what reading `folder` gave.
    fn was_read(&mut self, folder: PathBuf, read: Result<FontFiles, &'static str>) {
        let found = match read {
            Err(why) => Folder::NoFont(why),
            Ok(FontFiles { digest, files }) => {
                let files = Some(files.into());
                match self.font(&digest) {
                    // One that is cleaned, or was, needs them no more.
                    Some((_, font)) if font.cleaning == Cleaning::NotYet => font.files = files,
                    Some(_) => {}
                    None => self.fonts.push(Font {
                        digest: digest.clone(),
                        files,
                        cleaning: Cleaning::NotYet,
                        cleaned: Vec::new(),
                        why: "",
                    }),
                }
                Folder::Read(digest)
            }
        };
        self.folders.insert(folder, found);
    }

    /// Takes in what the cleaner made of the font `number`.
    fn was_cleaned(&mut self, number: u32, made: Result<Vec<Vec<u8>>, &'static str>) {
        let Some(font) = self.fonts.get_mut(number as usize) else {
            return;
        };
        match made {
            Ok(cleaned) => {
                font.cleaned = cleaned;
                font.cleaning = Cleaning::Ready;
            }
            Err(why) => {
                font.why = why;
                font.cleaning = Cleaning::Refused;
            }
        }
    }
}

/// Does each of `work`, then has the windows look again.
pub(crate) fn start(work: Vec<Work>, cx: &App) {
    for one in work {
        // Of the process, not of a window, which may close before it is done.
        cx.spawn(async move |cx| {
            run(one, cx).await;
            cx.update(|cx| cx.set_global(AssetsLooked));
        })
        .detach();
    }
}

async fn run(work: Work, cx: &mut AsyncApp) {
    match work {
        Work::Read(folder, reading) => {
            let from = folder.clone();
            let config = cx.update(|cx| config_dir(cx)).unwrap_or_default();
            let read = cx
                .background_executor()
                .spawn(async move { read_font(&from, &config) });
            let read = read.await;
            KNOWN.with_borrow_mut(|known| {
                if known.readings == reading {
                    known.was_read(folder, read);
                }
            });
        }
        Work::Clean(number, files) => {
            let made = clean(number, &files, cx).await;
            KNOWN.with_borrow_mut(|known| known.was_cleaned(number, made));
        }
    }
}

/// Has each of `files` cleaned, one after the other, so that a theme never
/// holds up all the processes that decode pictures.
async fn clean(
    number: u32,
    files: &Arc<[Vec<u8>]>,
    cx: &mut AsyncApp,
) -> Result<Vec<Vec<u8>>, &'static str> {
    let mut cleaned = Vec::with_capacity(files.len());
    let mut waits = UNTIL_AGAIN.into_iter();
    while cleaned.len() < files.len() {
        let decoder = cx.update(|cx| crate::picture::decoder(cx));
        let (files, at) = (Arc::clone(files), cleaned.len());
        let cleaning = cx.background_executor().spawn(async move {
            let file = files.get(at).map_or(&[][..], Vec::as_slice);
            decoder.font(file, number)
        });
        match cleaning.await {
            Ok(font) => cleaned.push(font),
            Err(NotDecoded::Refused) => return Err("one of its files is no font Kyubi can clean"),
            Err(NotDecoded::Unavailable) => match waits.next() {
                Some(wait) => cx.background_executor().timer(wait).await,
                None => return Err("the process that cleans fonts doesn't start"),
            },
        }
    }
    Ok(cleaned)
}
