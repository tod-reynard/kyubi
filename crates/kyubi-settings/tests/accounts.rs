// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Accounts' own settings in their vault: what counts before it is open, the
//! move of the old plain files, and changes to what it holds (D620).

use std::path::{Path, PathBuf};
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_settings::accounts::{
    AccountVault, Held, LeftPlain, Lost, MemoryVault, SealedText, VaultLock,
};
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, FileId, Options, Settings, SettingsError};
use kyubi_settings::write::{Edit, Target, WriteError};
use proptest::prelude::*;
use serde_json::{Value, json};

const ACCT: &str = "acct-a";
/// Its default is `joined`, its safest value `never`.
const MEDIA: &str = "privacy.media.autoload";
const TYPING: &str = "privacy.activity.typing_notices";
const TAG: &str = "accounts.names.tag";
const ROOM: &str = "!one:example.org";
const SPACE: &str = "!space:example.org";

/// A new configuration directory, with the account's old plain files in it.
fn config(test: &str, plain: &[(&str, &str)]) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-accounts")
        .join(test);
    if dir.exists() {
        std::fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    std::fs::create_dir_all(&dir).expect("the directory is made");
    for (name, text) in plain {
        plain_file(&dir, name, text);
    }
    dir
}

fn plain_file(config: &Path, name: &str, text: &str) -> PathBuf {
    let dir = config.join("accounts").join(ACCT);
    std::fs::create_dir_all(&dir).expect("directories");
    std::fs::write(dir.join(name), text).expect("the file is written");
    dir.join(name)
}

