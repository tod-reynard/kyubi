// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sealed settings in the user's own text editor (D622;
//! [configuration.md, Editing sealed settings as text](../../../docs/configuration.md#editing-sealed-settings-as-text)).
//!
//! A session gives the text of one account, room or space out to a file
//! without names, and lasts until the user is done with it. Whenever the file
//! or the settings may have changed it looks at both, and the core
//! (`kyubi_core::sealed_settings`) decides: a new text is taken, a mistake is
//! said, a change made in the app is written to the file. The sessions are the
//! process's, not a window's, so that whoever locks or quits kyubi can end
//! them all ([`end_all`]).

use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, AsyncApp, Global, Task};
use kyubi_core::sealed_settings::{DiskText, EditStep, EditWish, text_edit_step};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::edit_dir::EditDir;
use kyubi_settings::schema::{FileFormat, TextOf};
use kyubi_settings::store::{Context, Place};
use kyubi_settings::text::{Draft, Mistake, schema_beside};
use kyubi_settings::write::{Target, WriteError};
use serde_json::Value;
use tokio::sync::oneshot;

use crate::file_watch::{self, FileWatch};
use crate::live_files::AT_ACCOUNT_START;
use crate::sealed_files::{self, SealedRead};
use crate::settings::{RoomReports, SettingsGlobal};
use crate::settings_editor::ModuleNotes;

/// How long a file must hold the same text before it is judged: a save is
/// several steps, and the first of them may leave the file empty.
const SETTLED: Duration = Duration::from_millis(100);

/// How long [`end_all`] waits, for an account that does not answer.
const END: Duration = Duration::from_secs(3);

/// The most looks at a file that never settles.
const LOOKS: usize = 20;

/// Whose settings a session edits.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Whose {
    /// Those of the account of this `acct-id`.
    Account(String),
    /// Those of a room or a space of it.
    Room(String, RoomKey),
}

impl Whose {
    /// The text as the store holds it now.
    fn draft(&self, cx: &App) -> Result<Draft, WriteError> {
        match self {
            Self::Account(acct) => cx
                .try_global::<SettingsGlobal>()
                .ok_or(WriteError::AccountUnread)?
                .0
                .draft(&Target::Account(acct.clone())),
            Self::Room(acct, room) => cx
                .try_global::<RoomReports>()
                .and_then(|reports| reports.get(acct, *room))
                .and_then(|report| report.draft.clone())
                .ok_or(WriteError::RoomsUnread),
        }
    }
}

/// Why a text was not taken.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotTaken {
    /// The settings are no longer those the text started from.
    Changed,
    /// In a line.
    Because(String),
}

/// The answer to a text that was to be taken: what else to say of it, or why
/// it was not.
pub type Taken = Result<Vec<String>, NotTaken>;

/// Has a room's account take a text, given first, in the place of the one it
/// started from, if one is given, and else of any. Answers once the store has
/// it.
pub type TakeText = Rc<dyn Fn(String, Option<String>, &mut App) -> Task<Taken>>;

/// What a session last has to say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
    /// Whether the last save was not taken.
    pub refused: bool,
    /// In a line.
    pub text: String,
    /// What is wrong or has no effect in the text, by line.
    pub notes: Vec<String>,
}

impl Said {
    fn well(text: &str) -> Self {
        Self {
            refused: false,
            text: text.to_owned(),
            notes: Vec::new(),
        }
    }
}

const OPEN: &str = "Open in your text editor. Each save applies at once. Kyubi deletes the file \
                    when you are done, but not what your editor keeps, such as a backup.";
const TAKEN: &str = "Your last save applies.";
const TAKEN_OVER: &str = "Your last save applies. It replaced a change made in Kyubi meanwhile.";
const REWRITTEN: &str = "A change made in Kyubi was written to the file.";
const REFUSED: &str = "Your last save has mistakes, so nothing has changed.";
const NOT_TAKEN: &str = "Your last save could not be applied, so nothing has changed.";
const UNREADABLE: &str = "The file cannot be read.";
const NOT_WRITTEN: &str = "A change made in Kyubi could not be written to the file.";

