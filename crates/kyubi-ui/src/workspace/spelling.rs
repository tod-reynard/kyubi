// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Spell checking in the composers
//! ([D1382 to D1386](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Spelling](../../../../docs/ui-and-keyboard.md#spelling)).
//!
//! Which stretches of a draft are words, which of them are marked and which
//! one a key or a click means is the core's (`kyubi_core::spelling`,
//! component 233); what a dictionary says of a word is `kyubi-spelling`'s.
//! This file reads the settings, asks the dictionaries away from the
//! window's thread, and keeps their answers for as long as a composer holds
//! the word. `composer_marks.rs` draws the marks with a draft's other ones.
//!
//! What somebody writes never leaves the computer for this, and no word is
//! in a log, a snapshot or an action.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::ops::Range;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{App, AppContext as _, Context, FocusHandle, Window};
use gpui_base::input::TextareaState;
use kyubi_core::layout::PanelId;
use kyubi_core::spelling::{Heard, Span, chosen, dictionary, marked, meant, next, offered, words};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::log_events;
use kyubi_settings::groups::Spellcheck;
use kyubi_settings::store::{Context as SettingsContext, Place};
use kyubi_spelling::{Dictionary, NotLoaded, Shelf, kinds, system_language};

use super::Workspace;
use super::composer_marks::{Composer, closed_to_words};
use super::context_menu::actions::{At, Open, Subject};
use super::session_file::OwnWords;
use super::session_plan::Saving;
use crate::features::{SPELLCHECK, SPELLING_LANGUAGES};
use crate::settings::SettingsGlobal;

/// The most suggestions that the menu offers.
const MOST_OFFERED: usize = 5;

/// How often what waits for the dictionaries is tried again before it is
/// forgotten.
const MOST_TRIES: u8 = 8;

/// The user's own dictionaries stand in this folder beside the settings.
const OWN_FOLDER: &str = "dictionaries";

/// A dictionary that a composer uses.
enum Held {
    Ready(Arc<Dictionary>),
    /// It could not be read, and is not tried again until the settings
    /// change.
    Failed,
}

/// What checks the spelling of one composer's draft.
#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Checks {
    /// The dictionaries, by their places on the shelf.
    dictionaries: Vec<usize>,
    /// Whether the shelf has to be looked at before they are known.
    unknown: bool,
}

/// A word that was asked about: the word, and the dictionaries.
type Question = (String, Vec<usize>);

/// The marked word that the open menu is of.
struct MenuWord {
    panel: PanelId,
    /// Where it stands in the draft.
    range: Range<usize>,
    word: String,
    suggestions: Vec<String>,
}

/// What a key or a click asked for.
#[derive(Clone)]
enum Want {
    /// The composer's menu, with the word under the pointer or the caret.
    Menu(Open),
    /// The menu of the word that a key means.
    Suggest,
    /// The next marked word, or the previous one.
    Step { ahead: bool },
    /// The word that a key means in the user's dictionary.
    Add,
}

/// A [`Want`] that waits for the dictionaries.
struct Wish {
    want: Want,
    panel: PanelId,
    /// The draft it is about. Once that has changed it is forgotten.
    text: String,
    /// Where the keys and the caret were. Somebody who has gone on since
    /// gets no menu that takes the keys from them.
    at: Attention,
    tries: u8,
}

/// Where the keys go in a window, and where the caret stands in a composer.
#[derive(Clone, PartialEq)]
struct Attention {
    panel: PanelId,
    focus: Option<FocusHandle>,
    selected: Range<usize>,
}

/// The state of spell checking in a workspace.
pub(super) struct Spelling {
    /// The system's language, where no setting names one.
    pub(super) system: Vec<u8>,
    /// The dictionaries there are; none before they were looked for.
    shelf: Option<Arc<Shelf>>,
    /// Whether to look for them again, since the settings changed.
    look_again: bool,
    held: HashMap<usize, Held>,
    /// What each dictionary says of the words of the open drafts.
    heard: HashMap<usize, HashMap<String, Heard>>,
    /// Counts what changes the marks of an unchanged draft.
    revision: u64,
    /// Whether a look at the dictionaries is under way.
    busy: bool,
    /// The user's own words (D1385).
    pub(super) own: OwnWords,
    /// The last answer to what a word may have been meant to be.
    suggested: Option<(Question, Vec<String>)>,
    /// A word whose suggestions are wanted.
    unsuggested: Option<Question>,
    wish: Option<Wish>,
    menu: Option<MenuWord>,
}

