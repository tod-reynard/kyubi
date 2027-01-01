// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sealed settings as a text to edit: what it leaves out, what is refused,
//! and that comments and formatting come back as they were typed (D621,
//! D622).

use std::path::PathBuf;
use std::sync::Arc;

use kyubi_core::egress::NetworkPolicy;
use kyubi_core::network::EnvFindings;
use kyubi_settings::Registry;
use kyubi_settings::accounts::{AccountVault as _, Held, MemoryVault, SealedText};
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::{FileFormat, TextOf};
use kyubi_settings::store::{AccountInfo, Options, Settings};
use kyubi_settings::text::{Draft, schema_beside};
use kyubi_settings::write::{Edit, Target, WriteError};
use proptest::prelude::*;
use serde_json::json;

const ACCT: &str = "acct-a";
const ROOM: &str = "!one:example.org";
const OTHER: &str = "!two:example.org";
const SPACE: &str = "!space:example.org";

/// A store with one account, whose old file holds `text`, and its vault.
fn store(text: Option<(FileFormat, &str)>) -> (Settings, Arc<MemoryVault>) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("kyubi-settings-text");
    let thread = std::thread::current().id();
    let plain = dir.join(format!("{}-{thread:?}", std::process::id()));
    if plain.exists() {
        std::fs::remove_dir_all(&plain).expect("the old directory goes");
    }
    let account = plain.join("accounts").join(ACCT);
    std::fs::create_dir_all(&account).expect("the directory is made");
    if let Some((format, text)) = text {
        let file = account.join(format!("settings.{}", format.name()));
        std::fs::write(file, text).expect("the old file");
    }
    let vault = Arc::new(MemoryVault::default());
    let mut settings = Settings::load(Options {
        config: plain,
        machine_policy: None,
        env: EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Toml,
    })
    .expect("the store loads");
    settings
        .open_accounts(Arc::<MemoryVault>::clone(&vault))
        .expect("it opens");
    settings.set_account(
        ACCT,
        AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Direct,
        },
    );
    settings
        .set_rooms(ACCT, RoomsText::Missing)
        .expect("no rooms");
    (settings, vault)
}

fn account() -> Target {
    Target::Account(ACCT.to_owned())
}

fn room(id: &str) -> Target {
    Target::Room {
        account: ACCT.to_owned(),
        room: id.to_owned(),
    }
}

fn space() -> Target {
    Target::Space {
        account: ACCT.to_owned(),
        space: SPACE.to_owned(),
    }
}

#[expect(clippy::panic, reason = "an account that holds nothing fails the test")]
fn held(vault: &MemoryVault) -> String {
    match vault.read(ACCT) {
        Held::Text(text) => text.text,
        _ => panic!("nothing is held"),
    }
}

/// `draft` as someone edits it: with `to` in the place of `from`.
fn typed(draft: &Draft, from: &str, to: &str) -> String {
    assert!(draft.text.contains(from), "{}", draft.text);
    draft.text.replacen(from, to, 1)
}

fn take_room(settings: &mut Settings, target: &Target, typed: &str) {
    let text = settings
        .accept_room_text(ACCT, target, typed, None)
        .expect("taken");
    settings
        .set_rooms(ACCT, RoomsText::Text(text))
        .expect("given");
}

