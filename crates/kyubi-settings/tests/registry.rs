// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The registry as `inventory` collects it in a linked test binary, and the
//! metadata rules of configuration.md that the derive cannot check from the
//! attributes alone.

use kyubi_settings::groups::{Timeline, Window};
use kyubi_settings::{
    MergeKind, Registry, SafeOrderDecl, Scope, Setting, SettingMeta, Storage, SyncMode, Tag,
};
use schemars::generate::SchemaSettings;
use serde_json::{Value, json};

fn registry() -> Registry {
    Registry::collect().expect("the registered groups should form a registry")
}

fn value_schema(meta: &SettingMeta) -> Value {
    let mut generator = SchemaSettings::draft2020_12()
        .with(|s| s.inline_subschemas = true)
        .into_generator();
    (meta.schema)(&mut generator).to_value()
}

#[test]
fn inventory_collects_every_first_setting() {
    let keys: Vec<&str> = registry().settings().map(|m| m.key).collect();
    for key in [
        "log.filter",
        "appearance.mode",
        "keymap.preset",
        "keyboard.hint_alphabet",
        "accounts.marker_color",
        "accounts.marker_tag",
        "window.default_profile",
        "composer.confirm_send",
        "composer.send_key",
        "composer.spellcheck.languages",
        "timeline.show_membership_events",
        "timeline.event_visibility",
        "timeline.unsupported_events",
        "privacy.receipts.public",
        "privacy.attachments.unstrippable",
        "privacy.screen_capture.exclude",
        "privacy.clipboard.secret_clear_secs",
        "privacy.clipboard.mark_messages",
        "privacy.timing.startup_delay_max_secs",
        "privacy.typing.send",
        "encryption.backup_download",
        "encryption.receive_from",
        "key_pool.enabled",
        "network.require_tor",
        "network.direct.ipv4_only",
        "network.tor.detect_environment",
        "notifications.enabled",
        "notifications.content",
        "notifications.images",
        "notifications.show_account",
        "notifications.from_own_accounts",
        "notifications.muted",
    ] {
        assert!(keys.contains(&key), "{key} is not registered");
    }
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    assert_eq!(keys, sorted, "the registry lists settings by key");
}

#[test]
fn defaults_are_the_documented_ones() {
    let defaults = registry()
        .defaults()
        .expect("every default should serialize");
    let expect = [
        ("log.filter", json!("warn,kyubi=info")),
        ("appearance.mode", json!("system")),
        ("keymap.preset", json!("vim-like")),
        ("keyboard.hint_alphabet", json!("asdfghjkl")),
        ("accounts.marker_color", json!("auto")),
        ("accounts.marker_tag", json!("")),
        ("window.default_profile", json!("default")),
        ("composer.confirm_send", json!("never")),
        ("composer.send_key", json!("enter")),
        ("composer.spellcheck.languages", json!([])),
        ("timeline.show_membership_events", json!(true)),
        ("timeline.event_visibility", json!({})),
        ("timeline.unsupported_events", json!("show")),
        ("privacy.receipts.public", json!(false)),
        ("privacy.attachments.unstrippable", json!("ask")),
        ("privacy.screen_capture.exclude", json!(cfg!(windows))),
        ("privacy.clipboard.secret_clear_secs", json!(45)),
        ("privacy.clipboard.mark_messages", json!(false)),
        ("privacy.timing.startup_delay_max_secs", json!(30)),
        ("privacy.typing.send", json!(false)),
        ("encryption.backup_download", json!("once")),
        ("encryption.receive_from", json!("cross-signed-or-legacy")),
        ("key_pool.enabled", json!(true)),
        ("network.require_tor", json!(false)),
        ("network.direct.ipv4_only", json!(false)),
        ("network.tor.detect_environment", json!(true)),
        ("notifications.enabled", json!(true)),
        ("notifications.content", json!("generic")),
        ("notifications.images", json!(false)),
        ("notifications.show_account", json!(true)),
        ("notifications.from_own_accounts", json!(false)),
        ("notifications.muted", json!(false)),
    ];
    for (key, value) in expect {
        assert_eq!(defaults.get(key), Some(&value), "default of {key}");
    }
}