impl Default for Spelling {
    fn default() -> Self {
        Self {
            // A test says itself which language it writes in.
            system: if cfg!(test) {
                Vec::new()
            } else {
                system_language()
            },
            shelf: None,
            look_again: false,
            held: HashMap::new(),
            heard: HashMap::new(),
            revision: 0,
            busy: false,
            own: OwnWords::default(),
            suggested: None,
            unsuggested: None,
            wish: None,
            menu: None,
        }
    }
}

/// What the dictionaries are asked, away from the window's thread.
#[derive(Default)]
struct Asked {
    /// Whether to look which dictionaries there are, before anything else.
    look: bool,
    /// Where the user's own are looked for.
    own: Option<PathBuf>,
    shelf: Option<Arc<Shelf>>,
    /// The dictionaries, each with the words to look up in it; one that is
    /// not read yet is read first.
    each: Vec<(usize, Option<Arc<Dictionary>>, Vec<String>)>,
    /// The word to find suggestions for.
    suggest: Option<Question>,
}

/// What one dictionary, by its place on the shelf, says of words, or why it
/// can't be used.
type Said = (
    usize,
    Result<Arc<Dictionary>, NotLoaded>,
    Vec<(String, Heard)>,
);

/// What came of [`Asked`].
#[derive(Default)]
struct Answered {
    shelf: Option<Shelf>,
    each: Vec<Said>,
    suggested: Option<(Question, Vec<String>)>,
}

impl Asked {
    fn is_empty(&self) -> bool {
        !self.look && self.each.is_empty() && self.suggest.is_none()
    }

    /// Reads dictionaries and looks the words up. It may take a tenth of a
    /// second and more.
    fn answer(self) -> Answered {
        if self.look {
            return Answered {
                shelf: Some(Shelf::new(self.own.as_deref())),
                ..Answered::default()
            };
        }
        let Some(shelf) = self.shelf else {
            return Answered::default();
        };
        let mut each = Vec::new();
        let mut suggestions = Vec::new();
        for (at, held, words) in self.each {
            let suggest = self.suggest.as_ref();
            let suggest = suggest.filter(|(_, places)| places.contains(&at));
            let ask = || {
                let ready = held.map_or_else(|| shelf.load(at).map(Arc::new), Ok)?;
                let heard = words.into_iter().map(|word| {
                    let heard = ready.hear(&word)?;
                    Ok((word, heard))
                });
                let heard = heard.collect::<Result<Vec<_>, _>>()?;
                let list = suggest.map(|(word, _)| ready.suggest(word)).transpose()?;
                Ok((ready, heard, list))
            };
            each.push(match ask() {
                Ok((ready, heard, list)) => {
                    suggestions.extend(list.map(|list| (at, list)));
                    (at, Ok(ready), heard)
                }
                Err(why) => (at, Err(why), Vec::new()),
            });
        }
        let suggested = self.suggest.map(|(word, places)| {
            // In the order of the dictionaries set.
            let all = places.iter().filter_map(|place| {
                let (_, list) = suggestions.iter().find(|(at, _)| at == place)?;
                Some(list.clone())
            });
            let suggestions = in_turn(all.collect());
            ((word, places), suggestions)
        });
        Answered {
            shelf: None,
            each,
            suggested,
        }
    }
}

/// The suggestions of several dictionaries, in the core's order (SP-9).
fn in_turn(lists: Vec<Vec<String>>) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    let mut numbers: HashMap<String, u64> = HashMap::new();
    let lists: Vec<Vec<u64>> = lists
        .into_iter()
        .map(|list| {
            list.into_iter()
                .map(|word| {
                    *numbers.entry(word).or_insert_with_key(|word| {
                        all.push(word.clone());
                        all.len() as u64 - 1
                    })
                })
                .collect()
        })
        .collect();
    offered(&lists, MOST_OFFERED)
        .into_iter()
        .filter_map(|number| all.get(usize::try_from(number).ok()?).cloned())
        .collect()
}

