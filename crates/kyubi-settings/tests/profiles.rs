// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A profile's settings folder copied under a new name and deleted, and what
//! other files say of the profile (D243, D244).

use std::fs;
use std::path::{Path, PathBuf};

use kyubi_core::network::EnvFindings;
use kyubi_core::settings::System;
use kyubi_settings::groups::Timing;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{Context, Options, Settings};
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
    load_with(config, None)
}

fn load_with(config: &Path, machine_policy: Option<PathBuf>) -> Settings {
    Settings::load(Options {
        config: config.to_owned(),
        machine_policy,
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
    "{\n  // mine\n  \"network.tor.required\": true,\n  \"general.profile.label\": \"Work\"\n}\n";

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
            "{\n  // base\n  \"extends\": \"work\", // here\n  \"appearance.colours.mode\": \"dark\",\n}\n",
        ),
        (
            "toml",
            "# base\nextends = 'work' # here\n\n[appearance.colours]\nmode = \"dark\"\n",
        ),
        (
            "yaml",
            "# base\nextends: work # here\nappearance:\n  mode: dark\n",
        ),
        ("yaml", "extends: 'work'\nappearance.colours.mode: dark\n"),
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

/// Kyubi reads the files when it starts, and what was written in one since
/// then counts as well as what it read.
#[test]
fn what_a_file_says_since_the_start_counts_too() {
    let dir = config("edited");
    write(&dir, "profiles/work/settings.jsonc", WORK);
    write(&dir, "profiles/late/settings.jsonc", "{}");
    let mut settings = load(&dir);
    assert!(!settings.is_base("work"));
    let on_work = "{ \"extends\": \"work\" }";
    for file in ["late", "new"] {
        write(&dir, &format!("profiles/{file}/settings.jsonc"), on_work);
    }
    assert!(settings.is_base("work"));
    assert_eq!(settings.built_on("work"), ["late", "new"]);
    settings.copy_profile("work", "clients").expect("copied");
    for file in ["late", "new"] {
        settings
            .change_base(file, "work", "clients")
            .expect("changed");
    }
    assert!(!settings.is_base("work"));

    let mut settings = load(&dir);
    write(&dir, "profiles/late/settings.jsonc", "{}");
    settings
        .change_base("new", "clients", "late")
        .expect("changed");
    assert!(
        settings.is_base("clients"),
        "it is used until the next start"
    );
}

/// A copy that cannot be read is not left behind, and nobody may look into
/// one who could not look into the folder.
#[cfg(unix)]
#[test]
fn a_copy_is_closed_as_the_folder_is_and_goes_if_it_cannot_be_read() {
    use std::os::unix::fs::{PermissionsExt as _, symlink};
    let dir = config("closed");
    write(&dir, "profiles/work/settings.jsonc", WORK);
    let folder = dir.join("profiles/work");
    fs::set_permissions(&folder, fs::Permissions::from_mode(0o700)).expect("closed");
    let mut settings = load(&dir);
    settings.copy_profile("work", "clients").expect("copied");
    let copy = fs::metadata(dir.join("profiles/clients")).expect("the copy");
    assert_eq!(copy.permissions().mode() & 0o777, 0o700);

    let file = folder.join("settings.jsonc");
    fs::remove_file(&file).expect("deleted");
    symlink("settings.jsonc", &file).expect("a link to itself");
    if settings.copy_profile("work", "studio").is_err() {
        assert!(!dir.join("profiles/studio").exists());
        assert_eq!(settings.profiles(), ["default", "clients", "work"]);
    } else {
        panic!("such a file was read");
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
        "# first\n[general.start]\nprofile = \"work\"\n\n[\"[os=linux]\".general.start]\nprofile = \"ask\"\n",
    );
    write(
        &dir,
        "policy.jsonc",
        "{ \"general.start.profile\": \"work\" }\n",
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
    assert!(now.contains("profile = \"clients\""), "{now}");
    assert!(now.contains("profile = \"ask\""), "{now}");
    assert!(text(&dir, "policy.jsonc").contains("\"clients\""));
    settings.change_start("clients", None).expect("changed");
    assert!(!text(&dir, "settings.toml").contains("clients"));
    assert!(!text(&dir, "policy.jsonc").contains("clients"));
}

/// Each section that names a profile is changed where it stands, the plain
/// one too where a block for this system sets the setting beside it.
#[test]
fn a_block_for_this_system_and_the_plain_values_are_each_changed() {
    let dir = config("system");
    let both = |start: &str, plain: &str, block: &str| {
        format!(
            "[general.start]\nprofile = {start}\n\n[privacy.timing]\napart = {plain}\n\n\
             [\"[os=linux]\".general.start]\nprofile = {start}\n\n\
             [\"[os=linux]\".privacy.timing]\napart = {block}\n"
        )
    };
    let old = both(
        "\"work\"",
        "[[\"work\", \"home\"]]",
        "[[\"work\", \"side\"]]",
    );
    write(&dir, "settings.toml", &old);
    let mut settings = load(&dir);
    settings.set_system(System::Linux);
    settings.join_apart("work", "clients").expect("joins");
    settings
        .change_start("work", Some("clients"))
        .expect("changed");
    settings.leave_apart("work").expect("leaves");
    let new = both(
        "\"clients\"",
        "[[\"clients\", \"home\"]]",
        "[[\"clients\", \"side\"]]",
    );
    assert_eq!(text(&dir, "settings.toml"), new);
}

/// In the groups of profiles that never run together a new name is put
/// beside the old one, and either goes without the other; a group that has
/// nobody left to keep apart goes too. A policy of the machine that names the
/// profile refuses a new name, since Kyubi does not write it.
#[test]
fn the_groups_that_never_run_together_follow_a_name() {
    let dir = config("apart");
    write(
        &dir,
        "settings.toml",
        "# first\n[privacy.timing]\napart = [[\"work\", \"home\"], [\"home\", \"side\"]]\n",
    );
    let groups = |settings: &Settings| {
        let scope = Context::Window { profile: "default" };
        let stack = settings.stack(&scope).expect("resolves");
        stack.group::<Timing>().expect("reads").apart
    };
    let mut settings = load(&dir);
    settings.join_apart("late", "x").expect("nothing says late");
    settings.join_apart("work", "clients").expect("changed");
    settings.join_apart("work", "clients").expect("is there");
    assert_eq!(
        groups(&settings),
        [vec!["work", "clients", "home"], vec!["home", "side"]]
    );
    settings.leave_apart("work").expect("changed");
    assert_eq!(groups(&settings), [["clients", "home"], ["home", "side"]]);
    assert!(text(&dir, "settings.toml").starts_with("# first\n"));
    settings.leave_apart("side").expect("changed");
    assert_eq!(groups(&load(&dir)), [["clients", "home"]]);

    write(
        &dir,
        "machine/policy.toml",
        "[privacy.timing]\napart = [[\"clients\", \"home\"]]\n",
    );
    let mut settings = load_with(&dir, Some(dir.join("machine")));
    let refused = settings.join_apart("clients", "studio");
    assert!(matches!(refused, Err(WriteError::NotWritable)));
    assert!(!text(&dir, "settings.toml").contains("studio"));
    settings
        .leave_apart("clients")
        .expect("the rest is changed");
    assert!(!text(&dir, "settings.toml").contains("clients"));
}