/// How long to wait before each new try to delete a file that an editor keeps
/// open. After the last, the end of kyubi or its next start does it.
const TRIES: [Duration; 5] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(30),
    Duration::from_mins(5),
    Duration::from_mins(30),
];

/// Why no text was given out.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum NotOpened {
    /// The settings store did not give it.
    #[error("{0}")]
    Settings(String),
    /// There is no file to give it out in.
    #[error("no private file could be made for the text")]
    File,
    /// Nothing would notice a save.
    #[error("Kyubi cannot watch the file for your changes")]
    Watch,
}

struct Session {
    whose: Whose,
    take: Option<TakeText>,
    of: TextOf,
    format: FileFormat,
    /// Dropped before `files`: Windows does not let go of a folder that is
    /// watched.
    watch: Option<FileWatch>,
    /// Deletes the file when the session goes.
    files: EditDir,
    file: PathBuf,
    /// What the file held when kyubi last wrote to it or took from it.
    known: String,
    /// What the store held then.
    drafted: String,
    /// A text without a mistake that could not be applied. Whoever gives it
    /// up does not want it tried again.
    not_taken: Option<String>,
    wish: EditWish,
    said: Said,
    /// Whether a look is under way, and whether to look once more after it.
    looking: bool,
    again: bool,
    ended: Vec<oneshot::Sender<()>>,
}

impl Session {
    /// Whether the store holds a change the file does not have yet.
    fn behind(&self, cx: &App) -> bool {
        self.whose
            .draft(cx)
            .is_ok_and(|draft| draft.text != self.drafted)
    }
}

/// The open sessions.
struct TextEdits {
    cache: PathBuf,
    watches: bool,
    open: BTreeMap<u64, Session>,
    next: u64,
    /// What ended and could not be deleted yet, by its session's number.
    left: BTreeMap<u64, EditDir>,
}

impl Global for TextEdits {}

/// Lets sealed settings be edited as text, through files under `cache`.
/// What an earlier run left there is `edit_dir::clean`'s to delete, at the
/// start of the process.
pub fn install(cache: &Path, cx: &mut App) {
    install_with(cache, true, cx);
}

/// [`install`] for a test, which tells of changed files itself ([`look`]).
#[cfg(test)]
pub(crate) fn install_unwatched(cache: &Path, cx: &mut App) {
    install_with(cache, false, cx);
}

fn install_with(cache: &Path, watches: bool, cx: &mut App) {
    cx.set_global(TextEdits {
        cache: cache.to_owned(),
        watches,
        open: BTreeMap::new(),
        next: 0,
        left: BTreeMap::new(),
    });
    cx.observe_global::<SettingsGlobal>(|cx| look_all(|w| matches!(w, Whose::Account(_)), cx))
        .detach();
    cx.observe_global::<RoomReports>(|cx| look_all(|w| matches!(w, Whose::Room(..)), cx))
        .detach();
    // The way out that nobody waits for: the texts are not taken, but they
    // do not stay on the disk either.
    cx.on_app_quit(|cx| {
        delete_all(cx);
        async {}
    })
    .detach();
}

/// The session on `whose` settings, if one is open.
fn session_of(whose: &Whose, cx: &App) -> Option<u64> {
    let edits = cx.try_global::<TextEdits>()?;
    let mut open = edits.open.iter();
    open.find(|(_, s)| s.whose == *whose).map(|(id, _)| *id)
}

/// What the session on `whose` settings has to say, if one is open.
pub fn said<'a>(whose: &Whose, cx: &'a App) -> Option<&'a Said> {
    let id = session_of(whose, cx)?;
    Some(&cx.global::<TextEdits>().open.get(&id)?.said)
}

