// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which VPN exit an account gets, as the account book keeps it: what the
//! core draws from is what the registry and the file really hold. The core's
//! rules themselves are proved (component 234).

use std::cell::Cell;
use std::collections::HashMap;
use std::path::PathBuf;

use kyubi_core::vpn_exits::{ExitChange, Rules};

use super::*;
use crate::storage::secrets::FileStore;
use crate::storage::{AccountBook, BookError};

/// An account book in a directory of its own.
struct Books {
    dir: PathBuf,
    store: FileStore,
    book: AccountBook,
    /// Whom the last exit was drawn for.
    form: Cell<Option<Seeker>>,
}

impl Books {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kyubi-exits-{}", uuid::Uuid::new_v4()));
        let store = FileStore::new(&dir.join("secrets")).expect("fixture store");
        let book = AccountBook::open(&store, &dir.join("data")).expect("book");
        Self {
            dir,
            store,
            book,
            form: Cell::new(None),
        }
    }

    /// Forgets what is in memory and reads the files again.
    fn reopen(&mut self) {
        self.book = AccountBook::open(&self.store, &self.dir.join("data")).expect("book");
    }

    fn file(&self) -> PathBuf {
        self.dir.join("data").join(EXITS_FILE)
    }

    /// Adds an account as a login does, for the form that an exit was drawn
    /// for last.
    fn add(&self, network: NetworkPolicy, profile: &str) -> Result<AcctId, BookError> {
        let acct = AcctId::new_random();
        self.book.claim_exit(acct, self.form.get(), &network)?;
        self.book
            .add(acct, "https://hs.test", network, profile)
            .map(|_added| acct)
    }

    fn draw(&self, seeker: Seeker) -> Option<NetworkPolicy> {
        self.draw_by(seeker, &any())
    }

    fn draw_by(&self, seeker: Seeker, rules: &Rules) -> Option<NetworkPolicy> {
        self.form.set(Some(seeker));
        self.book
            .draw_exit(ExitSource::Own, seeker, rules, 7)
            .expect("the lists are read")
    }

    fn network(&self, acct: AcctId) -> NetworkPolicy {
        let registry = self.book.registry().expect("registry");
        let mut accounts = registry.accounts.into_iter();
        accounts
            .find(|entry| entry.acct == acct)
            .expect("listed")
            .network
    }

    /// Keeps a list of the user's own of `10.0.0.1` and so on, one for each
    /// of `countries`.
    fn list(&self, countries: &[&str]) {
        let exits = (1..).zip(countries).map(|(last, code)| KeptExit {
            address: Ipv4Addr::new(10, 0, 0, last),
            port: 1080,
            name: format!("exit-{last}"),
            country: Some((*code).to_owned()),
            city: None,
            up: true,
        });
        let list = KeptList {
            source: ExitSource::Own,
            fetched: 1_800_000_000,
            exits: exits.collect(),
        };
        self.book.keep_exits(list).expect("kept");
    }
}

impl Drop for Books {
    fn drop(&mut self) {
        let _left = std::fs::remove_dir_all(&self.dir);
    }
}

/// Rules that allow every country and prefer none.
fn any() -> Rules {
    Rules::Read {
        only: Vec::new(),
        never: Vec::new(),
        different: false,
    }
}

/// The last number of an exit's address.
fn last(network: &NetworkPolicy) -> u8 {
    let NetworkPolicy::Proxy { url, .. } = network else {
        panic!("a proxy")
    };
    let address = url.strip_prefix("socks5h://10.0.0.").expect("its scheme");
    let (last, port) = address.split_once(':').expect("its port");
    assert_eq!(port, "1080");
    last.parse().expect("a number")
}

/// No two accounts get one exit, whatever their profiles, also when one
/// rests, or had it typed by hand, or is only being added. Where none is
/// left, none is drawn.
#[test]
fn every_account_gets_an_exit_of_its_own() {
    let books = Books::new();
    books.list(&["JP", "JP", "SE", "SE"]);
    let first = books.draw(Seeker::form()).expect("one is left");
    let paused = books.add(first.clone(), "home").expect("added");
    books.book.set_enabled(paused, false).expect("written");
    let typed = NetworkPolicy::proxy("socks5://name:word@EXIT-4:1080");
    let typed = if last(&first) == 4 {
        NetworkPolicy::proxy("socks5h://10.0.0.3:1080")
    } else {
        typed
    };
    books.add(typed, "work").expect("added");
    // Two forms are open at once.
    let (one, other) = (Seeker::form(), Seeker::form());
    let mut left = vec![
        last(&books.draw(one).expect("one is left")),
        last(&books.draw(other).expect("one is left")),
        last(&first),
    ];
    assert_eq!(books.draw(Seeker::form()), None);
    left.sort_unstable();
    left.dedup();
    assert_eq!(left.len(), 3, "each has its own");
    // A form that is closed gives its exit back.
    books.book.release_exit(one);
    assert!(books.draw(Seeker::form()).is_some());
}

