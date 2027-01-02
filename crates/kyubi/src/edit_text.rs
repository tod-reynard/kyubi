// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi config edit`: the sealed settings of one account, room or space in
//! the user's text editor, from a terminal (D623;
//! [configuration.md, Editing from a terminal](../../../docs/configuration.md#editing-from-a-terminal)).
//!
//! It opens the key storage as `kyubi logs` does (`crate::authenticate`), asks
//! which account and which room are meant, so that neither stands on a
//! command line, and gives the text to `$VISUAL` or `$EDITOR`, or else to
//! the system's text editor. It works
//! while the app runs: what is written starts from what is on the disk,
//! under the lock the app takes too.

use std::io::{BufRead, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode, ExitStatus};
use std::sync::Arc;
use std::time::{Duration, Instant};

use kyubi_core::sealed_settings::{DiskText, EditStep, EditWish, text_edit_step};
use kyubi_matrix::storage::account_settings::Locked;
use kyubi_matrix::storage::rooms::{self, RoomsRead};
use kyubi_matrix::storage::{AccountBook, AcctId, SecretStore, StoreKey};
use kyubi_settings::edit_dir::{self, EditDir};
use kyubi_settings::read::Table;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::store::{AccountInfo, Settings};
use kyubi_settings::text::{Draft, Mistake, schema_beside};
use kyubi_settings::write::{Target, WriteError};

use crate::authenticate::{self, KeySource};
use crate::stop::GivenOut;
use crate::vault::BookVault;
use crate::{Dirs, build_kind, choose_dirs, load_settings, read_harness, refuse};

/// Whose settings are edited.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Which {
    /// An account's own.
    Account,
    /// One room's, in one account.
    Room,
    /// One space's, which its rooms take too.
    Space,
}

/// How a session ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Ended {
    /// A text was taken.
    Saved,
    /// Nothing was changed.
    Unchanged,
    /// The user gave the changes up.
    Discarded,
}

/// How the command that opens an editor came back.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Back {
    /// The user is done with the file.
    Done,
    /// At once, as one does that hands the file to a window and leaves. The
    /// file may still be open.
    AtOnce,
    /// At once, with the file's folder open, since no program opens the file.
    Folder,
}

/// Where the user is asked and told, and what opens a file in an editor.
struct Terminal<'t> {
    input: &'t mut dyn BufRead,
    output: &'t mut dyn Write,
    edit: &'t mut dyn FnMut(&Path) -> Result<Back, String>,
    given_out: GivenOut,
}

impl Terminal<'_> {
    fn say(&mut self, line: &str) -> Result<(), String> {
        writeln!(self.output, "{line}").map_err(|_e| "the terminal is gone".to_owned())
    }

    /// The next line the user types.
    fn ask(&mut self, question: &str) -> Result<String, String> {
        write!(self.output, "{question} ")
            .and_then(|()| self.output.flush())
            .map_err(|_e| "the terminal is gone".to_owned())?;
        let mut line = String::new();
        match self.input.read_line(&mut line) {
            Ok(0) | Err(_) => Err("nothing was answered, so nothing was changed".to_owned()),
            Ok(_) => Ok(line.trim().to_owned()),
        }
    }

    /// Has the user pick one of `entries` by its number.
    fn pick(&mut self, what: &str, entries: &[String]) -> Result<usize, String> {
        for (n, entry) in entries.iter().enumerate() {
            self.say(&format!("{:>3}  {}", n + 1, shown(entry)))?;
        }
        loop {
            let answer = self.ask(&format!("{what} (1 to {}):", entries.len()))?;
            match answer.parse::<usize>() {
                Ok(n) if (1..=entries.len()).contains(&n) => return Ok(n - 1),
                _ => self.say("That is none of the numbers.")?,
            }
        }
    }

    /// Asks a question that is answered by the first letter of one of
    /// `words`.
    fn choose(&mut self, question: &str, words: &[&str]) -> Result<char, String> {
        loop {
            let answer = self.ask(question)?.to_lowercase();
            let first = answer.chars().next();
            if let Some(word) = words.iter().find(|word| word.chars().next() == first) {
                return Ok(word.chars().next().unwrap_or_default());
            }
            self.say(&format!("Answer {}.", words.join(", ")))?;
        }
    }
}