/// In each format: a text leaves out what identifies someone, keeps every
/// comment and space, and what was left out is still there afterwards.
#[test]
fn an_accounts_text_names_nobody_and_keeps_its_form() {
    let jsonc = "{\n  \"$schema\": \"../../schemas/account.schema.json\",\n  // Quiet, please.\n  \
                 \"writing.composer.markdown\":   true, // always\n  \"accounts.names.tag\": \"ME\",\n  \
                 \"accounts.names.device\": \"den\"\n}\n";
    let toml = "#:schema ../../schemas/account.schema.json\n# Quiet, please.\nwriting.composer.markdown   \
                = true # always\n\n[accounts.names]\ntag = \"ME\"\ndevice = \
                \"den\"\n";
    let yaml = "# yaml-language-server: $schema=../../schemas/account.schema.json\n# Quiet, \
                please.\nwriting.composer.markdown: true # always\naccounts.names.tag: \
                ME\naccounts.names.device: den\n";
    for (format, sealed) in [
        (FileFormat::Jsonc, jsonc),
        (FileFormat::Toml, toml),
        (FileFormat::Yaml, yaml),
    ] {
        let (mut settings, vault) = store(Some((format, sealed)));
        let draft = settings.draft(&account()).expect("a text");
        assert_eq!((draft.of, draft.format), (TextOf::Account, format));
        for out in ["\"ME\"", ": ME", "den", "../.."] {
            assert!(!draft.text.contains(out), "{}", draft.text);
        }
        for kept in [
            "# Quiet, please.",
            "# always",
            "accounts.names.tag (",
            "./account.schema.json",
        ] {
            let kept = if format == FileFormat::Jsonc {
                kept.replace("# ", "// ")
            } else {
                kept.to_owned()
            };
            assert!(draft.text.contains(&kept), "{kept}: {}", draft.text);
        }
        assert_eq!(
            settings
                .check_text(draft.of, format, &draft.text)
                .expect("checked"),
            kyubi_settings::text::TextCheck::default()
        );
        let edited = typed(&draft, "Quiet, please.", "Loud, please.");
        let edited = edited.replacen("true", "false", 1);
        settings
            .accept_account_text(ACCT, format, &edited, Some(&draft.text))
            .expect("taken");
        assert_eq!(
            settings.account_values(
                ACCT,
                &[
                    "writing.composer.markdown".to_owned(),
                    "accounts.names.tag".to_owned(),
                    "accounts.names.device".to_owned(),
                ]
            ),
            [Some(json!(false)), Some(json!("ME")), Some(json!("den"))]
        );
        assert!(held(&vault).contains("Loud"));
        assert_eq!(
            settings.draft(&account()).expect("a text").text,
            edited,
            "it comes back as it was typed"
        );
        // From another state than it started from, it is refused.
        assert!(matches!(
            settings.accept_account_text(ACCT, format, &edited, Some(&draft.text)),
            Err(WriteError::Conflict)
        ));
    }
}

/// An account without settings gives an empty text in the format of new
/// files, which can be filled.
#[test]
fn an_empty_text_can_be_filled() {
    let (mut settings, vault) = store(None);
    let draft = settings.draft(&account()).expect("a text");
    assert_eq!(draft.format, FileFormat::Toml);
    settings
        .accept_account_text(ACCT, draft.format, &draft.text, None)
        .expect("nothing to take");
    assert!(vault.read(ACCT) == Held::Missing, "nothing is sealed");
    let text = format!("{}writing.composer.markdown = true\n", draft.text);
    settings
        .accept_account_text(ACCT, draft.format, &text, None)
        .expect("taken");
    assert_eq!(held(&vault), "writing.composer.markdown = true\n");
    assert_eq!(settings.draft(&account()).expect("a text").text, text);
}

/// A mistake is said with its line in the file as it was typed, and nothing
/// is taken; what has no effect is said, and the rest is taken.
#[test]
fn a_mistake_is_said_with_its_line() {
    let (mut settings, vault) = store(None);
    let top = settings.draft(&account()).expect("a text").text;
    let line = top.lines().count() + 1;
    for wrong in [
        "writing.composer.markdown = maybe\n",
        "writing.composer.markdown = 3\n",
        "accounts.names.tag = \"ME\"\n",
        "rooms = {}\n",
        "extends = \"home\"\n",
    ] {
        let text = format!("{top}{wrong}");
        let check = settings
            .check_text(TextOf::Account, FileFormat::Toml, &text)
            .expect("checked");
        assert_eq!(check.mistakes[0].line, line, "{wrong}: {check:?}");
        assert!(
            settings
                .accept_account_text(ACCT, FileFormat::Toml, &text, None)
                .is_err()
        );
    }
    assert!(vault.read(ACCT) == Held::Missing);
    let text = format!("{top}writing.composer.markdown = true\nno.such = 1\n");
    let check = settings
        .check_text(TextOf::Account, FileFormat::Toml, &text)
        .expect("checked");
    assert_eq!(check.mistakes.len(), 0);
    assert_eq!(check.ignored[0].line, line + 1);

    let top = settings.draft(&room(ROOM)).expect("a text");
    let line = top.text.lines().count();
    for wrong in [
        "\"writing.composer.markdown\": 3",
        "\"settings_parent\": \"!x:example.org\"",
        "\"rooms\": {}",
        "\"writing.composer.send_key\": 1",
    ] {
        let text = top.text.replacen("\n}", &format!(",\n{wrong}\n}}"), 1);
        let check = settings
            .check_text(TextOf::Room, FileFormat::Jsonc, &text)
            .expect("checked");
        let found = check.mistakes.first().or(check.ignored.first());
        assert_eq!(found.map(|m| m.line), Some(line), "{wrong}: {check:?}");
        if !check.mistakes.is_empty() {
            settings
                .accept_room_text(ACCT, &room(ROOM), &text, None)
                .expect_err("refused");
        }
    }
    // Text that would close the room's object and open another's.
    let sly = format!("{{}}, \"{OTHER}\": {{}}");
    let check = settings
        .check_text(TextOf::Room, FileFormat::Jsonc, &sly)
        .expect("checked");
    assert_eq!(check.mistakes.len(), 1);
}