/// The exit another account has is refused where it would be written, so no
/// order of events gives it to two; a proxy typed by hand may be shared.
#[test]
fn an_exit_is_not_given_twice() {
    let books = Books::new();
    books.list(&["JP", "SE"]);
    let exit = books.draw(Seeker::form()).expect("one is left");
    let has = books.add(exit.clone(), "home").expect("added");
    let other = books.add(NetworkPolicy::Direct, "home").expect("added");
    let again = books.add(exit.clone(), "work");
    assert!(matches!(again, Err(BookError::ExitTaken)));
    let again = books.book.set_network(other, &exit);
    assert!(matches!(again, Err(BookError::ExitTaken)));
    assert_eq!(books.network(other), NetworkPolicy::Direct);
    assert!(books.book.exit_is_taken(other, &exit));
    assert!(!books.book.exit_is_taken(has, &exit));
    assert!(books.book.set_network(has, &exit).expect("written"));
    let NetworkPolicy::Proxy { url, .. } = &exit else {
        panic!("a proxy")
    };
    let typed = NetworkPolicy::proxy(url.clone());
    assert!(books.book.set_network(other, &typed).expect("written"));
}

/// An exit is its account's from before the first request of the login, so
/// that nothing that becomes of the form gives it to another.
#[test]
fn an_exit_is_held_while_its_account_logs_in() {
    let books = Books::new();
    books.list(&["JP"]);
    let (form, late) = (Seeker::form(), Seeker::form());
    let exit = books.draw(form).expect("one is left");
    let (first, second) = (AcctId::new_random(), AcctId::new_random());
    // Another form that still shows it comes too late, and so does an
    // account.
    let refused = books.book.claim_exit(second, Some(late), &exit);
    assert!(matches!(refused, Err(BookError::ExitTaken)));
    let has = books.add(NetworkPolicy::Direct, "home").expect("added");
    assert!(books.book.exit_is_taken(has, &exit));
    let claimed = books.book.claim_exit(first, Some(form), &exit);
    claimed.expect("it was drawn for it");
    books.book.release_exit(form);
    assert_eq!(books.draw(late), None);
    let refused = books.book.set_network(has, &exit);
    assert!(matches!(refused, Err(BookError::ExitTaken)));
    // A login that failed gives it back, and one that did not keeps it.
    books.book.release_exit(Seeker::Account(first));
    assert_eq!(books.draw(late), Some(exit.clone()));
    let claimed = books.book.claim_exit(second, Some(late), &exit);
    claimed.expect("it was drawn for it");
    let added = books
        .book
        .add(second, "https://hs.test", exit.clone(), "home");
    added.expect("its own");
    books.book.release_exit(late);
    assert_eq!(books.draw(Seeker::form()), None);
}

/// The exit an account leaves counts as one it had, whatever was forgotten
/// while it had it.
#[test]
fn an_exit_that_is_left_is_noted() {
    let mut books = Books::new();
    books.list(&["JP", "SE"]);
    let form = Seeker::form();
    let exit = books.draw(form).expect("one is left");
    let acct = books.add(exit.clone(), "home").expect("added");
    books.book.release_exit(form);
    books.book.forget_exits(ExitSource::Own).expect("written");
    books.list(&["JP", "SE"]);
    let direct = books.book.set_network(acct, &NetworkPolicy::Direct);
    assert!(direct.expect("written"));
    books.reopen();
    for seeker in [Seeker::form(), Seeker::form()] {
        let drawn = books.draw(seeker).expect("one is left");
        assert_ne!(drawn, exit, "the unused one");
        books.book.release_exit(seeker);
    }
}