/// A label without what a terminal would take for a command.
fn shown(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// The accounts' settings, opened with their keys.
struct Opened {
    settings: Settings,
    book: Arc<AccountBook>,
    keys: Arc<dyn SecretStore>,
    /// Each account and how it is named in a list.
    accounts: Vec<(AcctId, String)>,
}

fn open(dirs: &Dirs, keys: Arc<dyn SecretStore>) -> Result<Opened, String> {
    let none = || "Kyubi has no account yet".to_owned();
    let book = AccountBook::open_existing(keys.as_ref(), &dirs.data)
        .map_err(|e| format!("the account registry did not open: {e}"))?
        .ok_or_else(none)?;
    let book = Arc::new(book);
    let mut settings = load_settings(&dirs.config)?;
    let registry = book.registry().map_err(|e| e.to_string())?;
    let mut accounts = Vec::new();
    for entry in registry.accounts {
        let info = AccountInfo {
            profile: entry.profile,
            network: entry.network.kind(),
        };
        settings.set_account(&entry.acct.to_string(), info);
        let name = format!("{} ({})", entry.label, entry.homeserver);
        accounts.push((entry.acct, name));
    }
    if accounts.is_empty() {
        return Err(none());
    }
    settings
        .open_accounts(Arc::new(BookVault(Arc::clone(&book))))
        .map_err(|e| format!("the accounts' settings could not be read: {e}"))?;
    Ok(Opened {
        settings,
        book,
        keys,
        accounts,
    })
}

/// An account's sealed room settings, for as long as one edit takes.
struct Rooms<'d> {
    data: &'d Path,
    acct: AcctId,
    key: StoreKey,
}

impl Rooms<'_> {
    /// Gives the store what the file holds now.
    fn give(&self, settings: &mut Settings) -> Result<(), String> {
        let rooms = match rooms::read(self.data, self.acct, &self.key) {
            RoomsRead::Missing => RoomsText::Missing,
            RoomsRead::Text(text) => RoomsText::Text(text.to_string()),
            RoomsRead::Unread => RoomsText::Unread,
        };
        settings
            .set_rooms(&self.acct.to_string(), rooms)
            .map_err(|e| e.to_string())
    }

    fn seal(&self, text: &str) -> Result<(), String> {
        rooms::write(self.data, self.acct, &self.key, text)
            .map_err(|_e| "the room settings could not be saved".to_owned())
    }
}