/// The stretches of `text`, in bytes, that the core takes for words, with
/// nothing in `closed` and, with a `caret`, without the word being typed.
fn words_in(text: &str, closed: &[Range<usize>], caret: Option<usize>) -> Vec<Range<usize>> {
    let mut places: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    places.push(text.len());
    let place = |byte: usize| places.partition_point(|start| *start < byte);
    let closed: Vec<Span> = closed
        .iter()
        .map(|range| Span {
            from: place(range.start),
            to: place(range.end),
        })
        .collect();
    words(&kinds(text), &closed, caret.map(place))
        .into_iter()
        .filter_map(|span| Some(*places.get(span.from)?..*places.get(span.to)?))
        .collect()
}

/// `word` with a small first letter, if it has a capital there.
fn with_small_start(word: &str) -> Option<String> {
    let mut rest = word.chars();
    let first = rest.next().filter(|c| c.is_uppercase())?;
    Some(first.to_lowercase().chain(rest).collect())
}

/// The stretches of a draft that are words, and those of them that are
/// marked as misspelled.
pub(super) struct Read {
    pub(super) marked: Vec<Range<usize>>,
    /// Whether the dictionaries have not said yet what they say of each.
    pending: bool,
}

impl Spelling {
    /// Takes the words that the profile's file has.
    pub(super) fn own_words_read(&mut self, own: OwnWords) {
        self.own = own;
        self.revision += 1;
    }

    /// Counts the changes of what is known of the words.
    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    /// Whether an answer of the dictionaries is waited for.
    pub(super) fn busy(&self) -> usize {
        usize::from(self.busy)
    }

    /// The place of the word that the open menu is of in the composer of
    /// `panel`.
    pub(super) fn menu_range(&self, panel: PanelId) -> Option<Range<usize>> {
        let menu = self.menu.as_ref().filter(|menu| menu.panel == panel)?;
        Some(menu.range.clone())
    }

    /// The words of `text` that are marked. With a `caret`, the one that is
    /// being typed there is not.
    pub(super) fn read(
        &self,
        text: &str,
        closed: &[Range<usize>],
        caret: Option<usize>,
        checks: &Checks,
    ) -> Read {
        let mut read = Read {
            marked: Vec::new(),
            pending: checks.unknown,
        };
        if checks.dictionaries.is_empty() {
            return read;
        }
        for range in words_in(text, closed, caret) {
            let Some(word) = text.get(range.clone()) else {
                continue;
            };
            let heard: Option<Vec<Heard>> = self
                .usable(&checks.dictionaries)
                .map(|at| self.heard.get(&at)?.get(word).copied())
                .collect();
            let Some(heard) = heard else {
                read.pending = true;
                continue;
            };
            let own_small = with_small_start(word).is_some_and(|small| self.own.has(&small));
            if marked(&heard, self.own.has(word), own_small) {
                read.marked.push(range);
            }
        }
        read
    }

    /// Those of `dictionaries` that can be read, as far as is known.
    fn usable<'a>(&'a self, dictionaries: &'a [usize]) -> impl Iterator<Item = usize> + 'a {
        let all = dictionaries.iter().copied();
        all.filter(|at| !matches!(self.held.get(at), Some(Held::Failed)))
    }

