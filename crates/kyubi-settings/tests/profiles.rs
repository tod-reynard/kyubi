// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A profile's settings folder copied under a new name and deleted, and what
//! other files say of the profile (D243, D244).

use std::fs;
use std::path::{Path, PathBuf};

use kyubi_core::network::EnvFindings;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Options, Settings};
use kyubi_settings::write::WriteError;

fn config(test: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("kyubi-settings-profiles")
        .join(test);
    if dir.exists() {
        fs::remove_dir_all(&dir).expect("the old directory goes");
    }
    fs::create_dir_all(&dir).expect("the directory is made");
    dir
}

fn write(config: &Path, file: &str, text: &str) {
    let path = config.join(file);
    fs::create_dir_all(path.parent().expect("a parent")).expect("directories");
    fs::write(path, text).expect("the file is written");
}

fn text(config: &Path, file: &str) -> String {
    fs::read_to_string(config.join(file)).expect("the file reads")
}

fn load(config: &Path) -> Settings {
    Settings::load(Options {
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
    .expect("the store loads")
}

const WORK: &str =
    "{\n  // mine\n  \"network.require_tor\": true,\n  \"profile.label\": \"Work\"\n}\n";

#[test]
fn a_copy_holds_everything_and_is_read_at_once() {
    let dir = config("copy");
    write(&dir, "profiles/work/settings.jsonc", WORK);
    write(&dir, "profiles/work/notes/deep/a.txt", "kept");
    let mut settings = load(&dir);
    settings.copy_profile("work", "clients").expect("copied");
    for name in ["work", "clients"] {
        assert_eq!(text(&dir, &format!("profiles/{name}/settings.jsonc")), WORK);
        assert_eq!(
            text(&dir, &format!("profiles/{name}/notes/deep/a.txt")),
            "kept"
        );
        assert_eq!(settings.profile_label(name), Some("Work"));
    }
    assert_eq!(settings.profiles(), ["default", "clients", "work"]);
    // Nothing of the making is left beside them.
    assert_eq!(settings.profile_entries().len(), 2);
    settings.delete_profile("work").expect("deleted");
    assert_eq!(settings.profiles(), ["default", "clients"]);
    assert!(!dir.join("profiles/work").exists());
    // Another start sees the same.
    assert_eq!(load(&dir).profile_label("clients"), Some("Work"));
}

#[test]
fn a_copy_never_goes_over_what_is_there() {
    let dir = config("taken");
    write(&dir, "profiles/work/settings.jsonc", WORK);
    write(&dir, "profiles/clients/settings.jsonc", "{}\n");
    let mut settings = load(&dir);
    let refused = settings.copy_profile("work", "clients");
    assert!(matches!(refused, Err(WriteError::Io { .. })), "{refused:?}");
    assert_eq!(text(&dir, "profiles/clients/settings.jsonc"), "{}\n");
}

#[test]
fn a_copy_that_a_crash_cut_short_is_begun_again() {
    let dir = config("crash");
    write(&dir, "profiles/work/settings.jsonc", WORK);
    write(&dir, "profiles/.clients.new/other", "half");
    let mut settings = load(&dir);
    assert_eq!(settings.profiles(), ["default", "work"]);
    settings.copy_profile("work", "clients").expect("copied");
    assert!(!dir.join("profiles/clients/other").exists());
    assert_eq!(settings.profile_entries().len(), 2);
}

#[test]
fn a_profile_with_no_folder_has_nothing_to_copy_or_delete() {
    let dir = config("none");
    let mut settings = load(&dir);
    settings.copy_profile("work", "clients").expect("nothing");
    settings.delete_profile("work").expect("nothing");
    assert_eq!(settings.profiles(), ["default"]);
}

#[test]
fn only_a_profiles_own_folder_is_ever_named() {
    let dir = config("names");
    write(&dir, "keep/settings.jsonc", WORK);
    write(&dir, "profiles/default/settings.jsonc", "{}\n");
    let mut settings = load(&dir);
    for name in ["../keep", "..", "", ".", "Work", "a/b", "default"] {
        let refused = settings.delete_profile(name);
        assert!(matches!(refused, Err(WriteError::InvalidTarget)), "{name}");
    }
    for (from, to) in [("../keep", "clients"), ("default", "../other")] {
        let refused = settings.copy_profile(from, to);
        assert!(matches!(refused, Err(WriteError::InvalidTarget)), "{from}");
    }
    assert!(dir.join("keep/settings.jsonc").exists());
    assert!(dir.join("profiles/default/settings.jsonc").exists());
}

#[cfg(unix)]
#[test]
fn a_folder_that_is_a_link_becomes_a_link_and_loses_only_the_link() {
    use std::os::unix::fs::symlink;
    let dir = config("link");
    write(&dir, "dotfiles/work/settings.jsonc", WORK);
    fs::create_dir_all(dir.join("profiles")).expect("made");
    symlink("../dotfiles/work", dir.join("profiles/work")).expect("linked");
    let mut settings = load(&dir);
    settings.copy_profile("work", "clients").expect("copied");
    assert_eq!(
        fs::read_link(dir.join("profiles/clients")).expect("a link"),
        Path::new("../dotfiles/work")
    );
    settings.delete_profile("work").expect("deleted");
    assert_eq!(settings.profile_label("clients"), Some("Work"));
    settings.delete_profile("clients").expect("deleted");
    assert_eq!(text(&dir, "dotfiles/work/settings.jsonc"), WORK);
    assert_eq!(settings.profiles(), ["default"]);
}

#[cfg(unix)]
#[test]
fn links_in_a_folder_are_copied_as_links() {
    use std::os::unix::fs::symlink;
    let dir = config("inner-link");
    write(&dir, "shared.jsonc", WORK);
    fs::create_dir_all(dir.join("profiles/work")).expect("made");
    symlink(
        "../../shared.jsonc",
        dir.join("profiles/work/settings.jsonc"),
    )
    .expect("linked");
    let mut settings = load(&dir);
    settings.copy_profile("work", "clients").expect("copied");
    settings.delete_profile("work").expect("deleted");
    assert_eq!(settings.profile_label("clients"), Some("Work"));
    assert_eq!(text(&dir, "shared.jsonc"), WORK);
}

#[test]
fn what_is_built_on_a_profile_follows_its_name_in_every_format() {
    let files = [
        (
            "jsonc",
            "{\n  // base\n  \"extends\": \"work\", // here\n  \"appearance.mode\": \"dark\",\n}\n",
        ),
        (
            "toml",
            "# base\nextends = 'work' # here\n\n[appearance]\nmode = \"dark\"\n",
        ),
        (
            "yaml",
            "# base\nextends: work # here\nappearance:\n  mode: dark\n",
        ),
        ("yaml", "extends: 'work'\nappearance.mode: dark\n"),
    ];
    for (n, (ext, before)) in files.into_iter().enumerate() {
        let dir = config(&format!("extends-{n}"));
        write(&dir, "profiles/work/settings.jsonc", WORK);
        let file = format!("profiles/late/settings.{ext}");
        write(&dir, &file, before);
        let mut settings = load(&dir);
        assert_eq!(settings.built_on("work"), ["late"], "{before}");
        assert!(settings.is_base("work") && !settings.is_base("late"));
        settings.copy_profile("work", "clients").expect("copied");
        settings
            .change_base("late", "work", "clients")
            .expect("changed");
        let quoted = before
            .replace("\"work\"", "\"clients\"")
            .replace("'work'", "\"clients\"")
            .replace(": work", ": \"clients\"");
        assert_eq!(text(&dir, &file), quoted);
        assert_eq!(settings.profile_chain("late"), ["clients", "late"]);
        assert!(!settings.is_base("work"));
        // Asked again, it does not say so any more.
        let again = settings.change_base("late", "work", "clients");
        assert!(matches!(again, Err(WriteError::Conflict)), "{again:?}");
    }
}

#[test]
fn a_file_that_cannot_be_read_may_be_built_on_any_profile() {
    let dir = config("unread");
    write(&dir, "profiles/work/settings.jsonc", WORK);
    write(&dir, "profiles/late/settings.jsonc", "{ \"extends\": ");
    write(&dir, "profiles/odd/settings.jsonc", "{ \"extends\": 7 }");
    let settings = load(&dir);
    assert!(settings.is_base("work"));
    assert_eq!(settings.built_on("work"), Vec::<String>::new());
}

#[test]
fn the_profile_kyubi_starts_with_follows_the_name_or_is_forgotten() {
    let dir = config("start");
    write(
        &dir,
        "settings.toml",
        "# first\n[application]\nstart_profile = \"work\"\n\n[\"[os:linux]\".application]\nstart_profile = \"ask\"\n",
    );
    write(
        &dir,
        "policy.jsonc",
        "{ \"application.start_profile\": \"work\" }\n",
    );
    let mut settings = load(&dir);
    settings
        .change_start("late", Some("clients"))
        .expect("nothing says late");
    assert!(text(&dir, "settings.toml").contains("\"work\""));
    settings
        .change_start("work", Some("clients"))
        .expect("changed");
    let now = text(&dir, "settings.toml");
    assert!(now.starts_with("# first\n"), "{now}");
    assert!(now.contains("start_profile = \"clients\""), "{now}");
    assert!(now.contains("start_profile = \"ask\""), "{now}");
    assert!(text(&dir, "policy.jsonc").contains("\"clients\""));
    settings.change_start("clients", None).expect("changed");
    assert!(!text(&dir, "settings.toml").contains("clients"));
    assert!(!text(&dir, "policy.jsonc").contains("clients"));
}