impl Opened {
    /// The rooms' file of `acct`, given to the store, with the old tables of
    /// rooms from the account's own settings in it (D621).
    fn rooms<'d>(&mut self, dirs: &'d Dirs, acct: AcctId) -> Result<Rooms<'d>, String> {
        let key = StoreKey::read(self.keys.as_ref(), acct)
            .ok()
            .flatten()
            .ok_or("the account's key is not in the key storage")?;
        let rooms = Rooms {
            data: &dirs.data,
            acct,
            key,
        };
        let _lock = self.lock(acct)?;
        rooms.give(&mut self.settings)?;
        let account = acct.to_string();
        if let Ok(Some(text)) = self.settings.fold_rooms(&account) {
            rooms.seal(&text)?;
            rooms.give(&mut self.settings)?;
            let _taken = self.settings.fold_rooms(&account);
        }
        Ok(rooms)
    }

    fn lock(&self, acct: AcctId) -> Result<Option<std::fs::File>, String> {
        self.book
            .lock_settings(acct, Locked::Rooms)
            .map_err(|_e| "another program is changing the room settings".to_owned())
    }

    /// The rooms, or the spaces, with settings of their own.
    fn known(&self, acct: AcctId, which: Which) -> Vec<String> {
        let Some(file) = self.settings.rooms(&acct.to_string()) else {
            return Vec::new();
        };
        let mut ids: Vec<String> = file
            .read
            .sections
            .keys()
            .filter_map(|section| match (&section.table, which) {
                (Table::Room(id), Which::Room) | (Table::Space(id), Which::Space) => {
                    Some(id.clone())
                }
                _ => None,
            })
            .collect();
        ids.dedup();
        ids
    }

    /// Takes `typed` as the settings of `target`, if they still are what
    /// `base` says. Else the store has what they are.
    fn take(
        &mut self,
        target: &Target,
        rooms: &Rooms<'_>,
        draft: &Draft,
        typed: &str,
        base: &str,
    ) -> Result<(), WriteError> {
        let base = Some(base);
        let account = rooms.acct.to_string();
        if matches!(target, Target::Account(_)) {
            return self
                .settings
                .accept_account_text(&account, draft.format, typed, base);
        }
        let io = |step| {
            move |why: String| WriteError::Io {
                step,
                source: std::io::Error::other(why),
            }
        };
        let _lock = self.lock(rooms.acct).map_err(io("file lock"))?;
        rooms.give(&mut self.settings).map_err(io("file read"))?;
        let text = self
            .settings
            .accept_room_text(&account, target, typed, base)?;
        rooms.seal(&text).map_err(io("file write"))
    }
}

/// Asks what is meant, and has it edited until the user is done.
fn session(
    opened: &mut Opened,
    dirs: &Dirs,
    which: Which,
    terminal: &mut Terminal<'_>,
) -> Result<Ended, String> {
    let names: Vec<String> = opened
        .accounts
        .iter()
        .map(|(_, name)| name.clone())
        .collect();
    let account = if names.len() == 1 {
        0
    } else {
        terminal.pick("Which account?", &names)?
    };
    let (acct, _) = opened.accounts[account];
    let rooms = opened.rooms(dirs, acct)?;
    let account = acct.to_string();
    let target = match which {
        Which::Account => Target::Account(account),
        Which::Room | Which::Space => {
            let id = pick_room(opened, acct, which, terminal)?;
            if which == Which::Room {
                Target::Room { account, room: id }
            } else {
                Target::Space { account, space: id }
            }
        }
    };
    let draft = opened
        .settings
        .draft(&target)
        .map_err(|e| format!("these settings cannot be edited as text: {e}"))?;
    let schema = schema_beside(opened.settings.registry(), draft.of).map_err(|e| e.to_string())?;
    let ended = give_out(dirs, &draft, &schema, &terminal.given_out)
        .and_then(|file| until_done(opened, &target, &rooms, &draft, &file, terminal));
    while !terminal.given_out.delete() {
        terminal.say("A program keeps the text file open, so it could not be deleted.")?;
        terminal.ask("Press Enter once you have closed it.")?;
    }
    ended
}

/// Writes the text to a file in a directory that whoever ends the command
/// deletes.
fn give_out(
    dirs: &Dirs,
    draft: &Draft,
    schema: &str,
    given_out: &GivenOut,
) -> Result<PathBuf, String> {
    let mut held = given_out.lock();
    let files = EditDir::new(&dirs.cache, kyubi_platform::set_owner_only)
        .map_err(|e| format!("no private directory could be made for the text: {e}"))?;
    held.insert(files)
        .give_out(draft, schema)
        .map_err(|e| format!("the text could not be written: {e}"))
}

fn pick_room(
    opened: &Opened,
    acct: AcctId,
    which: Which,
    terminal: &mut Terminal<'_>,
) -> Result<String, String> {
    let what = if which == Which::Room {
        "room"
    } else {
        "space"
    };
    let known = opened.known(acct, which);
    let mut entries = known.clone();
    entries.push(format!("another {what}"));
    let picked = if known.is_empty() {
        0
    } else {
        terminal.pick(&format!("Which {what}?"), &entries)?
    };
    if let Some(id) = known.get(picked) {
        return Ok(id.clone());
    }
    loop {
        let id = terminal.ask(&format!(
            "The {what}'s ID, which begins with an exclamation mark:"
        ))?;
        if kyubi_core::ids::RoomId::parse(&id).is_ok() {
            return Ok(id);
        }
        terminal.say("That is no room ID. An address, with a # in front, is not one.")?;
    }
}