    /// What is still to be found out for drafts with these words, each with
    /// what checks it. Forgets what no draft needs any more.
    fn next_question(
        &mut self,
        drafts: &[(Checks, BTreeSet<String>)],
        own: Option<PathBuf>,
    ) -> Asked {
        let wanted = drafts
            .iter()
            .any(|(checks, words)| checks.unknown && (!words.is_empty() || self.wish.is_some()));
        if (self.shelf.is_none() && wanted) || (self.shelf.is_some() && self.look_again) {
            return Asked {
                look: true,
                own,
                ..Asked::default()
            };
        }
        let mut of: BTreeMap<usize, BTreeSet<&str>> = BTreeMap::new();
        for (checks, words) in drafts {
            for at in &checks.dictionaries {
                let all = of.entry(*at).or_default();
                all.extend(words.iter().map(String::as_str));
            }
        }
        self.held.retain(|at, _| of.contains_key(at));
        self.heard.retain(|at, heard| {
            let Some(words) = of.get(at) else {
                return false;
            };
            heard.retain(|word, _| words.contains(word.as_str()));
            true
        });
        let suggest = self.unsuggested.take();
        let needed = suggest.as_ref().map_or(&[][..], |(_, places)| places);
        let mut each = Vec::new();
        for (at, words) in of {
            let held = match self.held.get(&at) {
                Some(Held::Failed) => continue,
                Some(Held::Ready(ready)) => Some(Arc::clone(ready)),
                None => None,
            };
            let heard = self.heard.get(&at);
            let missing: Vec<String> = words
                .into_iter()
                .filter(|word| heard.is_none_or(|heard| !heard.contains_key(*word)))
                .map(str::to_owned)
                .collect();
            if !missing.is_empty() || needed.contains(&at) {
                each.push((at, held, missing));
            }
        }
        Asked {
            look: false,
            own: None,
            shelf: self.shelf.clone(),
            each,
            suggest,
        }
    }

    /// Takes an answer of the dictionaries.
    fn take(&mut self, answered: Answered) {
        self.busy = false;
        self.revision += 1;
        if let Some(shelf) = answered.shelf {
            self.look_again = false;
            if self.shelf.as_deref() != Some(&shelf) {
                self.shelf = Some(Arc::new(shelf));
                self.held.clear();
                self.heard.clear();
                self.suggested = None;
            }
            // One that could not be read may have been put right.
            self.held.retain(|_, held| matches!(held, Held::Ready(_)));
        }
        for (at, ready, heard) in answered.each {
            match ready {
                Ok(ready) => {
                    self.held.insert(at, Held::Ready(ready));
                    self.heard.entry(at).or_default().extend(heard);
                }
                Err(why) => {
                    tracing::warn!(
                        name: log_events::DICTIONARY_NOT_READ,
                        reason = why.reason(),
                    );
                    self.held.insert(at, Held::Failed);
                }
            }
        }
        if answered.suggested.is_some() {
            self.suggested = answered.suggested;
        }
    }
}

impl Workspace {
    /// Whether spelling is checked in `room` of account `account`, or in a
    /// thread of it, and in which languages. One the actor has not resolved,
    /// or cannot, is the account's, and failing that the registered default:
    /// neither says anything to anybody.
    fn spelling_settings(
        &self,
        (account, room, target): (usize, RoomKey, LookupFor),
        cx: &App,
    ) -> Spellcheck {
        let read = |key: &str| {
            let of_room = self.features.room_value(account, room, target, key);
            of_room.cloned().or_else(|| {
                let acct = self.accounts.get(account)?.acct.to_string();
                let context = SettingsContext::Account {
                    account: &acct,
                    place: Place::Account,
                };
                let settings = cx.try_global::<SettingsGlobal>()?;
                let stack = settings.0.stack(&context).ok()?;
                Some(stack.get(key).ok()?.value)
            })
        };
        let known = Spellcheck::default();
        let enabled = read(SPELLCHECK).and_then(|value| value.as_bool());
        let languages = read(SPELLING_LANGUAGES).and_then(|v| serde_json::from_value(v).ok());
        Spellcheck {
            enabled: enabled.unwrap_or(known.enabled),
            languages: languages.unwrap_or(known.languages),
        }
    }

    /// What checks the draft of `composer`.
    pub(super) fn spelling_checks(&self, composer: &Composer, cx: &App) -> Checks {
        let settings = self.spelling_settings(composer.place(), cx);
        let set = tags(&settings);
        let system = &self.spelling.system;
        if !settings.enabled || (set.is_empty() && system.is_empty()) {
            return Checks::default();
        }
        let Some(shelf) = &self.spelling.shelf else {
            return Checks {
                dictionaries: Vec::new(),
                unknown: true,
            };
        };
        Checks {
            dictionaries: chosen(true, &set, system, shelf.tags()),
            unknown: false,
        }
    }