/// Gives the text of `whose` settings out, and answers the file for the
/// editor. A session that is open already answers its own file, written
/// again if it is gone. `take` has a room's account take a text.
///
/// # Errors
///
/// There is no text to give out, or nowhere to put it.
pub fn begin(whose: &Whose, take: Option<TakeText>, cx: &mut App) -> Result<PathBuf, NotOpened> {
    let settings = |e: WriteError| NotOpened::Settings(e.to_string());
    let draft = whose.draft(cx).map_err(settings)?;
    if let Some(id) = session_of(whose, cx) {
        if with(id, cx, |session| session.files.whole()) == Some(true) {
            return reopen(id, draft, cx).ok_or(NotOpened::File);
        }
        // Somebody emptied the cache, and the lock and the watch went with
        // the file.
        close(id, cx);
    }
    let schema = {
        let store = cx
            .try_global::<SettingsGlobal>()
            .ok_or(WriteError::AccountUnread)
            .map_err(settings)?;
        schema_beside(store.0.registry(), draft.of)
            .map_err(|e| NotOpened::Settings(e.to_string()))?
    };
    let edits = cx.try_global::<TextEdits>().ok_or(NotOpened::File)?;
    let id = edits.next;
    let files = EditDir::new(&edits.cache, kyubi_platform::set_owner_only)
        .map_err(|_it_names_the_folder| NotOpened::File)?;
    let watch = edits
        .watches
        .then(|| {
            let look = move |_: &_, cx: &mut App| look(id, cx);
            let directory = [files.path().to_owned()];
            let (watch, whole) = file_watch::watch_if_possible(&directory, cx, look);
            watch.filter(|_| whole).ok_or(NotOpened::Watch)
        })
        .transpose()?;
    let file = files
        .give_out(&draft, &schema)
        .map_err(|_it_names_the_folder| NotOpened::File)?;
    let session = Session {
        whose: whose.clone(),
        take,
        of: draft.of,
        format: draft.format,
        watch,
        files,
        file: file.clone(),
        known: draft.text.clone(),
        drafted: draft.text,
        not_taken: None,
        wish: EditWish::Live,
        said: Said::well(OPEN),
        looking: false,
        again: false,
        ended: Vec::new(),
    };
    let edits = cx.global_mut::<TextEdits>();
    edits.next += 1;
    edits.open.insert(id, session);
    Ok(file)
}

/// The file of an open session, made again if it is gone. One that was about
/// to end goes on.
fn reopen(id: u64, draft: Draft, cx: &mut App) -> Option<PathBuf> {
    let session = cx.global_mut::<TextEdits>().open.get_mut(&id)?;
    session.wish = EditWish::Live;
    session.ended.clear();
    if let Ok(false) = session.file.try_exists() {
        session.files.rewrite(&session.file, &draft.text).ok()?;
        session.known.clone_from(&draft.text);
        session.drafted = draft.text;
        session.said = Said::well(OPEN);
    }
    Some(session.file.clone())
}

/// Ends the session on `whose` settings as `wish` says, and answers once the
/// file was read a last time: the session may stay open then, with what is
/// wrong said.
pub fn end(whose: &Whose, wish: EditWish, cx: &mut App) -> Task<()> {
    let Some(id) = session_of(whose, cx) else {
        return Task::ready(());
    };
    end_one(id, wish, cx)
}

fn end_one(id: u64, wish: EditWish, cx: &mut App) -> Task<()> {
    let (done, ended) = oneshot::channel();
    if let Some(session) = cx.global_mut::<TextEdits>().open.get_mut(&id) {
        // Giving up is never taken back by an earlier "Done".
        if session.wish != EditWish::GiveUp {
            session.wish = wish;
        }
        session.ended.push(done);
        look(id, cx);
    }
    cx.spawn(async move |_| {
        let _ended_or_gone = ended.await;
    })
}

/// Ends every session, taking what was last saved where it has no mistake,
/// and answers once their files are deleted. For whoever quits or locks
/// kyubi, before the accounts stop.
pub fn end_all(cx: &mut App) -> Task<()> {
    let open: Vec<u64> = cx
        .try_global::<TextEdits>()
        .map_or_default(|edits| edits.open.keys().copied().collect());
    let all: Vec<_> = open
        .into_iter()
        .map(|id| end_one(id, EditWish::GiveUp, cx))
        .collect();
    let late = cx.background_executor().timer(END);
    cx.spawn(async move |cx| {
        let ended = async {
            for one in all {
                one.await;
            }
        };
        tokio::select! {
            () = ended => {}
            () = late => {}
        }
        cx.update(delete_all);
    })
}