fn until_done(
    opened: &mut Opened,
    target: &Target,
    rooms: &Rooms<'_>,
    draft: &Draft,
    file: &Path,
    terminal: &mut Terminal<'_>,
) -> Result<Ended, String> {
    // What the text replaces: the settings as the user last knew them.
    let mut base = draft.text.clone();
    let mut open_again = true;
    loop {
        if open_again {
            // Without the question the file would be gone before it is read.
            let back = terminal.given_out.while_editing(|| (terminal.edit)(file))?;
            if back == Back::Folder {
                terminal.say("No program opens this kind of file, so its folder is open.")?;
            }
            if back != Back::Done {
                terminal.ask("Press Enter once you have saved the text and closed it.")?;
            }
        }
        open_again = true;
        let typed = std::fs::read(file)
            .map_err(|e| (e.kind(), String::new()))
            .and_then(|bytes| {
                String::from_utf8(bytes).map_err(|_e| (ErrorKind::InvalidData, String::new()))
            });
        let mut mistakes = Vec::new();
        let disk = match &typed {
            Err((ErrorKind::NotFound, _)) => DiskText::Gone,
            Err(_) => DiskText::Unreadable,
            Ok(typed) if *typed == draft.text => DiskText::Same,
            Ok(typed) => {
                let check = opened
                    .settings
                    .check_text(draft.of, draft.format, typed)
                    .map_err(|e| e.to_string())?;
                for ignored in &check.ignored {
                    terminal.say(&format!("  {} (ignored)", line(ignored)))?;
                }
                mistakes = check.mistakes;
                if mistakes.is_empty() {
                    DiskText::Good
                } else {
                    DiskText::Bad
                }
            }
        };
        let why = match (text_edit_step(EditWish::Done, disk, false), typed) {
            (EditStep::Take, Ok(typed)) => match terminal
                .given_out
                .kept(|| opened.take(target, rooms, draft, &typed, &base))
            {
                Ok(()) => return Ok(Ended::Saved),
                Err(WriteError::Conflict) => {
                    terminal
                        .say("These settings were changed meanwhile, in Kyubi or elsewhere.")?;
                    match terminal.choose(
                        "Replace them with your text, edit again, or discard your text? (r/e/d)",
                        &["replace", "edit", "discard"],
                    )? {
                        'r' => {
                            // Those there are now, and no later ones.
                            let now = opened.settings.draft(target);
                            base = now.map_err(|e| e.to_string())?.text;
                            open_again = false;
                        }
                        'd' => return Ok(Ended::Discarded),
                        _ => {}
                    }
                    continue;
                }
                Err(e) => vec![format!("The text was not taken: {e}")],
            },
            (EditStep::End, _) => return Ok(Ended::Unchanged),
            _ if mistakes.is_empty() => vec!["The text cannot be read.".to_owned()],
            _ => mistakes.iter().map(line).collect(),
        };
        for line in why {
            terminal.say(&format!("  {line}"))?;
        }
        if terminal.choose(
            "Edit again or discard your text? (e/d)",
            &["edit", "discard"],
        )? == 'd'
        {
            return Ok(Ended::Discarded);
        }
    }
}

fn line(mistake: &Mistake) -> String {
    format!("line {}: {}", mistake.line, shown(&mistake.message))
}