/// An exit that another account had comes last, also after a start and after
/// that account was removed; its own past is no reason against one.
#[test]
fn an_exit_others_had_comes_last() {
    let mut books = Books::new();
    books.list(&["JP", "SE"]);
    let exit = books.draw(Seeker::form()).expect("one is left");
    let left = books.add(exit.clone(), "home").expect("added");
    books
        .book
        .set_network(left, &NetworkPolicy::Direct)
        .expect("written");
    books.reopen();
    let drawn = books.draw(Seeker::form()).expect("one is left");
    assert_ne!(last(&drawn), last(&exit), "the unused one");
    books.book.remove(left).expect("removed");
    books.reopen();
    let form = Seeker::form();
    let drawn = books.draw(form).expect("one is left");
    assert_ne!(last(&drawn), last(&exit), "the unused one");
    // With the other one taken, the used one is still better than none.
    books.add(drawn, "home").expect("added");
    books.book.release_exit(form);
    assert_eq!(books.draw(Seeker::form()), Some(exit.clone()));
    // Forgetting the list forgets who had what.
    books.book.forget_exits(ExitSource::Own).expect("written");
    assert_eq!(books.book.exit_lists().expect("read"), []);
    assert_eq!(books.draw(Seeker::form()), None);
}

/// Pressing for another exit gives another, for an account and for a form.
#[test]
fn another_exit_is_another() {
    let books = Books::new();
    books.list(&["JP", "SE"]);
    let form = Seeker::form();
    let first = books.draw(form).expect("one is left");
    let second = books.draw(form).expect("one is left");
    assert_ne!(first, second);
    let acct = books.add(second.clone(), "home").expect("added");
    books.book.release_exit(form);
    let next = books.draw(Seeker::Account(acct));
    assert_eq!(next, Some(first));
    // Neither the one it has nor the one its form was given last.
    assert_eq!(books.draw(Seeker::Account(acct)), None);
}

#[test]
fn the_settings_choose_the_country() {
    let books = Books::new();
    books.list(&["JP", "SE", "SE"]);
    let code = |text: &str| country(Some(text)).expect("a country");
    let rules = |only: &[&str], never: &[&str], different| Rules::Read {
        only: only.iter().copied().map(code).collect(),
        never: never.iter().copied().map(code).collect(),
        different,
    };
    let seeker = Seeker::form();
    let drawn = books.draw_by(seeker, &rules(&["JP"], &[], true));
    assert_eq!(drawn.as_ref().map(last), Some(1));
    assert_eq!(books.draw_by(seeker, &rules(&["NO"], &[], true)), None);
    assert_eq!(
        books.draw_by(seeker, &rules(&[], &["JP", "SE"], true)),
        None
    );
    assert_eq!(books.draw_by(seeker, &Rules::Unread), None);
    // What a form shows is kept for it until it closes.
    books.book.release_exit(seeker);
    let swede = books.draw_by(Seeker::form(), &rules(&["SE"], &[], true));
    books
        .add(swede.expect("one is left"), "home")
        .expect("added");
    let other = books.draw_by(Seeker::form(), &rules(&[], &[], true));
    assert_eq!(other.as_ref().map(last), Some(1), "the other country");
}

/// At a profile's activation the accounts that ask for it get another exit,
/// each its own, and nobody else does.
#[test]
fn an_activation_changes_who_asks_for_it() {
    let mut books = Books::new();
    books.list(&["JP", "JP", "SE", "SE", "NO"]);
    let add = |books: &Books, profile| {
        let form = Seeker::form();
        let exit = books.draw(form).expect("one is left");
        let acct = books.add(exit.clone(), profile).expect("added");
        books.book.release_exit(form);
        (acct, exit)
    };
    let (asks, stays) = (add(&books, "home"), add(&books, "home"));
    let elsewhere = add(&books, "work");
    let direct = books.add(NetworkPolicy::Direct, "home").expect("added");
    let settings = |change| ExitSettings {
        rules: any(),
        change,
    };
    let all = HashMap::from([
        (asks.0, settings(ExitChange::WhenConnecting)),
        (stays.0, settings(ExitChange::ByHand)),
        (elsewhere.0, settings(ExitChange::WhenConnecting)),
        (direct, settings(ExitChange::WhenConnecting)),
    ]);
    let mut seeds = 0;
    let redrawn = books.book.redraw_exits("home", &all, || {
        seeds += 1;
        Ok::<_, BookError>(seeds)
    });
    let redrawn = redrawn.expect("written");
    assert_eq!((redrawn.changed, redrawn.kept), (1, 0));
    assert_eq!(seeds, 1, "one seed for each change");
    books.reopen();
    let now = books.network(asks.0);
    for other in [&asks.1, &stays.1, &elsewhere.1] {
        assert_ne!(&now, other);
    }
    assert_eq!(books.network(stays.0), stays.1);
    assert_eq!(books.network(elsewhere.0), elsewhere.1);
    assert_eq!(books.network(direct), NetworkPolicy::Direct);
    // Without a list there is no other one, and it keeps what it has.
    books.book.forget_exits(ExitSource::Own).expect("written");
    let redrawn = books
        .book
        .redraw_exits("home", &all, || Ok::<_, BookError>(3))
        .expect("read");
    assert_eq!((redrawn.changed, redrawn.kept), (0, 1));
    assert_eq!(books.network(asks.0), now);
}

