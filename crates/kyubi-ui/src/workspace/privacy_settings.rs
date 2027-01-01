// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Which settings are less safe than their defaults, for the privacy
//! dashboard, and putting a default back
//! ([D592](../../../../docs/architecture.md#decision-records)).
//!
//! Every setting with a safety order that is about privacy, security or the
//! network is read from the store as it resolves for each account outside
//! any room, and the values that rooms and spaces set of their own are
//! counted. What counts as less safe, and which files a default is put back
//! in, are the core's to say (`is_looser`, `undo`).

use kyubi_core::privacy_audit::{OwnValue, Places, SettingAt, is_looser, undo};
use kyubi_core::settings::{SafeOrder, Value as CoreValue};
use kyubi_matrix::account::room_settings::OwnPlace;
use kyubi_settings::convert;
use kyubi_settings::edit::EditOp;
use kyubi_settings::read::Table;
use kyubi_settings::store::{Context, FileId, Inspection, Origin, Place, Role, Settings};
use kyubi_settings::write::{Edit, Target};
use kyubi_settings::{MergeKind, Scope, SettingMeta, Tag};

/// The setting that the dashboard lists as a finding of its own: that the
/// key pool is on is its default (D46).
pub(super) const POOL: &str = "security.key_pool.enabled";

/// The setting that says an account is only to be seen through a VPN (D982).
pub(super) const EXPECTS_VPN: &str = "network.connections.expect_vpn";

/// The setting beside which the passphrase is set and taken away (D985).
pub(super) const KEY_STORAGE: &str = "security.lock.key_storage";

/// One setting, as the accounts have it.
pub(super) struct Posture {
    pub(super) meta: &'static SettingMeta,
    /// For each account, in the order asked.
    pub(super) at: Vec<SettingAt>,
    /// The rooms and spaces of each account that set a less safe value of
    /// their own which can be taken away: no condition block's, and none in
    /// a plain table of the account's file.
    pub(super) rooms: Vec<Vec<OwnPlace>>,
}

/// What [`read`] found.
#[derive(Default)]
pub(super) struct Postures {
    /// The settings compared.
    pub(super) settings: Vec<Posture>,
    /// For each account, whether the key pool is on.
    pub(super) pool: Vec<bool>,
    /// For each account, whether it is only to be seen through a VPN.
    pub(super) expects_vpn: Vec<bool>,
    /// How many accounts have settings that could not be read.
    pub(super) unread: usize,
}

/// A setting's safety order and default in the core's types; none for a
/// setting that has no order.
fn ordered(meta: &'static SettingMeta) -> Option<(SafeOrder, CoreValue)> {
    let core = convert::meta(meta).ok()?;
    Some((core.order?, core.default))
}

/// Whether `value` is less safe than the setting's default. One that is not
/// of the setting's kind counts as less safe.
fn looser_than(
    meta: &'static SettingMeta,
    order: SafeOrder,
    default: &CoreValue,
    value: &serde_json::Value,
) -> bool {
    convert::to_core(meta, value).map_or(true, |value| is_looser(order, &value, default))
}

/// Whether the setting is one the dashboard compares.
fn compared(meta: &SettingMeta) -> bool {
    meta.key != POOL
        && [Tag::Privacy, Tag::Security, Tag::Network]
            .iter()
            .any(|tag| meta.has_tag(*tag))
}

/// The context of an account outside any room.
const fn account(acct: &str) -> Context<'_> {
    Context::Account {
        account: acct,
        place: Place::Account,
    }
}

/// Compares the settings of the accounts `accts` with their defaults.
pub(super) fn read(settings: &Settings, accts: &[String]) -> Postures {
    let stacks: Vec<_> = accts
        .iter()
        .map(|acct| settings.stack(&account(acct)).ok())
        .collect();
    let on = |key: &str| -> Vec<bool> {
        let each = stacks.iter();
        each.map(|stack| {
            let resolved = stack.as_ref().and_then(|stack| stack.get(key).ok());
            resolved.is_some_and(|r| r.value.as_bool() == Some(true))
        })
        .collect()
    };
    let mut found = Vec::new();
    for meta in settings.registry().settings().filter(|m| compared(m)) {
        let Some((order, default)) = ordered(meta) else {
            continue;
        };
        let looser = |value: &serde_json::Value| looser_than(meta, order, &default, value);
        let mut at = Vec::new();
        let mut rooms = Vec::new();
        for (acct, stack) in accts.iter().zip(&stacks) {
            let resolved = stack.as_ref().and_then(|stack| stack.get(meta.key).ok());
            let (count, own) = in_rooms(settings, acct, meta, &looser);
            at.push(SettingAt {
                // A value that can't be told counts as less safe, and an
                // account without any settings is told of on its own.
                looser: stack.is_some() && resolved.is_none_or(|r| looser(&r.value)),
                rooms: count,
            });
            rooms.push(own);
        }
        found.push(Posture { meta, at, rooms });
    }
    Postures {
        settings: found,
        pool: on(POOL),
        expects_vpn: on(EXPECTS_VPN),
        unread: stacks.iter().filter(|stack| stack.is_none()).count(),
    }
}