/// Whether a session is open.
pub fn any(cx: &App) -> bool {
    cx.try_global::<TextEdits>()
        .is_some_and(|edits| !edits.open.is_empty())
}

/// Whether a file of a session that ended is still there, because it could
/// not be deleted.
pub fn undeleted(cx: &App) -> bool {
    cx.try_global::<TextEdits>()
        .is_some_and(|edits| !edits.left.is_empty())
}

/// Deletes the files of every session, whatever they hold.
fn delete_all(cx: &mut App) {
    if cx.has_global::<TextEdits>() {
        let edits = cx.global_mut::<TextEdits>();
        edits.open.clear();
        edits.left.clear();
    }
}

/// Ends the session and deletes its files, now or as soon as whatever keeps
/// them open lets go.
fn close(id: u64, cx: &mut App) {
    let edits = cx.global_mut::<TextEdits>();
    let Some(session) = edits.open.remove(&id) else {
        return;
    };
    let Session {
        watch,
        files,
        ended,
        ..
    } = session;
    drop(watch);
    if let Err(files) = files.close() {
        edits.left.insert(id, files);
        try_again(id, cx);
    }
    // Whoever waits asks `undeleted` next.
    drop(ended);
}

/// Tries now and then to delete what a session left.
fn try_again(id: u64, cx: &mut App) {
    cx.spawn(async move |cx| {
        for wait in TRIES {
            cx.background_executor().timer(wait).await;
            let gone = cx.update(|cx| {
                let left = &mut cx.global_mut::<TextEdits>().left;
                match left.remove(&id).map(EditDir::close) {
                    Some(Err(files)) => {
                        left.insert(id, files);
                        false
                    }
                    Some(Ok(())) | None => true,
                }
            });
            if gone {
                return;
            }
        }
    })
    .detach();
}

/// Looks at every session, as when each file was reported.
#[cfg(test)]
pub(crate) fn look_everywhere(cx: &mut App) {
    look_all(|_| true, cx);
}

/// Looks at every session that `which` picks.
fn look_all(which: impl Fn(&Whose) -> bool, cx: &mut App) {
    let Some(edits) = cx.try_global::<TextEdits>() else {
        return;
    };
    let picked = edits.open.iter().filter(|(_, s)| which(&s.whose));
    let picked: Vec<u64> = picked.map(|(id, _)| *id).collect();
    for id in picked {
        look(id, cx);
    }
}

/// What a file holds: a text, or what stands for its lack.
type Found = Result<String, DiskText>;

fn read(file: &Path) -> Found {
    match std::fs::read(file) {
        Ok(bytes) => String::from_utf8(bytes).map_err(|_e| DiskText::Unreadable),
        Err(e) if e.kind() == ErrorKind::NotFound => Err(DiskText::Gone),
        Err(_) => Err(DiskText::Unreadable),
    }
}

/// What `file` holds once it holds the same for [`SETTLED`].
async fn settled(file: PathBuf, cx: &AsyncApp) -> Found {
    let look = || {
        let file = file.clone();
        cx.background_executor().spawn(async move { read(&file) })
    };
    let mut found = look().await;
    for _ in 0..LOOKS {
        cx.background_executor().timer(SETTLED).await;
        let next = look().await;
        if next == found {
            return found;
        }
        found = next;
    }
    Err(DiskText::Unreadable)
}

/// Looks at the session's file and settings and does what the core says, or
/// does so once more after the look that is under way.
fn look(id: u64, cx: &mut App) {
    let Some(session) = cx.global_mut::<TextEdits>().open.get_mut(&id) else {
        return;
    };
    if std::mem::replace(&mut session.looking, true) {
        session.again = true;
        return;
    }
    let file = session.file.clone();
    cx.spawn(async move |cx| {
        loop {
            let found = settled(file.clone(), cx).await;
            act(id, found, cx).await;
            let more = cx.update(|cx| {
                let session = cx.global_mut::<TextEdits>().open.get_mut(&id)?;
                let again = std::mem::take(&mut session.again);
                session.looking = again;
                again.then_some(())
            });
            if more.is_none() {
                break;
            }
        }
    })
    .detach();
}