/// A store that knows the account and has no vault yet.
fn closed(config: &Path) -> Settings {
    let mut settings = Settings::load(Options {
        config: config.to_owned(),
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the store loads");
    settings.set_account(
        ACCT,
        AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    settings
}

fn open(config: &Path, vault: &Arc<MemoryVault>) -> Settings {
    let mut settings = closed(config);
    settings
        .open_accounts(Arc::<MemoryVault>::clone(vault))
        .expect("it opens");
    settings
}

fn value(settings: &Settings, key: &str) -> Option<Value> {
    settings
        .account_values(ACCT, &[key.to_owned()])
        .pop()
        .flatten()
}

fn text(format: FileFormat, text: &str) -> SealedText {
    SealedText::new(format, text)
}

fn set(key: &str, value: Value) -> Edit {
    Edit {
        target: Target::Account(ACCT.to_owned()),
        condition: None,
        key: key.to_owned(),
        op: EditOp::Set(value),
    }
}

/// Before the vault is open, and after it is closed, an account's settings
/// are the safest ones and cannot be changed.
#[test]
fn a_closed_vault_counts_as_the_safest() {
    let dir = config("closed", &[]);
    let vault = Arc::new(MemoryVault::default());
    let mut settings = closed(&dir);
    for again in [true, false] {
        assert_eq!(value(&settings, MEDIA), Some(json!("never")));
        assert!(settings.account_unread(ACCT));
        assert!(matches!(
            settings.write(&set(MEDIA, json!("all"))),
            Err(WriteError::AccountUnread)
        ));
        assert!(vault.read(ACCT) == Held::Missing);
        if again {
            settings
                .open_accounts(Arc::<MemoryVault>::clone(&vault))
                .expect("it opens");
            assert_eq!(
                value(&settings, MEDIA),
                Some(json!("joined")),
                "the default"
            );
            settings
                .set_rooms(ACCT, RoomsText::Missing)
                .expect("no rooms");
            settings.close_accounts().expect("it closes");
            assert!(settings.rooms(ACCT).is_none());
        }
    }
}

/// A plain file is sealed as it was typed, in its format, and goes with its
/// folder and with what an interrupted write left there.
#[test]
fn a_plain_file_moves_as_it_was_typed() {
    let typed = "# mine\n[privacy.media]\nautoload = \"never\"   # always\n";
    let dir = config(
        "move",
        &[("settings.toml", typed), (".settings.toml.12.tmp", "old")],
    );
    let vault = Arc::new(MemoryVault::default());
    let settings = open(&dir, &vault);
    assert!(vault.read(ACCT) == Held::Text(text(FileFormat::Toml, typed)));
    assert_eq!(value(&settings, MEDIA), Some(json!("never")));
    assert!(!dir.join("accounts").exists(), "nothing is left");
    assert_eq!(settings.left_plain(), LeftPlain::default());

    // Nothing but what an interrupted write left goes too.
    plain_file(&dir, ".settings.toml.12.tmp", "old");
    let settings = open(&dir, &vault);
    assert!(!settings.account_unread(ACCT));
    assert!(!dir.join("accounts").exists());
}

/// The folder of an account this store does not know stays as it is: it may
/// be another computer's that shares the directory. It is counted.
#[test]
fn a_strangers_plain_file_is_left_alone() {
    let dir = config("stranger", &[]);
    let vault = Arc::new(MemoryVault::default());
    let accounts = dir.join("accounts");
    std::fs::create_dir_all(accounts.join("acct-empty")).expect("directories");
    let path = accounts.join("acct-gone");
    std::fs::create_dir_all(&path).expect("directories");
    std::fs::write(path.join("settings.jsonc"), "{}").expect("written");
    let mut settings = open(&dir, &vault);
    assert!(vault.read("acct-gone") == Held::Missing);
    assert!(path.join("settings.jsonc").exists());
    assert_eq!(settings.left_plain().unknown, 1);
    // Once it is known here, its file is taken over.
    let info = settings.accounts().next().expect("an account").1.clone();
    settings.set_account("acct-gone", info);
    assert!(vault.read("acct-gone") == Held::Text(text(FileFormat::Jsonc, "{}")));
    assert!(!path.exists());
}

/// Of an old settings file that is a link only the link goes, and the store
/// says that what it led to is still there.
#[cfg(unix)]
#[test]
fn a_linked_plain_file_is_taken_over_and_said() {
    let dir = config("linked", &[("elsewhere", "{}")]);
    let folder = dir.join("accounts").join(ACCT);
    let target = dir.join("elsewhere.jsonc");
    std::fs::rename(folder.join("elsewhere"), &target).expect("moved");
    std::os::unix::fs::symlink(&target, folder.join("settings.jsonc")).expect("linked");
    let vault = Arc::new(MemoryVault::default());
    let settings = open(&dir, &vault);
    assert!(vault.read(ACCT) == Held::Text(text(FileFormat::Jsonc, "{}")));
    assert!(target.exists() && !folder.exists());
    assert!(settings.left_plain().linked);
}

/// A file whose identifying values cannot be taken out is sealed whole, and
/// every other setting in it still counts.
#[test]
fn a_file_that_cannot_be_split_is_sealed_whole() {
    let twice = "{ \"accounts.names.tag\": \"A\", \"accounts.names.tag\": \"B\", \
                 \"privacy.media.autoload\": \"all\" }";
    let alias = "accounts.names.tag: &tag ME\naccounts.names.device: *tag\n\
                 privacy.media.autoload: all\n";
    for (test, name, format, typed) in [
        ("twice", "settings.jsonc", FileFormat::Jsonc, twice),
        ("alias", "settings.yaml", FileFormat::Yaml, alias),
    ] {
        let dir = config(test, &[(name, typed)]);
        let vault = Arc::new(MemoryVault::default());
        let settings = open(&dir, &vault);
        assert_eq!(value(&settings, MEDIA), Some(json!("all")), "{test}");
        assert!(
            vault.read(ACCT) == Held::Text(text(format, typed)),
            "{test}"
        );
        assert!(
            settings.draft(&Target::Account(ACCT.to_owned())).is_err(),
            "{test}: nothing that names someone is given out"
        );
        assert!(!dir.join("accounts").exists(), "{test}");
    }
}

/// An identifying value that is in the text all the same goes from it when
/// the setting is changed, so that a reset does not bring it back.
#[test]
fn a_change_takes_an_identifying_value_out_of_the_text() {
    let dir = config("in-text", &[]);
    let vault = Arc::new(MemoryVault::default());
    let whole = text(FileFormat::Jsonc, r#"{ "accounts.names.tag": "OLD" }"#);
    vault.put(ACCT, Held::Text(whole));
    let mut settings = open(&dir, &vault);
    assert_eq!(value(&settings, TAG), Some(json!("OLD")));
    settings.write(&set(TAG, json!("NEW"))).expect("written");
    assert_eq!(value(&settings, TAG), Some(json!("NEW")));
    let reset = Edit {
        op: EditOp::Remove,
        ..set(TAG, json!(null))
    };
    settings.write(&reset).expect("written");
    assert_ne!(value(&settings, TAG), Some(json!("OLD")));
}

/// One line of an old settings file: the setting, its value as JSON, and
/// whether it is in a condition block.
fn entry() -> impl Strategy<Value = (&'static str, &'static str, bool)> {
    let line = prop_oneof![
        Just((TAG, "\"ME\"")),
        Just((TAG, "7")),
        Just(("accounts.names.device", "\"den\"")),
        Just(("accounts.names.device", "null")),
        Just((MEDIA, "\"never\"")),
        Just((MEDIA, "\"nonsense\"")),
        Just(("writing.composer.markdown", "false")),
        Just(("no.such", "[1, 2]")),
    ];
    (line, any::<bool>()).prop_map(|((key, value), block)| (key, value, block))
}

/// The entries as a file of `format`, with comments between them.
fn written(format: FileFormat, entries: &[(&str, &str, bool)]) -> String {
    let (plain, block): (Vec<_>, Vec<_>) = entries.iter().partition(|(.., block)| !block);
    let lines = |entries: &[&(&str, &str, bool)], indent: &str, sign: &str, end: &str| {
        let line = |(key, value, _): &&(&str, &str, bool)| {
            format!("{indent}\"{key}\"{sign} {value}{end}\n")
        };
        entries.iter().map(line).collect::<String>()
    };
    match format {
        FileFormat::Jsonc => format!(
            "// top\n{{\n{}  /* a block */ \"[dm]\": {{\n{}  }} // end\n}}\n",
            lines(&plain, "  ", ":", ", // of mine"),
            lines(&block, "    ", ":", ","),
        ),
        FileFormat::Toml => format!(
            "# top\n{}\n[\"[dm]\"] # a block\n{}",
            lines(&plain, "", " =", " # of mine"),
            lines(&block, "", " =", ""),
        ),
        FileFormat::Yaml => {
            let inside = lines(&block, "  ", ":", "");
            let head = if inside.is_empty() {
                ""
            } else {
                "\"[dm]\": # a block\n"
            };
            format!(
                "# top\n{}{head}{inside}",
                lines(&plain, "", ":", " # of mine")
            )
        }
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// A file that moved is read as it was read before, whatever stands in
    /// it, and is only gone once it is sealed.
    #[test]
    fn a_moved_file_says_what_it_said(
        entries in proptest::collection::vec(entry(), 0..6),
        format in prop_oneof![
            Just(FileFormat::Jsonc), Just(FileFormat::Toml), Just(FileFormat::Yaml)
        ],
    ) {
        let typed = written(format, &entries);
        let extension = match format {
            FileFormat::Jsonc => "jsonc",
            FileFormat::Toml => "toml",
            FileFormat::Yaml => "yaml",
        };
        let name = format!("settings.{extension}");
        let whole = Arc::new(MemoryVault::default());
        whole.put(ACCT, Held::Text(text(format, &typed)));
        let before = open(&config("said", &[]), &whole);
        let dir = config("said", &[(&name, &typed)]);
        let vault = Arc::new(MemoryVault::default());
        let after = open(&dir, &vault);
        if after.account_lost(ACCT) == Some(Lost::OldFile) {
            // TOML takes no key twice.
            prop_assert!(dir.join("accounts").exists() && format != FileFormat::Jsonc);
            prop_assert!(vault.read(ACCT) == Held::Missing);
            return Ok(());
        }
        prop_assert!(!dir.join("accounts").exists());
        let id = FileId::Account(ACCT.to_owned());
        let read = |settings: &Settings| {
            let read = settings.file(&id).expect("known").read.clone();
            let mut sections = read.sections;
            sections.retain(|_, values| !values.is_empty());
            (sections, read.unread)
        };
        prop_assert_eq!(read(&before), read(&after), "{}", typed);
        let Held::Text(held) = vault.read(ACCT) else {
            return Err(TestCaseError::fail("nothing is held"));
        };
        let mut identifying: Vec<_> = entries
            .iter()
            .filter(|(key, ..)| [TAG, "accounts.names.device"].contains(key))
            .map(|(key, _, block)| (key, block))
            .collect();
        let all = identifying.len();
        identifying.sort_unstable();
        identifying.dedup();
        if identifying.len() == all {
            prop_assert!(
                !held.text.contains("accounts.names") && !held.text.contains("\"names\""),
                "{}", held.text
            );
        }
    }
}

/// A plain file that does not parse stays and counts as the safest, as do two
/// of them and one that says something else than the vault; one that says the
/// same is only left over.
#[test]
fn a_plain_file_nobody_can_be_sure_of_stays() {
    let vault = Arc::new(MemoryVault::default());
    let loose = r#"{ "privacy.media.autoload": "all" }"#;
    for (test, files) in [
        ("broken", &[("settings.jsonc", "{")][..]),
        ("two", &[("settings.jsonc", "{}"), ("settings.toml", "")]),
    ] {
        let dir = config(test, files);
        let mut settings = open(&dir, &vault);
        assert_eq!(value(&settings, MEDIA), Some(json!("never")), "{test}");
        assert!(vault.read(ACCT) == Held::Missing, "{test}");
        assert_eq!(
            settings.unread_files().collect::<Vec<_>>(),
            [&FileId::Account(ACCT.to_owned())]
        );
        assert!(!settings.discard_account(ACCT).expect("nothing sealed"));
        for (name, _) in files {
            assert!(dir.join("accounts").join(ACCT).join(name).exists());
        }
    }
    vault.put(ACCT, Held::Text(text(FileFormat::Jsonc, loose)));
    let dir = config("other", &[("settings.jsonc", "{}")]);
    let mut settings = open(&dir, &vault);
    assert_eq!(value(&settings, MEDIA), Some(json!("never")));
    assert!(dir.join("accounts").exists());
    // The sealed one is what kyubi changed since, so the old one goes.
    assert_eq!(settings.account_lost(ACCT), Some(Lost::Disagree));
    assert!(settings.discard_account(ACCT).expect("discarded"));
    assert!(vault.read(ACCT) == Held::Text(text(FileFormat::Jsonc, loose)));
    assert!(!dir.join("accounts").exists());

    // One that does not open is set aside, and the old one moves.
    vault.put(ACCT, Held::Unread);
    let dir = config("aside", &[("settings.jsonc", "{}")]);
    let mut settings = open(&dir, &vault);
    assert_eq!(settings.account_lost(ACCT), Some(Lost::Sealed));
    assert!(settings.discard_account(ACCT).expect("discarded"));
    assert_eq!(settings.account_lost(ACCT), None);
    assert!(vault.read(ACCT) == Held::Text(text(FileFormat::Jsonc, "{}")));
    assert!(!dir.join("accounts").exists());

    let dir = config("same", &[("settings.jsonc", "{}")]);
    let settings = open(&dir, &vault);
    assert!(!settings.account_unread(ACCT));
    assert!(!dir.join("accounts").exists());
}

/// What does not open stays until it is discarded, and a change is refused
/// meanwhile.
#[test]
fn what_does_not_open_is_the_safest_until_it_is_discarded() {
    let dir = config("unopened", &[]);
    let vault = Arc::new(MemoryVault::default());
    vault.put(ACCT, Held::Unread);
    let mut settings = open(&dir, &vault);
    assert_eq!(value(&settings, MEDIA), Some(json!("never")));
    assert!(matches!(
        settings.write(&set(MEDIA, json!("all"))),
        Err(WriteError::AccountUnread)
    ));
    assert!(vault.read(ACCT) == Held::Unread);
    assert!(settings.discard_account(ACCT).expect("discarded"));
    assert_eq!(value(&settings, MEDIA), Some(json!("joined")));
    // One that opens after all is not thrown away.
    vault.put(ACCT, Held::Unread);
    let mut settings = open(&dir, &vault);
    let held = Held::Text(text(
        FileFormat::Jsonc,
        "{ \"privacy.media.autoload\": \"never\" }",
    ));
    vault.put(ACCT, held.clone());
    assert!(settings.discard_account(ACCT).expect("read again"));
    assert!(vault.read(ACCT) == held);
}

/// A change starts from what the vault holds, not from what the store read
/// before, and moves nothing else in the text.
#[test]
fn a_change_starts_from_what_is_sealed_now() {
    let dir = config("change", &[]);
    let vault = Arc::new(MemoryVault::default());
    let mut settings = open(&dir, &vault);
    // Another program's change, which this store has not read.
    let theirs = "{\n  // theirs\n  \"privacy.media.autoload\": \"never\"\n}\n";
    vault.put(ACCT, Held::Text(text(FileFormat::Jsonc, theirs)));
    settings.write(&set(TAG, json!("W"))).expect("written");
    let Held::Text(after) = vault.read(ACCT) else {
        panic!("nothing is held");
    };
    assert_eq!(
        after.text, theirs,
        "a value that names someone is not in it"
    );
    assert_eq!(after.kept[&None][TAG], json!("W"));
    settings
        .write(&set("writing.composer.markdown", json!(false)))
        .expect("written");
    let Held::Text(after) = vault.read(ACCT) else {
        panic!("nothing is held");
    };
    assert_eq!(
        after.text,
        "{\n  // theirs\n  \"privacy.media.autoload\": \"never\",\n  \"writing.composer.markdown\": false\n}\n"
    );
    assert!(SealedText::from_document(&after.document()) == Some(after));
    assert_eq!(value(&settings, MEDIA), Some(json!("never")));
    assert_eq!(value(&settings, TAG), Some(json!("W")));
    assert!(!dir.join("accounts").exists(), "no plain file is made");

    assert!(!settings.refresh_accounts().expect("read"));
    vault.put(ACCT, Held::Text(text(FileFormat::Toml, "")));
    assert!(settings.refresh_accounts().expect("read"));
    assert_eq!(value(&settings, MEDIA), Some(json!("joined")));

    settings.forget_account(ACCT);
    assert!(matches!(
        settings.write(&set(TAG, json!("X"))),
        Err(WriteError::Store(SettingsError::UnknownAccount))
    ));
}

/// A vault that cannot be written to.
struct Full(MemoryVault);

impl AccountVault for Full {
    fn lock(&self, account: &str) -> std::io::Result<VaultLock> {
        self.0.lock(account)
    }

    fn read(&self, account: &str) -> Held {
        self.0.read(account)
    }

    fn write(&self, _account: &str, _text: &SealedText) -> std::io::Result<()> {
        Err(std::io::Error::other("full"))
    }

    fn discard(&self, account: &str) -> std::io::Result<()> {
        self.0.discard(account)
    }
}

/// A plain file that could not be sealed stays, its values hold, and no
/// change is made that the two would disagree on.
#[test]
fn a_plain_file_that_cannot_be_sealed_still_counts() {
    let dir = config(
        "full",
        &[("settings.jsonc", r#"{ "privacy.media.autoload": "never" }"#)],
    );
    let mut settings = closed(&dir);
    settings
        .open_accounts(Arc::new(Full(MemoryVault::default())))
        .expect("it opens");
    assert!(!settings.account_unread(ACCT));
    assert_eq!(value(&settings, MEDIA), Some(json!("never")));
    assert!(matches!(
        settings.write(&set(MEDIA, json!("all"))),
        Err(WriteError::AccountUnread)
    ));
    assert!(dir.join("accounts").exists());
}

/// The old tables of rooms and spaces go to the room settings, beneath what
/// is sealed there, and leave the account's text only once that is written.
#[test]
fn old_room_tables_move_to_the_room_settings() {
    let jsonc = format!(
        "{{\n  // mine\n  \"privacy.media.autoload\": \"never\",\n  \"rooms\": {{\n    \"{ROOM}\": {{ \
         \"{TYPING}\": true, \"settings_parent\": \"{SPACE}\", \
         \"[dm]\": {{ \"{TYPING}\": false }} }}\n  }},\n  \"spaces\": {{ \"{SPACE}\": \
         {{ \"{TYPING}\": true }} }}\n}}\n"
    );
    let toml = format!(
        "# mine\nprivacy.media.autoload = \"never\"\n[rooms.\"{ROOM}\"]\nsettings_parent = \
         \"{SPACE}\"\n\"{TYPING}\" = true\n\"[dm]\".\"{TYPING}\" = false\n[spaces.\"{SPACE}\"]\n\"{TYPING}\" = true\n"
    );
    let yaml = format!(
        "# mine\nprivacy.media.autoload: never\nrooms:\n  \"{ROOM}\":\n    settings_parent: \
         \"{SPACE}\"\n    {TYPING}: true\n    \"[dm]\":\n      {TYPING}: false\nspaces:\n  \"{SPACE}\":\n    {TYPING}: true\n"
    );
    for (name, old) in [
        ("settings.jsonc", jsonc),
        ("settings.toml", toml),
        ("settings.yaml", yaml),
    ] {
        let dir = config("fold", &[(name, &old)]);
        let vault = Arc::new(MemoryVault::default());
        let mut settings = open(&dir, &vault);
        assert!(matches!(
            settings.fold_rooms(ACCT),
            Err(WriteError::RoomsUnread)
        ));
        let sealed = format!(r#"{{ "spaces": {{ "{SPACE}": {{ "{TYPING}": false }} }} }}"#);
        settings
            .set_rooms(ACCT, RoomsText::Text(sealed))
            .expect("given");
        let folded = settings.fold_rooms(ACCT).expect("folds").expect("a text");
        assert!(
            settings
                .file(&FileId::Account(ACCT.to_owned()))
                .is_some_and(|f| f.text.contains(ROOM)),
            "{name}: not before it is sealed"
        );
        settings
            .set_rooms(ACCT, RoomsText::Text(folded))
            .expect("given");
        assert_eq!(settings.fold_rooms(ACCT).expect("folds"), None);
        let account = settings
            .file(&FileId::Account(ACCT.to_owned()))
            .expect("known");
        assert!(!account.text.contains("example.org"), "{}", account.text);
        assert_eq!(name != "settings.yaml", account.text.contains("mine"));
        assert_eq!(value(&settings, MEDIA), Some(json!("never")), "{name}");
        let rooms = settings.rooms(ACCT).expect("given");
        let values: Vec<_> = rooms
            .read
            .sections
            .iter()
            .map(|(section, values)| {
                (
                    section.table.path().concat(),
                    section.condition.is_some(),
                    values[TYPING].clone(),
                )
            })
            .collect();
        assert_eq!(
            values,
            [
                (format!("rooms{ROOM}"), false, json!(true)),
                (format!("rooms{ROOM}"), true, json!(false)),
                (format!("spaces{SPACE}"), false, json!(false)),
            ],
            "{name}: the sealed value stays"
        );
        assert_eq!(rooms.read.settings_parents.len(), 1);
        assert_eq!(settings.fold_rooms(ACCT).expect("folds"), None);
    }
}

/// What identifies someone goes beside the text even where Kyubi cannot use
/// it: it is refused there as it was in the file, and counts as its safest
/// value where it may have been in force (D147).
#[test]
fn an_unusable_identifying_value_is_kept_and_still_refused() {
    let text = r#"{ "accounts.names.device": 5, "[dm]": { "accounts.names.tag": "ME" } }"#;
    let dir = config("unusable", &[("settings.jsonc", text)]);
    let vault = Arc::new(MemoryVault::default());
    let settings = open(&dir, &vault);
    let Held::Text(held) = vault.read(ACCT) else {
        panic!("the file moved");
    };
    assert!(!held.text.contains("names.device") && !held.text.contains("ME"));
    let kept: Vec<_> = held.kept.values().flat_map(|v| v.values()).collect();
    assert_eq!(kept, [&json!(5), &json!("ME")]);
    let file = settings
        .file(&FileId::Account(ACCT.to_owned()))
        .expect("known");
    let codes: Vec<_> = file.diagnostics.iter().map(|d| d.code).collect();
    assert!(codes.contains(&"condition-content"), "{codes:?}");
    assert_eq!(codes.len(), 2, "{codes:?}");
    assert_eq!(file.read.unread.keys.len(), 1);
    assert!(
        file.read
            .sections
            .values()
            .all(std::collections::BTreeMap::is_empty)
    );
}