/// How many rooms and spaces of `acct` set a value of `meta` that `looser`
/// says is less safe, and those of them where all such values can be taken
/// away.
fn in_rooms(
    settings: &Settings,
    acct: &str,
    meta: &SettingMeta,
    looser: &impl Fn(&serde_json::Value) -> bool,
) -> (u32, Vec<OwnPlace>) {
    // A value that may only tighten does nothing where it is less safe.
    if meta.merge == MergeKind::TightenOnly {
        return (0, Vec::new());
    }
    let sealed = settings.rooms(acct).map(|file| (file, true));
    let plain = settings
        .file(&FileId::Account(acct.to_owned()))
        .map(|file| (file, false));
    let mut places: Vec<&Table> = Vec::new();
    let mut held: Vec<&Table> = Vec::new();
    let mut own: Vec<(&Table, OwnPlace)> = Vec::new();
    for (file, sealed) in sealed.into_iter().chain(plain) {
        for (section, values) in &file.read.sections {
            let (id, space) = match &section.table {
                Table::Top => continue,
                Table::Room(id) => (id, false),
                Table::Space(id) => (id, true),
            };
            if !values.get(meta.key).is_some_and(looser) {
                continue;
            }
            if !places.contains(&&section.table) {
                places.push(&section.table);
            }
            if sealed && section.condition.is_none() {
                let id = id.clone();
                own.push((&section.table, OwnPlace { id, space }));
            } else {
                held.push(&section.table);
            }
        }
    }
    // A room that keeps another such value is not reset by taking one out.
    own.retain(|(table, _)| !held.contains(table));
    let count = u32::try_from(places.len()).unwrap_or(u32::MAX);
    (count, own.into_iter().map(|(_, place)| place).collect())
}

/// What each place says of a setting, and whether that is less safe than
/// the default, for the core's `undo`.
fn places(
    seen: &Inspection,
    own_profile: &str,
    looser: &impl Fn(&serde_json::Value) -> bool,
) -> Places {
    let mut places = Places::default();
    for layer in &seen.layers {
        // A condition's value does not hold outside rooms.
        let Some(value) = layer.value.as_ref().filter(|_| layer.conditions.is_empty()) else {
            continue;
        };
        let says = Some(looser(value));
        match &layer.origin {
            Origin::Application => places.application = says,
            Origin::Profile(name) if name == own_profile => places.profile = says,
            // The layers stand in the order they apply, so the last base is
            // the nearest one.
            Origin::Profile(_) | Origin::LostBase => places.base = says,
            Origin::Account(_) => places.account = says,
            Origin::Session => places.session = says,
            Origin::CommandLine => places.command_line = says,
            Origin::UserPolicy | Origin::MachinePolicy | Origin::Derived => {
                // Several policies may hold it: the loosest counts.
                places.policy = Some(looser(value) || places.policy == Some(true));
            }
            Origin::Space(_) | Origin::Room(_) => {}
        }
    }
    places
}

/// Puts the default of the setting `key` back for the accounts `accts` of
/// `profile`: the core says in which files. Answers what still holds a less
/// safe value, if something does, in words that follow "held by".
///
/// # Errors
///
/// Why a file could not be written, or that there is no such setting.
pub(super) fn restore(
    settings: &mut Settings,
    profile: &str,
    accts: &[String],
    key: &str,
) -> Result<Option<&'static str>, String> {
    let meta = settings.registry().get(key).ok_or("no such setting")?;
    let (order, default) = ordered(meta).ok_or("the setting has no safe order")?;
    let looser = |value: &serde_json::Value| looser_than(meta, order, &default, value);
    let mut own = OwnValue::Keep;
    let mut edits = Vec::new();
    for acct in accts {
        let seen = settings
            .stack(&account(acct))
            .and_then(|stack| stack.inspect(key))
            .map_err(|e| e.to_string())?;
        let undoing = undo(
            places(&seen, profile, &looser),
            meta.max_scope != Scope::Application,
        );
        if undoing.profile != OwnValue::Keep {
            own = undoing.profile;
        }
        if undoing.account {
            edits.push((Target::Account(acct.clone()), EditOp::Remove));
        }
    }
    let profile_edit = match own {
        OwnValue::Keep => None,
        OwnValue::Remove => Some(EditOp::Remove),
        OwnValue::SetDefault => Some(EditOp::Set(
            (meta.default_value)().map_err(|e| e.to_string())?,
        )),
    };
    // The profile's first: where the second write fails, what is left is one
    // account's own value.
    let profile_edit = profile_edit.map(|op| (Target::Profile(profile.to_owned()), op));
    for (target, op) in profile_edit.into_iter().chain(edits) {
        let edit = Edit {
            target,
            condition: None,
            key: key.to_owned(),
            op,
        };
        settings.write(&edit).map_err(|e| e.to_string())?;
    }
    Ok(accts.iter().find_map(|acct| {
        let stack = settings.stack(&account(acct)).ok()?;
        let seen = stack.inspect(key).ok()?;
        looser(&seen.value).then(|| holder(&seen))
    }))
}