/// One room's text comes back as it was typed, comments around its braces
/// included, and touches neither another room nor a space; the pin it has
/// stays, unseen.
#[test]
fn a_rooms_text_is_its_own() {
    let (mut settings, _) = store(None);
    let old = format!(
        "{{\n  \"rooms\": {{\n    \"{ROOM}\": {{\n      // from the app\n      \
         \"writing.composer.markdown\": false,\n      \"settings_parent\": \"{SPACE}\"\n    }},\n    \
         \"{OTHER}\": {{ \"writing.composer.markdown\": true }}\n  }}\n}}\n"
    );
    settings
        .set_rooms(ACCT, RoomsText::Text(old))
        .expect("given");
    let draft = settings.draft(&room(ROOM)).expect("a text");
    assert!(!draft.text.contains("example.org"), "{}", draft.text);
    assert!(
        draft.text.ends_with(
            "{\n  \"$schema\": \"./room.schema.json\",\n  // from the app\n  \
             \"writing.composer.markdown\": false\n}\n"
        ),
        "{}",
        draft.text
    );
    let text = typed(&draft, "{\n", "/* why */ {\n").replace(
        "false\n}\n",
        "true, // since May\n    \"privacy.activity.typing_notices\" : true\n\n}\n// the end",
    );
    take_room(&mut settings, &room(ROOM), &text);
    let again = settings.draft(&room(ROOM)).expect("a text").text;
    assert_eq!(again, format!("{text}\n"), "but for a last line break");
    let held = settings.rooms(ACCT).expect("given");
    assert_eq!(held.read.settings_parents.len(), 1, "the pin stays");
    assert!(held.diagnostics.is_empty(), "{:?}", held.diagnostics);
    assert!(
        settings
            .draft(&room(OTHER))
            .expect("a text")
            .text
            .contains("\"writing.composer.markdown\": true")
    );
    take_room(
        &mut settings,
        &space(),
        "{ \"writing.composer.markdown\": false }",
    );
    assert_eq!(settings.draft(&room(ROOM)).expect("a text").text, again);

    // The app's own change moves nothing else in it.
    let edit = Edit {
        target: room(ROOM),
        condition: None,
        key: "privacy.activity.typing_notices".to_owned(),
        op: EditOp::Set(json!(false)),
    };
    let changed = settings.edit_rooms(ACCT, &[edit]).expect("edited");
    settings
        .set_rooms(ACCT, RoomsText::Text(changed))
        .expect("given");
    assert_eq!(
        settings.draft(&room(ROOM)).expect("a text").text,
        again.replace("typing_notices\" : true", "typing_notices\" : false")
    );

    // A text with nothing in it takes the room away, but for its pin.
    take_room(&mut settings, &space(), "");
    let held = settings.rooms(ACCT).expect("given");
    assert!(!held.text.contains("spaces\": {\n    \"!"), "{}", held.text);
    take_room(&mut settings, &room(ROOM), "{}");
    let held = settings.rooms(ACCT).expect("given");
    assert_eq!(held.read.settings_parents.len(), 1);
}