/// The words of `$VISUAL` or `$EDITOR`: a program and its arguments. Quotes
/// keep spaces together, as in a path; nothing else is special, so that a
/// Windows path keeps its backslashes.
fn words(command: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    for c in command.chars() {
        match (quote, c) {
            (Some(q), c) if c == q => quote = None,
            (None, '"' | '\'') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (None, c) if c.is_whitespace() => words.extend(word.take()),
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    words.extend(word);
    words
}

/// An editor that ends sooner than this has not been used.
const AT_ONCE: Duration = Duration::from_secs(1);

/// Runs `program`, and on Windows the script of that name where there is no
/// program: editors such as VS Code are started by one, and only a shell
/// looks for it by itself.
fn start(program: &str, args: &[String], file: &Path) -> std::io::Result<ExitStatus> {
    let run = |program: &str| Command::new(program).args(args).arg(file).status();
    match run(program) {
        Err(e) if cfg!(windows) && e.kind() == ErrorKind::NotFound => {
            run(&format!("{program}.cmd"))
        }
        result => result,
    }
}

/// Opens `file` in the user's editor and waits until that ends.
fn in_editor(file: &Path) -> Result<Back, String> {
    let named = ["VISUAL", "EDITOR"].into_iter().find_map(|name| {
        let words = words(&std::env::var(name).ok()?);
        (!words.is_empty()).then_some(words)
    });
    let Some((program, args)) = named.as_deref().and_then(<[String]>::split_first) else {
        return match kyubi_platform::open_text(file) {
            Ok(kyubi_platform::Opened::Editor) => Ok(Back::AtOnce),
            Ok(kyubi_platform::Opened::Folder) => Ok(Back::Folder),
            Err(_) => Err("no text editor was found. Name one in EDITOR".to_owned()),
        };
    };
    let started = Instant::now();
    let status =
        start(program, args, file).map_err(|e| format!("the editor did not start: {e}"))?;
    if status.success() && started.elapsed() < AT_ONCE {
        Ok(Back::AtOnce)
    } else if status.success() {
        Ok(Back::Done)
    } else {
        Err("the editor ended with an error, so nothing was changed".to_owned())
    }
}

/// Runs the command.
pub(crate) fn run(data_root: Option<PathBuf>, which: Which, from: &KeySource) -> ExitCode {
    // A shell on Windows may not wait for a windowed program and would read
    // the answers itself, so a release build asks in a window of its own.
    let own_window = cfg!(all(windows, not(debug_assertions))) && kyubi_platform::new_console();
    let mut input = std::io::stdin().lock();
    let mut output = std::io::stdout().lock();
    let result = choose_dirs(build_kind(), data_root).and_then(|(source, dirs)| {
        // Before a key is asked for: what a crash left needs none to go.
        edit_dir::clean(&dirs.cache)
            .map_err(|e| format!("texts left by an earlier run could not be deleted: {e}"))?;
        let harness = dirs.root.as_deref().map(read_harness).transpose()?;
        let harness = harness.flatten();
        let keys = authenticate::open(source, &dirs, harness.as_deref(), from)?;
        let mut opened = open(&dirs, keys)?;
        let given_out = GivenOut::default();
        given_out
            .watch()
            .map_err(|e| format!("the system does not say when this command ends: {e}"))?;
        let mut terminal = Terminal {
            input: &mut input,
            output: &mut output,
            edit: &mut in_editor,
            given_out,
        };
        let ended = session(&mut opened, &dirs, which, &mut terminal)?;
        terminal.say(match ended {
            Ended::Saved => {
                "Saved. A running Kyubi takes it over by itself, and says so if a part has to \
                 wait for the account's next start."
            }
            Ended::Unchanged => "Nothing was changed.",
            Ended::Discarded => "Your text was discarded, and nothing was changed.",
        })
    });
    if own_window {
        let mut terminal = Terminal {
            input: &mut input,
            output: &mut output,
            edit: &mut in_editor,
            given_out: GivenOut::default(),
        };
        // Else the window closes before the last line is read.
        let said = result.as_ref().err().map_or("", String::as_str);
        let _closed = terminal
            .say(said)
            .and_then(|()| terminal.ask("Press Enter to close this window."));
        return if result.is_ok() {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(2)
        };
    }
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(reason) => refuse(&reason),
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::storage::FileStore;
    use kyubi_matrix::storage::registry::NetworkPolicy;
    use kyubi_settings::accounts::{AccountVault as _, Held};

    use super::*;

    const ROOM: &str = "!one:example.org";

    /// A data root of this test's own with this many accounts, "Account 1"
    /// and so on.
    fn root(test: &str, accounts: usize) -> (Dirs, Arc<dyn SecretStore>, Vec<AcctId>) {
        let root = std::env::temp_dir().join(format!("kyubi-edit-{test}-{}", std::process::id()));
        let _clean = std::fs::remove_dir_all(&root);
        let dirs = Dirs {
            config: root.join("config"),
            data: root.join("data"),
            cache: root.join("cache"),
            root: Some(root),
        };
        std::fs::create_dir_all(&dirs.config).expect("a directory");
        std::fs::create_dir_all(&dirs.data).expect("a directory");
        let keys = FileStore::new(&dirs.data.join("fixture-secrets")).expect("a store");
        let book = AccountBook::open(&keys, &dirs.data).expect("a new book");
        let accounts = (0..accounts)
            .map(|_| {
                let acct = AcctId::new_random();
                StoreKey::create(&keys, acct).expect("a key");
                std::fs::create_dir_all(dirs.data.join("accounts").join(acct.to_string()))
                    .expect("a directory");
                book.add(
                    acct,
                    "https://example.org",
                    NetworkPolicy::Direct,
                    "default",
                )
                .expect("added");
                acct
            })
            .collect();
        (dirs, Arc::new(keys), accounts)
    }

    /// Runs one command: `answers` are typed, and `edits` are what the editor
    /// makes of the text each time it opens.
    fn edit(
        dirs: &Dirs,
        keys: &Arc<dyn SecretStore>,
        which: Which,
        answers: &str,
        edits: &[&dyn Fn(&str) -> String],
    ) -> (Result<Ended, String>, String) {
        edit_with(dirs, keys, which, answers, edits, Back::Done)
    }

    fn edit_with(
        dirs: &Dirs,
        keys: &Arc<dyn SecretStore>,
        which: Which,
        answers: &str,
        edits: &[&dyn Fn(&str) -> String],
        back: Back,
    ) -> (Result<Ended, String>, String) {
        let mut output = Vec::new();
        let mut left = edits.iter();
        let mut editor = |file: &Path| {
            let text = std::fs::read_to_string(file).expect("the text");
            for private in ["example.org", "Account 1"] {
                assert!(!text.contains(private), "{private} is in the text");
                assert!(!file.to_string_lossy().contains(private), "nor in its name");
            }
            let edited = left.next().expect("the editor opens this often")(&text);
            std::fs::write(file, edited).expect("saved");
            Ok(back)
        };
        let ended = open(dirs, Arc::clone(keys)).and_then(|mut opened| {
            let mut terminal = Terminal {
                input: &mut answers.as_bytes(),
                output: &mut output,
                edit: &mut editor,
                given_out: GivenOut::default(),
            };
            session(&mut opened, dirs, which, &mut terminal)
        });
        assert_eq!(left.count(), 0, "the editor opened each time");
        let edits = dirs.cache.join("edit");
        if edits.exists() {
            let left = std::fs::read_dir(edits).expect("there").count();
            assert_eq!(left, 1, "no text is left, only the gate");
        }
        (ended, String::from_utf8(output).expect("text"))
    }

    fn sealed(dirs: &Dirs, keys: &Arc<dyn SecretStore>, acct: AcctId) -> String {
        let book = AccountBook::open(keys.as_ref(), &dirs.data).expect("the book");
        match BookVault(Arc::new(book)).read(&acct.to_string()) {
            Held::Text(text) => text.text,
            Held::Missing => String::new(),
            Held::Unread => panic!("unread"),
        }
    }

    /// One of two accounts is picked by its label, and its text is sealed as
    /// it was typed. An old plain file is taken over on the way.
    #[test]
    fn an_accounts_text_is_sealed_as_typed() {
        let (dirs, keys, accounts) = root("account", 2);
        let old = dirs.config.join("accounts").join(accounts[1].to_string());
        std::fs::create_dir_all(&old).expect("a directory");
        std::fs::write(
            old.join("settings.jsonc"),
            "{\n  // mine\n  \"writing.composer.markdown\": false\n}\n",
        )
        .expect("written");
        let (ended, said) = edit(
            &dirs,
            &keys,
            Which::Account,
            "9\n2\n",
            &[&|text| text.replace("false", "true /* now */")],
        );
        assert_eq!(ended, Ok(Ended::Saved), "{said}");
        assert!(
            said.contains("Account 2 (https://example.org)")
                && said.contains("none of the numbers")
        );
        assert_eq!(
            sealed(&dirs, &keys, accounts[1]),
            "{\n  // mine\n  \"writing.composer.markdown\": true /* now */\n}\n"
        );
        assert!(!old.exists());
        assert_eq!(sealed(&dirs, &keys, accounts[0]), "");

        let (ended, _) = edit(&dirs, &keys, Which::Account, "2\n", &[&str::to_owned]);
        assert_eq!(ended, Ok(Ended::Unchanged));

        // An editor that only hands the file on: the user says when.
        let text: &dyn Fn(&str) -> String = &|_| "# later\n".to_owned();
        let (ended, said) = edit_with(&dirs, &keys, Which::Account, "1\n\n", &[text], Back::AtOnce);
        assert_eq!(ended, Ok(Ended::Saved));
        assert!(said.contains("Press Enter once"));
    }

    /// A mistake is said with its line, and the text can be mended or given
    /// up.
    #[test]
    fn a_mistake_is_mended_or_given_up() {
        let (dirs, keys, accounts) = root("mistake", 1);
        let wrong: &dyn Fn(&str) -> String = &|_| "[writing.composer]\nmarkdown = 3\n".to_owned();
        let right: &dyn Fn(&str) -> String =
            &|_| "[writing.composer]\nmarkdown = true\n".to_owned();
        let (ended, said) = edit(&dirs, &keys, Which::Account, "d\n", &[wrong]);
        assert_eq!(ended, Ok(Ended::Discarded));
        assert!(said.contains("line 2: "), "{said}");
        assert_eq!(sealed(&dirs, &keys, accounts[0]), "");
        let (ended, _) = edit(&dirs, &keys, Which::Account, "x\ne\n", &[wrong, right]);
        assert_eq!(ended, Ok(Ended::Saved));
        assert_eq!(
            sealed(&dirs, &keys, accounts[0]),
            "[writing.composer]\nmarkdown = true\n"
        );
        // Nobody answers: the text is not taken.
        let (ended, _) = edit(&dirs, &keys, Which::Account, "", &[wrong]);
        ended.expect_err("no answer");
    }

    /// What the app changed while the editor was open is only replaced when
    /// the user says so.
    #[test]
    fn a_change_made_meanwhile_is_asked_about() {
        let (dirs, keys, accounts) = root("meanwhile", 1);
        let theirs = |_: &str| {
            let book = AccountBook::open(keys.as_ref(), &dirs.data).expect("the book");
            let theirs = "{ /* theirs */ \"writing.composer.markdown\": false }";
            let theirs = kyubi_settings::accounts::SealedText::new(
                kyubi_settings::schema::FileFormat::Jsonc,
                theirs,
            );
            BookVault(Arc::new(book))
                .write(&accounts[0].to_string(), &theirs)
                .expect("sealed");
            "{ /* ours */ }".to_owned()
        };
        let (ended, _) = edit(&dirs, &keys, Which::Account, "d\n", &[&theirs]);
        assert_eq!(ended, Ok(Ended::Discarded));
        assert!(sealed(&dirs, &keys, accounts[0]).contains("theirs"));
        let other = |text: &str| theirs(text).replace("ours", "ours at last");
        // Something else must be there when the text is given out.
        let (_, _) = edit(&dirs, &keys, Which::Account, "", &[&|_| "{}".to_owned()]);
        let (ended, said) = edit(&dirs, &keys, Which::Account, "r\n", &[&other]);
        assert_eq!(ended, Ok(Ended::Saved), "{said}");
        assert!(sealed(&dirs, &keys, accounts[0]).contains("ours at last"));
    }

    /// A room is named by its ID once, and picked from the list after that;
    /// a space of the same ID is another.
    #[test]
    fn a_rooms_text_is_its_own() {
        let (dirs, keys, accounts) = root("room", 1);
        let set: &dyn Fn(&str) -> String =
            &|_| "{ \"writing.composer.markdown\": true /* here */ }".to_owned();
        let answers = format!("#den:example.org\n{ROOM}\n");
        let (ended, said) = edit(&dirs, &keys, Which::Room, &answers, &[set]);
        assert_eq!(ended, Ok(Ended::Saved), "{said}");
        let key = StoreKey::read(keys.as_ref(), accounts[0])
            .expect("read")
            .expect("a key");
        let RoomsRead::Text(text) = rooms::read(&dirs.data, accounts[0], &key) else {
            panic!("no room settings");
        };
        assert!(text.contains(ROOM) && text.contains("/* here */"));
        let (ended, said) = edit(
            &dirs,
            &keys,
            Which::Room,
            "1\n",
            &[&|text| {
                assert!(text.contains("/* here */"));
                text.to_owned()
            }],
        );
        assert_eq!(ended, Ok(Ended::Unchanged), "{said}");
        let (ended, _) = edit(
            &dirs,
            &keys,
            Which::Space,
            &format!("{ROOM}\n"),
            &[&|text| {
                assert!(!text.contains("/* here */"));
                text.to_owned()
            }],
        );
        assert_eq!(ended, Ok(Ended::Unchanged));
    }

    /// Without accounts nothing is made, and a registry whose key is gone is
    /// left where it is.
    #[test]
    fn a_root_it_cannot_use_stays_as_it_is() {
        let (dirs, keys, _) = root("no-key", 1);
        let registry = dirs.data.join("accounts.enc");
        let before = std::fs::read(&registry).expect("the registry");
        let empty: Arc<dyn SecretStore> =
            Arc::new(FileStore::at(&dirs.cache.join("other-secrets")));
        assert!(open(&dirs, empty).is_err());
        assert_eq!(std::fs::read(&registry).expect("still there"), before);
        std::fs::remove_file(&registry).expect("removed");
        assert!(open(&dirs, keys).is_err());
        assert!(!registry.exists());
    }

    /// On Windows an editor's command is often a script, which only a shell
    /// finds without its ending.
    #[cfg(windows)]
    #[test]
    fn an_editor_that_is_a_script_starts() {
        let (dirs, _, _) = root("script", 0);
        std::fs::write(dirs.data.join("editor.cmd"), "@echo off\r\n>%2 echo %1\r\n")
            .expect("written");
        let file = dirs.data.join("text of settings.jsonc");
        let editor = dirs.data.join("editor");
        let editor = editor.to_str().expect("a plain path");
        let status = start(editor, &["--wait".to_owned()], &file).expect("started");
        assert!(status.success());
        let text = std::fs::read_to_string(&file).expect("the editor wrote");
        assert_eq!(text.trim(), "--wait");
    }

    #[test]
    fn an_editor_command_is_split_at_spaces() {
        assert_eq!(words("vim"), ["vim"]);
        assert_eq!(words("  code  --wait "), ["code", "--wait"]);
        assert_eq!(
            words(r#""C:\Program Files\Editor\e.exe" -n '' a"b c"d"#),
            [r"C:\Program Files\Editor\e.exe", "-n", "", "ab cd"]
        );
        assert_eq!(words(" "), Vec::<String>::new());
    }
}