    /// Looks for the dictionaries again at the next frame: the settings
    /// changed.
    pub(super) fn spelling_settings_changed(&mut self) {
        self.spelling.look_again = true;
    }

    /// Forgets the word of a menu that closed, before the composers are
    /// coloured. What was chosen in the menu ran before this frame.
    pub(super) fn forget_closed_spelling_menu(&mut self) {
        if self.menu.is_none() {
            self.spelling.menu = None;
        }
    }

    /// Asks the dictionaries about the words of the open drafts that they
    /// have not answered for, once the last look at them is over; and tries
    /// what waited for that again once nothing is missing.
    pub(super) fn look_up_words(
        &mut self,
        drafts: &[(Checks, BTreeSet<String>)],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.spelling.busy {
            return;
        }
        let own = cx
            .try_global::<SettingsGlobal>()
            .map(|settings| settings.0.config_dir().join(OWN_FOLDER));
        let asked = self.spelling.next_question(drafts, own);
        if asked.is_empty() {
            if self.spelling.wish.is_some() {
                cx.defer_in(window, Self::try_wish);
            }
            return;
        }
        self.spelling.busy = true;
        let answer = cx.background_spawn(async move { asked.answer() });
        cx.spawn(async move |this, cx| {
            let answered = answer.await;
            // A closed window has no use for it.
            let _gone = this.update(cx, |this, cx| {
                this.spelling.take(answered);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// `context_menu::Open` of a composer: opens its menu once it is known
    /// which marked word it is of and what else that may have been, so that
    /// no entry moves under the pointer.
    pub(super) fn open_composer_menu(
        &mut self,
        panel: u64,
        open: Open,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(panel) = self.panel_numbered(panel) {
            self.want(panel, Want::Menu(open), 0, window, cx);
        }
    }

    /// `composer::SuggestSpelling`.
    pub(super) fn suggest_spelling(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.want(panel, Want::Suggest, 0, window, cx);
    }

    /// `composer::NextMisspelling` and `composer::PreviousMisspelling`.
    pub(super) fn step_misspelling(
        &mut self,
        panel: PanelId,
        ahead: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.want(panel, Want::Step { ahead }, 0, window, cx);
    }

    /// `composer::AddToDictionary`: the word of the open menu, or the one a
    /// key means.
    pub(super) fn add_to_dictionary(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let menu = self.spelling.menu.take();
        if let Some(menu) = menu.filter(|menu| menu.panel == panel) {
            self.add_own_word(&menu.word, cx);
        } else {
            self.want(panel, Want::Add, 0, window, cx);
        }
    }

    fn add_own_word(&mut self, word: &str, cx: &mut Context<'_, Self>) {
        if !self.spelling.own.add(word) {
            self.refuse("Refused: your dictionary is full", cx);
            return;
        }
        self.own_words_changed("Added to your dictionary", cx);
    }

    /// The user's own words changed: marks the drafts anew and saves them,
    /// and says `said`, or that they are not saved.
    pub(super) fn own_words_changed(&mut self, said: &'static str, cx: &mut Context<'_, Self>) {
        self.spelling.revision += 1;
        self.data_revision += 1;
        let said = if self.session.saving == Saving::Off {
            "Kept only until Kyubi closes: the file of your dictionary could not be read"
        } else {
            said
        };
        self.status = Some(said.into());
        self.open_state_changed(cx);
        cx.notify();
    }

    /// `composer::UseSuggestion`: puts the suggestion at `place` of the open
    /// menu, from 1, where the word stands, as one step to undo. A word that
    /// changed since stays.
    pub(super) fn use_suggestion(
        &mut self,
        panel: PanelId,
        place: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let menu = self.spelling.menu.take();
        let composer = self.composer_shown(panel);
        let (Some(menu), Some(composer)) = (menu.filter(|m| m.panel == panel), composer) else {
            self.refuse("Refused: open the menu of a misspelled word first", cx);
            return;
        };
        let suggestion = place.checked_sub(1).and_then(|at| menu.suggestions.get(at));
        let Some(suggestion) = suggestion else {
            self.refuse("Refused: there is no such suggestion", cx);
            return;
        };
        let field = composer.field;
        if field.read(cx).value().get(menu.range.clone()) != Some(menu.word.as_str()) {
            self.refuse("Refused: the message has changed", cx);
            return;
        }
        field.update(cx, |state, cx| {
            state.set_selected_range(menu.range, cx);
            state.replace(suggestion.clone(), window, cx);
        });
        self.keep_used(panel.raw(), cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Does `want` in the composer of `panel`, or has it wait until the
    /// dictionaries have answered.
    fn want(
        &mut self,
        panel: PanelId,
        want: Want,
        tries: u8,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.spelling.wish = None;
        let attention = self.attention(panel, window, cx);
        let Some(composer) = self.composer_shown(panel) else {
            if let Want::Menu(open) = want {
                self.show_menu(&open, window, cx);
            }
            return;
        };
        let checks = self.spelling_checks(&composer, cx);
        let draft = self.draft_in(&composer.field, composer.account, cx);
        let closed = closed_to_words(&draft, composer.editing, self.takes_markdown(&composer));
        let read = closed.as_ref().map_or(
            Read {
                marked: Vec::new(),
                pending: false,
            },
            |closed| self.spelling.read(&draft.text, closed, None, &checks),
        );
        let found = Self::found_word(&want, &read, &composer.field, &draft.text, cx);
        let suggests = matches!(want, Want::Menu(_) | Want::Suggest);
        let question = found.as_ref().filter(|_| suggests).map(|range| {
            let word = draft.text.get(range.clone()).unwrap_or_default();
            (word.to_owned(), checks.dictionaries.clone())
        });
        let suggestions = question.as_ref().map(|question| {
            let last = self.spelling.suggested.as_ref();
            last.filter(|(of, _)| of == question)
                .map(|(_, list)| list.clone())
        });
        if (read.pending || suggestions == Some(None)) && tries < MOST_TRIES {
            self.spelling.unsuggested = question.filter(|_| !read.pending);
            self.spelling.wish = Some(Wish {
                want,
                panel,
                text: draft.text,
                at: attention,
                tries: tries + 1,
            });
            cx.notify();
            return;
        }
        self.spelling.menu = None;
        let Some(range) = found else {
            match want {
                Want::Menu(open) => self.show_menu(&open, window, cx),
                _ => self.no_misspelling(&composer, &checks, cx),
            }
            return;
        };
        let word = draft.text.get(range.clone()).unwrap_or_default().to_owned();
        match want {
            Want::Add => self.add_own_word(&word, cx),
            Want::Step { .. } => {
                let start = range.start;
                composer.field.update(cx, |state, cx| {
                    state.set_selected_range(start..start, cx);
                });
                cx.notify();
            }
            Want::Menu(_) | Want::Suggest => {
                let under = composer.field.read(cx).range_to_bounds(&range);
                self.spelling.menu = Some(MenuWord {
                    panel,
                    range,
                    word,
                    suggestions: suggestions.flatten().unwrap_or_default(),
                });
                let open = match want {
                    Want::Menu(open) => open,
                    _ => Open {
                        on: Some(Subject::Composer { panel: panel.raw() }),
                        at: under.map(|under| At {
                            x: under.left().into(),
                            y: under.bottom().into(),
                        }),
                    },
                };
                self.show_menu(&open, window, cx);
            }
        }
    }

    /// The marked word of `read` that `want` is about, as the core says
    /// (SP-6, SP-7).
    fn found_word(
        want: &Want,
        read: &Read,
        field: &gpui::Entity<TextareaState>,
        text: &str,
        cx: &App,
    ) -> Option<Range<usize>> {
        let state = field.read(cx);
        let selected = state.selected_range();
        let at = match want {
            // A click in the text puts the caret there, unless it is inside
            // what is selected.
            Want::Menu(open) if open.at.is_some() => state
                .context_menu_offset()
                .filter(|at| selected.contains(at))
                .unwrap_or_else(|| state.cursor()),
            _ => state.cursor(),
        };
        // Bytes do for the characters' places: both keep the same order.
        let found: Vec<Span> = read
            .marked
            .iter()
            .map(|range| Span {
                from: range.start,
                to: range.end,
            })
            .collect();
        let at = at.min(text.len());
        let which = match want {
            Want::Menu(_) => meant(&found, at, false),
            Want::Suggest | Want::Add => meant(&found, at, true),
            Want::Step { ahead } => next(&found, at, *ahead),
        };
        read.marked.get(which?).cloned()
    }

    /// Says why no word is marked.
    fn no_misspelling(&mut self, composer: &Composer, checks: &Checks, cx: &mut Context<'_, Self>) {
        let usable = self.spelling.usable(&checks.dictionaries).count() > 0;
        let settings = self.spelling_settings(composer.place(), cx);
        let said = if usable {
            "No misspelled words"
        } else if !settings.enabled {
            "Refused: spell checking is off here"
        } else if settings.languages.is_empty() {
            "Refused: no spelling language is set, and there is no dictionary for your system's"
        } else {
            "Refused: there is no dictionary for the languages set here"
        };
        self.refuse(said, cx);
    }

    /// Where the keys go, and the caret in the composer of `panel`.
    fn attention(&self, panel: PanelId, window: &Window, cx: &App) -> Attention {
        let composer = self.composer_shown(panel);
        Attention {
            panel: self.layout.focused_panel(),
            focus: window.focused(cx),
            selected: composer.map_or_default(|composer| composer.field.read(cx).selected_range()),
        }
    }

    /// Tries what waited for the dictionaries again, unless the draft or the
    /// caret changed, the keys went elsewhere or another menu opened since.
    fn try_wish(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(wish) = self.spelling.wish.take() else {
            return;
        };
        let same = self
            .composer_shown(wish.panel)
            .is_some_and(|composer| *composer.field.read(cx).value() == *wish.text);
        let stayed = self.attention(wish.panel, window, cx) == wish.at;
        if same && stayed && self.menu.is_none() {
            self.want(wish.panel, wish.want, wish.tries, window, cx);
        }
    }

    /// Forgets a menu that waits for the dictionaries: another opened.
    pub(super) fn forget_spelling_wish(&mut self) {
        self.spelling.wish = None;
    }

    /// What the open menu of `panel`'s composer offers for a misspelled
    /// word: none where it is of no such word.
    pub(super) fn suggestions_for_menu(&self, panel: u64) -> Option<&[String]> {
        let menu = self.spelling.menu.as_ref();
        let menu = menu.filter(|menu| menu.panel.raw() == panel)?;
        Some(&menu.suggestions)
    }

    /// Whether the user has words of their own.
    pub(super) fn has_own_words(&self) -> bool {
        !self.spelling.own.is_empty()
    }

    /// The languages that spelling is to be checked in and is not, in the
    /// composer of `panel`, each with what is wrong.
    pub(super) fn languages_lacking(&self, panel: u64, cx: &App) -> Vec<String> {
        let composer = self
            .panel_numbered(panel)
            .and_then(|panel| self.composer_shown(panel));
        let (Some(composer), Some(shelf)) = (composer, &self.spelling.shelf) else {
            return Vec::new();
        };
        let settings = self.spelling_settings(composer.place(), cx);
        if !settings.enabled {
            return Vec::new();
        }
        let lacking = |tag: &String| match dictionary(tag.as_bytes(), shelf.tags()) {
            None => Some(format!("No dictionary for {tag}")),
            Some(at) => matches!(self.spelling.held.get(&at), Some(Held::Failed))
                .then(|| format!("The dictionary for {tag} cannot be read")),
        };
        settings.languages.iter().filter_map(lacking).collect()
    }
}

/// The languages set, as the core takes them.
fn tags(settings: &Spellcheck) -> Vec<Vec<u8>> {
    let all = settings.languages.iter();
    all.map(|tag| tag.as_bytes().to_vec()).collect()
}

/// The words of `text` outside `closed`, each once.
pub(super) fn all_words(text: &str, closed: &[Range<usize>]) -> BTreeSet<String> {
    words_in(text, closed, None)
        .into_iter()
        .filter_map(|range| text.get(range).map(str::to_owned))
        .collect()
}

#[cfg(test)]
#[path = "spelling_tests.rs"]
mod tests;