/// The lines of `mistakes`, as the editor counts them.
fn lines(mistakes: &[Mistake]) -> Vec<String> {
    let line = |m: &Mistake| format!("Line {}: {}", m.line, m.message);
    mistakes.iter().map(line).collect()
}

/// How the core sees what the file holds, and what to say of it.
fn judged(session: &Session, found: &Found, cx: &App) -> (DiskText, Vec<String>) {
    let typed = match found {
        Err(lack) => return (*lack, Vec::new()),
        Ok(typed) if *typed == session.known => return (DiskText::Same, Vec::new()),
        Ok(typed)
            if session.wish == EditWish::GiveUp && session.not_taken.as_ref() == Some(typed) =>
        {
            return (DiskText::Bad, Vec::new());
        }
        Ok(typed) => typed,
    };
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return (DiskText::Unreadable, Vec::new());
    };
    match settings.0.check_text(session.of, session.format, typed) {
        Ok(check) if check.mistakes.is_empty() => (DiskText::Good, lines(&check.ignored)),
        Ok(check) => (DiskText::Bad, lines(&check.mistakes)),
        Err(e) => (DiskText::Bad, vec![e.to_string()]),
    }
}

/// Does what the core says to what was found in the session's file.
async fn act(id: u64, found: Found, cx: &mut AsyncApp) {
    let judge = |cx: &mut App| {
        let session = cx.global::<TextEdits>().open.get(&id)?;
        let (disk, notes) = judged(session, &found, cx);
        let behind = session.behind(cx);
        let step = text_edit_step(session.wish, disk, behind);
        Some((session.wish, step, disk, behind, notes))
    };
    let Some((wish, mut step, mut disk, mut behind, mut notes)) = cx.update(judge) else {
        return;
    };
    let mut why = REFUSED;
    if let (EditStep::Take, Ok(typed)) = (step, &found) {
        // First only in the place of what the file started from: the store
        // may not have heard yet of what another program sealed.
        let mut taken = cx.update(|cx| take(id, typed.clone(), true, cx)).await;
        if taken == Err(NotTaken::Changed) {
            behind = true;
            taken = cx.update(|cx| take(id, typed.clone(), false, cx)).await;
        }
        disk = match taken {
            Ok(more) => {
                notes.extend(more);
                DiskText::Same
            }
            Err(e) => {
                why = NOT_TAKEN;
                notes = vec![match e {
                    NotTaken::Changed => "they are being changed elsewhere".to_owned(),
                    NotTaken::Because(e) => e,
                }];
                DiskText::Bad
            }
        };
        step = cx.update(|cx| {
            let Some(draft) = with(id, cx, |s| s.whose.clone()).map(|w| w.draft(cx)) else {
                return EditStep::End;
            };
            let said = Said {
                refused: false,
                text: if behind { TAKEN_OVER } else { TAKEN }.to_owned(),
                notes: std::mem::take(&mut notes),
            };
            with(id, cx, |session| {
                if disk == DiskText::Same {
                    session.not_taken = None;
                    session.known.clone_from(typed);
                    if let Ok(draft) = draft {
                        session.drafted = draft.text;
                    }
                    session.said = said;
                } else {
                    session.not_taken = Some(typed.clone());
                    notes = said.notes;
                }
                // For the wish the text was judged under. Another one, which
                // came meanwhile, is for the next look, with what the file
                // holds by then.
                text_edit_step(wish, disk, false)
            })
            .unwrap_or(EditStep::End)
        });
    }
    if disk == DiskText::Unreadable {
        why = UNREADABLE;
    }
    cx.update(|cx| {
        match step {
            EditStep::Wait if disk == DiskText::Same => {
                // The mistake was taken back.
                with(id, cx, |session| {
                    if session.said.refused {
                        session.said = Said::well(OPEN);
                    }
                });
            }
            EditStep::Wait | EditStep::Take => {}
            EditStep::Refuse => {
                with(id, cx, |session| {
                    // A wish to be done is answered by this, and no more,
                    // unless something was saved or wished since.
                    if session.wish == EditWish::Done && !session.again {
                        session.wish = EditWish::Live;
                    }
                    session.said = Said {
                        refused: true,
                        text: why.to_owned(),
                        notes,
                    };
                    if !session.again {
                        session.ended.clear();
                    }
                });
            }
            EditStep::Rewrite => rewrite(id, cx),
            // Something was saved, or the wish changed, since the file was
            // read: the next look sees to the end.
            EditStep::End if with(id, cx, |s| s.again || s.wish != wish) == Some(true) => {
                with(id, cx, |session| session.again = true);
            }
            EditStep::End => close(id, cx),
        }
        cx.default_global::<SealedRead>().texts += 1;
    });
}