/// A text saved with a byte-order mark is taken without it, and one that
/// another program changed meanwhile is not written over.
#[test]
fn a_marked_text_is_taken_and_a_late_one_is_not() {
    let marked = "\u{feff}{ \"writing.composer.markdown\": false }";
    let (mut settings, vault) = store(Some((FileFormat::Jsonc, "{}")));
    settings
        .set_rooms(ACCT, RoomsText::Missing)
        .expect("no rooms");
    take_room(&mut settings, &room(ROOM), marked);
    let base = settings.draft(&account()).expect("a text").text;
    settings
        .accept_account_text(ACCT, FileFormat::Jsonc, marked, Some(&base))
        .expect("taken");
    assert_eq!(held(&vault), marked.trim_start_matches('\u{feff}'));

    let base = settings.draft(&account()).expect("a text").text;
    let theirs = SealedText::new(FileFormat::Jsonc, "{ /* theirs */ }");
    vault.put(ACCT, Held::Text(theirs));
    let late = settings.accept_account_text(ACCT, FileFormat::Jsonc, "{}", Some(&base));
    assert!(matches!(late, Err(WriteError::Conflict)));
    assert_eq!(held(&vault), "{ /* theirs */ }");
}

/// The schema beside a text has neither what identifies someone nor other
/// scopes' tables.
#[test]
fn the_schema_beside_a_text_offers_only_what_it_may_hold() {
    let registry = Registry::collect().expect("a registry");
    for of in [TextOf::Account, TextOf::Room, TextOf::Space] {
        let schema = schema_beside(&registry, of).expect("a schema");
        assert!(schema.contains("writing.composer.markdown"));
        for out in [
            "accounts.names",
            "\"names\"",
            "settings_parent",
            "\"rooms\"",
        ] {
            assert!(!schema.contains(out), "{out}");
        }
    }
}

/// One line of a JSONC text a user may have typed.
fn line() -> impl Strategy<Value = String> {
    prop_oneof![
        Just(String::new()),
        "[ \t]{0,6}// ?[a-z{}\",:! ]{0,12}",
        "[ \t]{0,6}/\\* ?[a-z{}\",:/ \n]{0,12}\\*/ ?",
        Just("  \"writing.composer.markdown\" :  false,".to_owned()),
        Just("\t\"[dm]\": { \"privacy.activity.typing_notices\": true /* } */, },".to_owned()),
        Just("      \"no.such\": [1, 2,\n 3],".to_owned()),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    /// Any text that can be taken comes back byte for byte, twice over, and
    /// a change in the app to another room does not touch it.
    #[test]
    fn a_text_comes_back_as_it_was_typed(
        before in proptest::collection::vec(line().prop_filter("no entry", |l| !l.contains('[') && !l.contains(':')), 0..3),
        inside in proptest::collection::vec(line(), 0..6),
        after in proptest::collection::vec(line().prop_filter("no entry", |l| !l.contains('[') && !l.contains(':')), 0..3),
        pinned in any::<bool>(),
    ) {
        let mut text = before.join("\n");
        text.push_str(if before.is_empty() { "{\n" } else { "\n{\n" });
        for line in &inside {
            text.push_str(line);
            text.push('\n');
        }
        text.push_str("}\n");
        for line in &after {
            text.push_str(line);
            text.push('\n');
        }
        let (mut settings, _) = store(None);
        if pinned {
            let old = format!("{{\"rooms\": {{\"{ROOM}\": {{\"settings_parent\": \"{SPACE}\"}}}}}}");
            settings.set_rooms(ACCT, RoomsText::Text(old)).expect("given");
        }
        let check = settings.check_text(TextOf::Room, FileFormat::Jsonc, &text).expect("checked");
        prop_assume!(check.mistakes.is_empty());
        take_room(&mut settings, &room(ROOM), &text);
        let once = settings.draft(&room(ROOM)).expect("a text").text;
        take_room(&mut settings, &room(OTHER), "{ \"writing.composer.markdown\": true }");
        take_room(&mut settings, &room(ROOM), &once);
        let twice = settings.draft(&room(ROOM)).expect("a text").text;
        prop_assert_eq!(&once, &twice);
        let own: Vec<&str> = once.lines().filter(|l| !l.contains("$schema")).collect();
        let own = own.join("\n");
        prop_assert!(own.ends_with(text.trim_end_matches('\n')) || own.trim_end().ends_with(text.trim_end()), "{:?}\n{:?}", once, text);
        let pins = settings.rooms(ACCT).expect("given").read.settings_parents.len();
        prop_assert_eq!(pins, usize::from(pinned));
    }
}