#[test]
fn documented_scopes_and_merge_kinds() {
    let reg = registry();
    let meta = |k: &str| reg.get(k).expect("registered");
    for key in [
        "log.filter",
        "appearance.mode",
        "keymap.preset",
        "window.default_profile",
        "network.require_tor",
        "network.direct.ipv4_only",
        "network.tor.detect_environment",
        "privacy.timing.startup_delay_max_secs",
        "privacy.clipboard.secret_clear_secs",
    ] {
        assert_eq!(meta(key).max_scope, Scope::Application, "{key}");
    }
    // privacy-and-security.md, Clipboard: marking is the safe end of
    // `mark_messages`, which a room may set.
    assert_eq!(
        meta("privacy.clipboard.mark_messages").max_scope,
        Scope::Room
    );
    assert_eq!(
        meta("privacy.clipboard.mark_messages").merge,
        MergeKind::Replace
    );
    assert!(matches!(
        meta("privacy.clipboard.mark_messages").safe_order,
        Some(SafeOrderDecl::Bool { safe: true })
    ));
    assert_eq!(
        meta("privacy.clipboard.secret_clear_secs").merge,
        MergeKind::Replace
    );
    assert_eq!(meta("accounts.marker_color").max_scope, Scope::Account);
    assert_eq!(meta("accounts.marker_tag").max_scope, Scope::Account);
    assert_eq!(meta("encryption.backup_download").max_scope, Scope::Account);
    // accounts-and-crypto.md, MSC4153: account scope, tighten-only, the
    // values in their safety order.
    assert_eq!(meta("encryption.receive_from").max_scope, Scope::Account);
    assert_eq!(
        meta("encryption.receive_from").merge,
        MergeKind::TightenOnly
    );
    let Some(SafeOrderDecl::Variants(order)) = meta("encryption.receive_from").safe_order else {
        panic!("encryption.receive_from is ordered by its variants");
    };
    assert_eq!(
        order().expect("variants serialize"),
        [
            json!("cross-signed"),
            json!("cross-signed-or-legacy"),
            json!("any-device")
        ]
    );
    assert_eq!(meta("key_pool.enabled").max_scope, Scope::Profile);
    assert_eq!(meta("composer.send_key").max_scope, Scope::Room);
    assert_eq!(meta("timeline.unsupported_events").max_scope, Scope::Room);
    assert_eq!(meta("privacy.typing.send").max_scope, Scope::Room);
    assert_eq!(meta("composer.confirm_send").max_scope, Scope::Room);
    // configuration.md's notification rows: room scope but for the label.
    assert_eq!(meta("notifications.content").max_scope, Scope::Room);
    assert_eq!(meta("notifications.images").max_scope, Scope::Room);
    assert_eq!(
        meta("notifications.from_own_accounts").max_scope,
        Scope::Room
    );
    assert_eq!(meta("notifications.show_account").max_scope, Scope::Account);
    // D66: an account's mute is set at account scope.
    assert_eq!(meta("notifications.muted").max_scope, Scope::Account);
    assert_eq!(meta("composer.confirm_send").merge, MergeKind::Replace);
    assert_eq!(meta("privacy.typing.send").merge, MergeKind::Replace);
    assert_eq!(
        meta("timeline.unsupported_events").merge,
        MergeKind::Replace
    );
    assert_eq!(
        meta("privacy.screen_capture.exclude").max_scope,
        Scope::Profile
    );
    assert_eq!(
        meta("composer.spellcheck.languages").merge,
        MergeKind::Union
    );
    assert_eq!(
        meta("timeline.event_visibility").merge,
        MergeKind::DeepMerge
    );
    assert_eq!(
        meta("privacy.attachments.unstrippable").merge,
        MergeKind::TightenOnly
    );
    assert_eq!(meta("network.require_tor").merge, MergeKind::TightenOnly);
    assert_eq!(
        meta("privacy.timing.startup_delay_max_secs").merge,
        MergeKind::Replace
    );
    // `grants.share_with` is the test binary's own (tests/resolve.rs), with
    // the metadata of the withdrawn `key_share.share_with` (D46).
    assert_eq!(
        meta("grants.share_with").nonempty_scopes,
        Some(&[Scope::Space, Scope::Room][..])
    );
    assert!(meta("notifications.enabled").session);
}

/// Scopes from broad to narrow that a setting may name as its max scope.
const SETTABLE: [Scope; 5] = [
    Scope::Application,
    Scope::Profile,
    Scope::Account,
    Scope::Space,
    Scope::Room,
];