/// Calls `f` on the session, while it is open.
fn with<T>(id: u64, cx: &mut App, f: impl FnOnce(&mut Session) -> T) -> Option<T> {
    cx.global_mut::<TextEdits>().open.get_mut(&id).map(f)
}

/// The settings of an account that its client takes at its start alone.
pub(crate) fn at_start(acct: &str, cx: &App) -> Vec<(&'static str, Option<Value>)> {
    let settings = &cx.global::<SettingsGlobal>().0;
    let place = Place::Account;
    let context = Context::Account {
        account: acct,
        place,
    };
    let stack = settings.stack(&context).ok();
    let modules = ModuleNotes::installed(cx, &|_| false).next_start;
    let keys = AT_ACCOUNT_START.into_iter().chain(modules);
    keys.map(|key| {
        let value = stack.as_ref().and_then(|s| s.get(key).ok());
        (key, value.map(|v| v.value))
    })
    .collect()
}

/// What waits for the account's next start, of what changed since `before`.
pub(crate) fn later(
    acct: &str,
    before: Vec<(&'static str, Option<Value>)>,
    cx: &App,
) -> Vec<String> {
    let now = at_start(acct, cx).into_iter().zip(before);
    now.filter(|(now, before)| now != before)
        .map(|((key, _), _)| format!("{key} takes effect at the account's next start"))
        .collect()
}

/// Has the store take a text as the session's settings: only in the place of
/// what the file started from, if `unchanged` says so.
fn take(id: u64, typed: String, unchanged: bool, cx: &mut App) -> Task<Taken> {
    let Some((whose, format, take, base)) = with(id, cx, |s| {
        let base = unchanged.then(|| s.drafted.clone());
        (s.whose.clone(), s.format, s.take.clone(), base)
    }) else {
        return Task::ready(Ok(Vec::new()));
    };
    match (whose, take) {
        (Whose::Account(acct), _) if cx.has_global::<SettingsGlobal>() => {
            let before = at_start(&acct, cx);
            let store = &mut cx.global_mut::<SettingsGlobal>().0;
            let taken = store.accept_account_text(&acct, format, &typed, base.as_deref());
            sealed_files::accounts_changed(cx);
            Task::ready(match taken {
                Ok(()) => Ok(later(&acct, before, cx)),
                Err(WriteError::Conflict) => Err(NotTaken::Changed),
                Err(e) => Err(NotTaken::Because(e.to_string())),
            })
        }
        (Whose::Room(..), Some(take)) => take(typed, base, cx),
        _ => Task::ready(Err(NotTaken::Because(
            "the settings are not open".to_owned(),
        ))),
    }
}

/// Writes the store's text to the session's file, unless it holds something
/// new by now, which the next look finds.
fn rewrite(id: u64, cx: &mut App) {
    let Some(Ok(draft)) = with(id, cx, |s| s.whose.clone()).map(|whose| whose.draft(cx)) else {
        return;
    };
    with(id, cx, |session| {
        if read(&session.file).as_ref() != Ok(&session.known) {
            session.again = true;
            return;
        }
        let written = session.files.rewrite(&session.file, &draft.text).is_ok();
        // A change that was not written stays owed until the next look.
        if written {
            session.known.clone_from(&draft.text);
            session.drafted = draft.text;
        }
        session.said = Said {
            refused: !written,
            ..Said::well(if written { REWRITTEN } else { NOT_WRITTEN })
        };
    });
}