/// The file names no exit and no account in plain text, and no output that
/// is meant for a log does.
#[test]
fn nothing_of_it_can_be_read_or_printed() {
    let books = Books::new();
    books.list(&["JP"]);
    let exit = books.draw(Seeker::form()).expect("one is left");
    let acct = books.add(exit.clone(), "home").expect("added");
    let sealed = std::fs::read(books.file()).expect("the file");
    for word in ["exit-1", "10.0.0.1", "JP", &acct.to_string()] {
        let found = sealed.windows(word.len()).any(|at| at == word.as_bytes());
        assert!(!found, "{word}");
    }
    let mark = exit.exit().expect("an exit");
    let list = Exits::load(
        &books.dir.join("data"),
        &StateKey::read(&books.store).expect("read").expect("a key"),
    )
    .expect("the file opens");
    for text in [
        format!("{exit:?}"),
        format!("{mark:?}"),
        format!("{list:?} {:?}", list.list(ExitSource::Own)),
    ] {
        assert!(
            !text.contains("exit-1") && !text.contains("10.0."),
            "{text}"
        );
        assert!(!text.contains("JP"), "{text}");
    }
    assert_eq!(mark.words(), "exit-1 (JP)");
}

/// With a file that does not open nobody knows who has or had what, so
/// nothing is drawn and no exit is written; the next list begins anew.
#[test]
fn a_file_that_does_not_open_draws_nothing() {
    let mut books = Books::new();
    books.list(&["JP", "SE"]);
    let exit = books.draw(Seeker::form()).expect("one is left");
    std::fs::write(books.file(), b"something else").expect("written");
    books.reopen();
    let drawn = books
        .book
        .draw_exit(ExitSource::Own, Seeker::form(), &any(), 7);
    assert!(matches!(drawn, Err(BookError::Exits(_))));
    assert!(matches!(books.add(exit, "home"), Err(BookError::Exits(_))));
    let direct = books.add(NetworkPolicy::Direct, "home").expect("added");
    books.book.remove(direct).expect("removed");
    books.list(&["JP"]);
    books.reopen();
    assert!(books.draw(Seeker::form()).is_some());
}

/// A registry from before there were exits reads as it did, and one without
/// them is written as it was.
#[test]
fn an_older_registry_reads_as_before() {
    let old = r#"{"policy":"proxy","url":"socks5h://127.0.0.1:1080"}"#;
    let network: NetworkPolicy = serde_json::from_str(old).expect("read");
    assert_eq!(network, NetworkPolicy::proxy("socks5h://127.0.0.1:1080"));
    assert_eq!(serde_json::to_string(&network).expect("written"), old);
}

#[test]
fn an_exit_is_named_without_its_providers_domain() {
    let words = |name: &str, country: Option<&str>, city: Option<&str>| {
        ExitMark {
            list: ExitSource::Mullvad,
            name: name.to_owned(),
            country: country.map(ToOwned::to_owned),
            city: city.map(ToOwned::to_owned),
        }
        .words()
    };
    assert_eq!(
        words(
            "jp-tyo-wg-socks5-001.relays.mullvad.net",
            Some("JP"),
            Some("Tokyo")
        ),
        "jp-tyo-wg-socks5-001 (Tokyo, JP)"
    );
    assert_eq!(words("jp2.gw.ivpn.net", None, None), "jp2");
    assert_eq!(words("", Some("JP"), None), "JP");
    assert_eq!(words("", None, None), "an exit without a name");
}