#[test]
fn metadata_rules_hold_for_every_setting() {
    for meta in registry().settings() {
        let key = meta.key;
        assert!(
            key.split('.').count() >= 2,
            "{key} has fewer than two segments"
        );
        let schema = value_schema(meta);
        let default = (meta.default_value)().expect("default serializes");
        assert_eq!(
            (meta.check)(default.clone()),
            Ok(()),
            "{key}'s default does not read back as its type"
        );
        assert!(
            jsonschema::is_valid(&schema, &default),
            "{key}'s default does not match its schema"
        );
        match meta.merge {
            MergeKind::Union => assert_eq!(
                (schema.get("type"), schema.get("uniqueItems")),
                (Some(&json!("array")), Some(&json!(true))),
                "union setting {key} is not a set"
            ),
            MergeKind::DeepMerge => {
                assert_eq!(schema.get("type"), Some(&json!("object")), "{key}");
            }
            MergeKind::Replace | MergeKind::TightenOnly => {}
        }
        if let Some(order) = meta.safe_order {
            assert!(
                meta.has_tag(Tag::Privacy) || meta.has_tag(Tag::Security),
                "security-ordered {key} lacks a privacy or security tag"
            );
            match order {
                SafeOrderDecl::Bool { .. } => {
                    assert_eq!(schema.get("type"), Some(&json!("boolean")), "{key}");
                }
                SafeOrderDecl::Lower | SafeOrderDecl::Higher => {
                    assert_eq!(schema.get("type"), Some(&json!("integer")), "{key}");
                }
                SafeOrderDecl::Subset | SafeOrderDecl::Superset => {
                    assert_eq!(schema.get("uniqueItems"), Some(&json!(true)), "{key}");
                }
                SafeOrderDecl::Variants(variants) => {
                    let variants = variants().expect("variants serialize");
                    assert!(
                        variants.contains(&default),
                        "{key}'s default is not a variant"
                    );
                    for v in variants {
                        assert_eq!((meta.check)(v), Ok(()), "{key}");
                    }
                }
            }
        }
        if let Some(scopes) = meta.nonempty_scopes {
            assert!(
                matches!(meta.safe_order, Some(SafeOrderDecl::Subset)),
                "{key}"
            );
            assert_eq!(default, json!([]), "{key}'s default must be the empty set");
            assert!(!meta.session, "{key}");
            let max = SETTABLE.iter().position(|s| *s == meta.max_scope);
            for scope in scopes {
                let at = SETTABLE.iter().position(|s| s == scope);
                assert!(
                    matches!((at, max), (Some(a), Some(m)) if a <= m),
                    "{key} lists {scope:?}, which its max scope does not allow"
                );
            }
        }
        if meta.max_scope == Scope::Application {
            assert_eq!(meta.sync, SyncMode::Never, "{key}");
        }
        if meta.has_tag(Tag::ThirdParty) {
            assert!(
                meta.restricted && meta.merge == MergeKind::TightenOnly,
                "{key}"
            );
            assert!(
                matches!(meta.safe_order, Some(SafeOrderDecl::Bool { safe }) if default == json!(safe)),
                "third-party {key} must default to its safe end"
            );
        }
        if meta.storage == Storage::Homeserver {
            assert!(!meta.session, "{key}");
        }
    }
}

#[test]
fn from_values_reads_typed_values_and_keeps_defaults() {
    let timeline = Timeline::from_values(&mut |key| match key {
        "timeline.show_membership_events" => Some(json!(false)),
        _ => None,
    })
    .expect("a valid value reads");
    assert!(!timeline.show_membership_events);
    assert!(timeline.event_visibility.is_empty());

    let err =
        Window::from_values(&mut |_| Some(json!(3))).expect_err("a number is no profile name");
    assert_eq!(err.key, Some("window.default_profile"));
}

#[test]
fn check_reports_the_path_inside_a_value() {
    let meta = registry()
        .get("timeline.event_visibility")
        .expect("registered");
    let err = (meta.check)(json!({ "m.room.member": "folded" })).expect_err("not a variant");
    assert_eq!(err.path, "m.room.member");
}

/// `kyubi --set` and the settings editor read typed text by the setting's
/// type: JSON where the type takes it, the text as a string otherwise.
#[test]
fn typed_text_becomes_the_settings_type() {
    let registry = registry();
    let meta = |key: &str| registry.get(key).expect("registered");
    let read = |key: &str, text: &str| meta(key).value_from_text(text);
    assert_eq!(
        read("timeline.show_membership_events", "false"),
        Ok(json!(false))
    );
    assert_eq!(read("log.filter", "warn"), Ok(json!("warn")));
    assert_eq!(
        read("log.filter", "123"),
        Ok(json!("123")),
        "a string stays one"
    );
    assert_eq!(read("log.filter", "\"quoted\""), Ok(json!("quoted")));
    assert_eq!(
        read("composer.send_key", "ctrl-enter"),
        Ok(json!("ctrl-enter"))
    );
    assert_eq!(
        read("composer.spellcheck.languages", "[\"en-GB\"]"),
        Ok(json!(["en-GB"]))
    );
    let refused =
        read("timeline.show_membership_events", "maybe").expect_err("a boolean is not `maybe`");
    assert_eq!(refused.key, Some("timeline.show_membership_events"));
    let _refused = read("composer.send_key", "shift").unwrap_err();
}