/// What holds a value, in words.
fn holder(seen: &Inspection) -> &'static str {
    let winner = seen.layers.iter().find(|layer| layer.role == Role::Winner);
    match winner.map(|layer| &layer.origin) {
        Some(Origin::Session) => "this session",
        Some(Origin::CommandLine) => "the command line",
        Some(Origin::UserPolicy | Origin::MachinePolicy | Origin::Derived) => "a policy",
        Some(Origin::Application) => "the application's settings, which every profile uses",
        _ => "another settings file",
    }
}

#[cfg(test)]
mod tests {
    //! Where a default is put back, and which rooms can be reset (D592),
    //! over real settings files.

    use kyubi_core::egress::NetworkPolicy;
    use kyubi_settings::rooms::RoomsText;
    use kyubi_settings::store::{AccountInfo, Settings};

    use super::super::stage_tests::Config;
    use super::{Posture, Postures, read, restore};

    const KEY: &str = "privacy.activity.typing_notices";
    const LOOSE: &str = r#"{ "privacy.activity.typing_notices": true }"#;
    const ACCTS: [&str; 2] = [
        "acct-00000000-0000-4000-8000-000000000001",
        "acct-00000000-0000-4000-8000-000000000002",
    ];

    /// The settings of `files`, with two accounts in the profile `default`.
    fn settings(files: &[(&str, &str)]) -> (Config, Settings, Vec<String>) {
        let config = Config::new(&[("default", "{}")]);
        for (file, text) in files {
            config.write(file, text);
        }
        let mut settings = config.load();
        for acct in ACCTS {
            let info = AccountInfo {
                profile: "default".to_owned(),
                network: NetworkPolicy::Direct,
            };
            settings.set_account(acct, info);
        }
        (config, settings, ACCTS.map(str::to_owned).to_vec())
    }

    fn receipts(found: &Postures) -> &Posture {
        let mut all = found.settings.iter();
        all.find(|posture| posture.meta.key == KEY)
            .expect("compared")
    }

    fn loose(settings: &Settings, accts: &[String]) -> Vec<bool> {
        let found = read(settings, accts);
        receipts(&found).at.iter().map(|at| at.looser).collect()
    }

    #[test]
    fn the_applications_file_is_left_as_it_is() {
        let (config, mut settings, accts) = settings(&[("settings.jsonc", LOOSE)]);
        assert_eq!(loose(&settings, &accts), [true, true]);
        assert_eq!(restore(&mut settings, "default", &accts, KEY), Ok(None));
        assert_eq!(loose(&settings, &accts), [false, false]);
        assert_eq!(config.read("settings.jsonc"), LOOSE);
        let own = config.read("profiles/default/settings.jsonc");
        assert!(own.contains("privacy.activity.typing_notices"), "{own}");
    }

    #[test]
    fn an_accounts_own_value_is_taken_out_and_the_others_stay() {
        let own = format!("accounts/{}/settings.jsonc", ACCTS[1]);
        let (config, mut settings, accts) = settings(&[(&own, LOOSE)]);
        assert_eq!(loose(&settings, &accts), [false, true]);
        assert_eq!(restore(&mut settings, "default", &accts, KEY), Ok(None));
        assert_eq!(loose(&settings, &accts), [false, false]);
        assert!(!config.read(&own).contains(KEY));
        assert!(!config.read("profiles/default/settings.jsonc").contains(KEY));
    }

    #[test]
    fn a_room_that_keeps_another_value_is_not_reset() {
        let plain =
            r#"{ "rooms": { "!b:example.org": { "privacy.activity.typing_notices": true } } }"#;
        let own = format!("accounts/{}/settings.jsonc", ACCTS[0]);
        let (_config, mut settings, accts) = settings(&[(&own, plain)]);
        let sealed = r#"{ "rooms": {
            "!a:example.org": { "privacy.activity.typing_notices": true },
            "!b:example.org": { "privacy.activity.typing_notices": true }
        } }"#;
        let text = RoomsText::Text(sealed.to_owned());
        settings.set_rooms(&accts[0], text).expect("taken");
        let found = read(&settings, &accts);
        let posture = receipts(&found);
        assert_eq!(posture.at[0].rooms, 2);
        let own: Vec<_> = posture.rooms[0].iter().map(|own| own.id.as_str()).collect();
        assert_eq!(own, ["!a:example.org"]);
    }

    #[test]
    fn an_account_without_settings_is_told_of_and_accused_of_nothing() {
        let (_config, settings, mut accts) = settings(&[("settings.jsonc", LOOSE)]);
        accts.push("acct-00000000-0000-4000-8000-000000000003".to_owned());
        let found = read(&settings, &accts);
        assert_eq!(found.unread, 1);
        assert_eq!(loose(&settings, &accts), [true, true, false]);
    }
}
