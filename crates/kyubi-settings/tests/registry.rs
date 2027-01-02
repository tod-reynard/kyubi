// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The registry as `inventory` collects it in a linked test binary, and the
//! metadata rules of configuration.md that the derive cannot check from the
//! attributes alone.

use kyubi_settings::areas;
use kyubi_settings::groups::{Application, JpegQuality, MaxDimension, SentImages, Timeline};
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
        "advanced.logs.filter",
        "appearance.colours.mode",
        "appearance.size.zoom",
        "controls.keyboard.preset",
        "controls.keyboard.hint_alphabet",
        "controls.keyboard.which_key_delay",
        "accounts.names.tag",
        "accounts.connection.start_mode",
        "accounts.connection.idle_pause_minutes",
        "general.start.profile",
        "writing.composer.confirm_send",
        "writing.composer.send_key",
        "writing.spelling.enabled",
        "writing.spelling.languages",
        "messages.timeline.show_membership_events",
        "messages.timeline.event_visibility",
        "messages.timeline.show_deleted_messages",
        "messages.timeline.unsupported_events",
        "messages.media.animated_images",
        "writing.several_rooms.confirm_accounts",
        "writing.several_rooms.preselect",
        "general.links.open_with",
        "general.links.leave_unasked",
        "privacy.links.own_server",
        "general.links.browsers",
        "accounts.names.device",
        "network.connections.expect_vpn",
        "network.tor.circuit",
        "privacy.media.autoload",
        "privacy.media.autoload_other_servers",
        "privacy.media.check_own",
        "privacy.media.mark_exposed",
        "privacy.activity.read_receipts",
        "privacy.media.share_downloads",
        "privacy.people.other_accounts",
        "messages.media_limits.auto_mb",
        "messages.media_limits.largest_mb",
        "messages.media_limits.svg_mb",
        "messages.media_limits.svg_seconds",
        "messages.media_limits.text_preview_kb",
        "messages.media_limits.text_mb",
        "advanced.decoding.at_once",
        "advanced.decoding.ready",
        "advanced.decoding.ready_minutes",
        "privacy.attachments.strip",
        "privacy.attachments.original_quality",
        "privacy.attachments.filename_mode",
        "privacy.attachments.unstrippable",
        "privacy.attachments.review",
        "privacy.attachments.forward_without_copying",
        "privacy.screen_capture.exclude",
        "privacy.clipboard.secret_clear_secs",
        "privacy.clipboard.mark_messages",
        "privacy.timing.startup_delay_max_secs",
        "privacy.timing.within_profile",
        "privacy.timing.apart",
        "privacy.timing.apart_min_minutes",
        "privacy.timing.apart_max_minutes",
        "general.profile.label",
        "privacy.activity.typing_notices",
        "security.encryption.backup_download",
        "security.encryption.receive_from",
        "security.encryption.send_to",
        "security.encryption.share_after_join",
        "labs.encrypted_state",
        "security.key_pool.enabled",
        "network.tor.required",
        "network.connections.ipv4_only",
        "network.connections.key_exchange",
        "network.tor.detect_environment",
        "network.vpn_exits.fetch_lists",
        "network.vpn_exits.change",
        "network.vpn_exits.countries",
        "network.vpn_exits.avoid_countries",
        "network.vpn_exits.different_countries",
        "notifications.messages.enabled",
        "notifications.details.content",
        "notifications.details.show_encrypted_text",
        "notifications.details.show_room",
        "notifications.details.images",
        "notifications.details.show_account",
        "notifications.messages.from_own_accounts",
        "notifications.messages.when_on_screen",
        "notifications.messages.read_together",
        "notifications.messages.invites",
        "notifications.messages.requests",
        "notifications.quiet.hours",
        "notifications.quiet.from",
        "notifications.quiet.to",
        "notifications.quiet.days",
        "notifications.quiet.whole_days",
        "notifications.taskbar.badge",
        "notifications.taskbar.badge_profiles",
        "notifications.taskbar.badge_unread",
        "notifications.taskbar.flash",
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
        ("advanced.logs.filter", json!("warn,kyubi=info")),
        ("general.links.open_with", json!("ask")),
        ("general.links.leave_unasked", json!("never")),
        ("privacy.links.own_server", json!("ask")),
        ("general.links.browsers", json!([])),
        ("appearance.colours.mode", json!("system")),
        ("appearance.colours.contrast", json!("system")),
        ("appearance.size.zoom", json!(100)),
        ("interface.panels.focus_mark", json!("room")),
        ("interface.panels.page_width", json!("auto")),
        ("appearance.identity_colours.expand_palette", json!(true)),
        ("appearance.icons.emoji", json!("system")),
        ("appearance.icons.stroke", json!(100)),
        ("controls.mouse.smooth_scrolling", json!(true)),
        ("appearance.colours.unread_counts", json!("dot")),
        ("appearance.colours.direct_counts", json!("mention")),
        ("interface.navigator.open_account_dot", json!(false)),
        ("interface.status_bar.shown", json!(true)),
        ("interface.status_bar.keys", json!(true)),
        ("interface.status_bar.log", json!(true)),
        ("interface.status_bar.tasks", json!(true)),
        ("interface.status_bar.accounts", json!(true)),
        ("interface.status_bar.keep_messages", json!(false)),
        ("messages.media.picture_size", json!(320)),
        ("appearance.identity_colours.avatars", json!(true)),
        ("appearance.identity_colours.room_list_name", json!(true)),
        ("appearance.identity_colours.composer_user_id", json!(false)),
        (
            "appearance.identity_colours.composer_room_alias",
            json!(false),
        ),
        ("appearance.identity_colours.timeline_mentions", json!(true)),
        ("appearance.identity_colours.change_names", json!("at-hand")),
        ("appearance.identity_colours.account_marker", json!(true)),
        ("controls.keyboard.preset", json!("kyubi")),
        ("controls.keyboard.which_key_delay", json!(300)),
        (
            "controls.keyboard.hint_alphabet",
            json!("asdfghjklqwertyuiop"),
        ),
        ("accounts.names.tag", json!("")),
        ("accounts.connection.start_mode", json!("auto")),
        ("accounts.connection.idle_pause_minutes", json!(0)),
        ("general.start.profile", json!("last")),
        ("writing.composer.confirm_send", json!("never")),
        ("writing.composer.send_key", json!("enter")),
        ("writing.spelling.enabled", json!(true)),
        ("writing.spelling.languages", json!([])),
        ("messages.timeline.show_membership_events", json!(true)),
        (
            "messages.timeline.event_visibility",
            json!({"m.room.power_levels": "shown"}),
        ),
        ("messages.timeline.show_deleted_messages", json!("own")),
        ("messages.timeline.unsupported_events", json!("show")),
        ("messages.media.animated_images", json!("hover")),
        ("writing.several_rooms.confirm_accounts", json!("ask")),
        ("writing.several_rooms.preselect", json!("room")),
        ("accounts.names.device", json!("")),
        ("network.connections.expect_vpn", json!(false)),
        ("network.tor.circuit", json!("countries")),
        ("privacy.media.autoload", json!("joined")),
        ("privacy.media.autoload_other_servers", json!(true)),
        ("privacy.media.check_own", json!("downloaded")),
        ("privacy.media.mark_exposed", json!(false)),
        ("privacy.activity.read_receipts", json!("private")),
        // D1205: each account downloads for itself.
        ("privacy.media.share_downloads", json!(false)),
        // D1204: the other accounts ask nothing by themselves.
        ("privacy.people.other_accounts", json!("on-refresh")),
        // D1202.
        ("messages.media_limits.auto_mb", json!(8)),
        ("messages.media_limits.largest_mb", json!(64)),
        ("messages.media_limits.svg_mb", json!(1)),
        ("messages.media_limits.svg_seconds", json!(2)),
        ("messages.media_limits.text_preview_kb", json!(256)),
        ("messages.media_limits.text_mb", json!(4)),
        // D1201.
        ("advanced.decoding.at_once", json!(3)),
        ("advanced.decoding.ready", json!(3)),
        ("advanced.decoding.ready_minutes", json!(0)),
        ("privacy.attachments.strip", json!(true)),
        ("privacy.attachments.original_quality", json!(false)),
        ("privacy.attachments.filename_mode", json!("neutral")),
        ("privacy.attachments.unstrippable", json!("ask")),
        ("privacy.attachments.review", json!("always")),
        ("privacy.attachments.forward_without_copying", json!(false)),
        ("writing.images.max_dimension", json!(2048)),
        ("writing.images.jpeg_quality", json!(85)),
        ("privacy.screen_capture.exclude", json!(cfg!(windows))),
        ("privacy.clipboard.secret_clear_secs", json!(45)),
        ("privacy.clipboard.mark_messages", json!(false)),
        ("privacy.timing.startup_delay_max_secs", json!(30)),
        ("privacy.timing.within_profile", json!(false)),
        ("privacy.timing.apart", json!([])),
        ("privacy.timing.apart_min_minutes", json!(5)),
        ("privacy.timing.apart_max_minutes", json!(30)),
        ("general.profile.label", json!("")),
        ("privacy.activity.typing_notices", json!(false)),
        ("security.encryption.backup_download", json!("once")),
        // D135: decrypt from any device, with a warning shield.
        ("security.encryption.receive_from", json!("any-device")),
        ("security.encryption.send_to", json!("cross-signed-devices")),
        // D1104: nothing goes by itself.
        ("security.encryption.share_after_join", json!("ask")),
        // D1093.
        ("labs.encrypted_state", json!(false)),
        ("security.key_pool.enabled", json!(true)),
        ("network.tor.required", json!(false)),
        ("network.connections.ipv4_only", json!(false)),
        ("network.connections.default_policy", json!("direct")),
        // D720.
        ("network.connections.key_exchange", json!("post-quantum")),
        ("network.tor.detect_environment", json!(true)),
        ("network.tor.bridges", json!([])),
        ("network.vpn_exits.fetch_lists", json!("when-asked")),
        ("network.vpn_exits.change", json!("by-hand")),
        ("network.vpn_exits.countries", json!([])),
        ("network.vpn_exits.avoid_countries", json!([])),
        ("network.vpn_exits.different_countries", json!(true)),
        ("notifications.messages.enabled", json!(true)),
        ("notifications.details.content", json!("generic")),
        ("notifications.details.show_encrypted_text", json!(true)),
        ("notifications.details.show_room", json!(false)),
        ("notifications.details.images", json!(false)),
        ("notifications.details.show_account", json!(true)),
        ("notifications.messages.from_own_accounts", json!(false)),
        ("notifications.messages.when_on_screen", json!(false)),
        ("notifications.messages.read_together", json!("local")),
        ("notifications.messages.invites", json!("known")),
        ("notifications.messages.requests", json!(true)),
        ("notifications.quiet.hours", json!(false)),
        ("notifications.quiet.from", json!("22:00")),
        ("notifications.quiet.to", json!("08:00")),
        ("network.tor.keep_running_minutes", json!(1)),
        (
            "notifications.quiet.days",
            json!([
                "monday",
                "tuesday",
                "wednesday",
                "thursday",
                "friday",
                "saturday",
                "sunday"
            ]),
        ),
        ("notifications.quiet.whole_days", json!([])),
        ("notifications.taskbar.badge", json!("number")),
        ("notifications.taskbar.badge_profiles", json!("active")),
        ("notifications.taskbar.badge_unread", json!(false)),
        ("notifications.taskbar.flash", json!("brief")),
    ];
    for (key, value) in expect {
        assert_eq!(defaults.get(key), Some(&value), "default of {key}");
    }
}

#[test]
fn documented_scopes_and_merge_kinds() {
    let reg = registry();
    let meta = |k: &str| reg.get(k).expect("registered");
    // D145: `application` is only for what the process has one of or what
    // must hold across profiles, and those of `keymap` until GPUI's one
    // keymap can hold several. The test binary's own settings have none.
    let application: Vec<&str> = reg
        .settings()
        .filter(|m| m.max_scope == Scope::Application)
        .map(|m| m.key)
        .collect();
    let mut expected = [
        "advanced.decoding.at_once",
        "advanced.decoding.ready",
        "advanced.decoding.ready_minutes",
        "appearance.fonts.files",
        "advanced.logs.filter",
        "controls.keyboard.preset",
        "general.start.profile",
        "network.tor.bridges",
        "network.tor.detect_environment",
        "notifications.taskbar.badge",
        "notifications.taskbar.badge_profiles",
        "notifications.taskbar.badge_unread",
        "notifications.taskbar.flash",
        "network.tor.keep_running_minutes",
        "privacy.timing.startup_delay_max_secs",
        "privacy.timing.apart",
        "privacy.timing.apart_min_minutes",
        "privacy.timing.apart_max_minutes",
        "security.lock.key_storage",
        "security.lock.auto_lock_minutes",
        "security.lock.lock_on_screen_lock",
        "security.lock.lock_on_sleep",
        "advanced.logs.to_file",
        "advanced.logs.reports",
        "general.outside_links.kyubi",
        "general.outside_links.matrix",
    ];
    expected.sort_unstable();
    assert_eq!(application, expected);
    for key in [
        "appearance.colours.mode",
        "appearance.colours.contrast",
        "interface.panels.focus_mark",
        "appearance.identity_colours.expand_palette",
        "appearance.icons.emoji",
        "appearance.identity_colours.avatars",
        "network.tor.required",
        "general.profile.label",
        "privacy.clipboard.secret_clear_secs",
    ] {
        assert_eq!(meta(key).max_scope, Scope::Profile, "{key}");
    }
    assert_eq!(
        meta("network.connections.ipv4_only").max_scope,
        Scope::Account
    );
    assert_eq!(
        meta("network.connections.key_exchange").max_scope,
        Scope::Account
    );
    // D134: a profile or one account turns the delays on.
    assert_eq!(
        meta("privacy.timing.within_profile").max_scope,
        Scope::Account
    );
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
    // configuration.md: a device name the user types, account scope,
    // replace, default none, and no safety order; nothing bounds its length
    // in the schema while Q261 (2) is open.
    let device_name = meta("accounts.names.device");
    assert_eq!(device_name.max_scope, Scope::Account);
    assert_eq!(device_name.merge, MergeKind::Replace);
    assert!(device_name.safe_order.is_none());
    assert_eq!(device_name.sync, SyncMode::Never);
    let schema = value_schema(device_name);
    assert_eq!(schema.get("type"), Some(&json!("string")));
    assert_eq!(schema.get("maxLength"), None, "no bound before Q261");
    assert_eq!(meta("accounts.names.tag").max_scope, Scope::Account);
    // D595: each account has a start mode of its own.
    assert_eq!(
        meta("accounts.connection.start_mode").max_scope,
        Scope::Account
    );
    assert_eq!(
        meta("security.encryption.backup_download").max_scope,
        Scope::Account
    );
    // accounts-and-crypto.md, MSC4153: account scope, tighten-only, the
    // values in their safety order.
    assert_eq!(
        meta("security.encryption.receive_from").max_scope,
        Scope::Account
    );
    assert_eq!(
        meta("security.encryption.receive_from").merge,
        MergeKind::TightenOnly
    );
    let Some(SafeOrderDecl::Variants(order)) = meta("security.encryption.receive_from").safe_order
    else {
        panic!("security.encryption.receive_from is ordered by its variants");
    };
    assert_eq!(
        order().expect("variants serialize"),
        [
            json!("cross-signed"),
            json!("cross-signed-or-legacy"),
            json!("any-device")
        ]
    );
    assert_eq!(
        meta("security.encryption.send_to").max_scope,
        Scope::Account
    );
    assert_eq!(
        meta("security.encryption.send_to").merge,
        MergeKind::TightenOnly
    );
    let Some(SafeOrderDecl::Variants(order)) = meta("security.encryption.send_to").safe_order
    else {
        panic!("security.encryption.send_to is ordered by its variants");
    };
    assert_eq!(
        order().expect("variants serialize"),
        [
            json!("verified-devices"),
            json!("cross-signed-devices"),
            json!("all-devices")
        ]
    );
    assert_eq!(meta("security.key_pool.enabled").max_scope, Scope::Profile);
    assert_eq!(meta("writing.composer.send_key").max_scope, Scope::Room);
    assert_eq!(
        meta("messages.timeline.unsupported_events").max_scope,
        Scope::Room
    );
    assert_eq!(
        meta("messages.media.animated_images").max_scope,
        Scope::Room
    );
    assert_eq!(
        meta("privacy.activity.typing_notices").max_scope,
        Scope::Room
    );
    assert_eq!(meta("privacy.media.autoload").max_scope, Scope::Room);
    assert_eq!(
        meta("privacy.media.autoload_other_servers").max_scope,
        Scope::Room
    );
    assert_eq!(meta("privacy.media.check_own").max_scope, Scope::Room);
    assert_eq!(meta("privacy.media.mark_exposed").max_scope, Scope::Room);
    assert_eq!(
        meta("privacy.media.share_downloads").max_scope,
        Scope::Profile
    );
    assert_eq!(meta("writing.composer.confirm_send").max_scope, Scope::Room);
    assert_eq!(
        meta("writing.several_rooms.confirm_accounts").max_scope,
        Scope::Profile
    );
    assert_eq!(
        meta("writing.several_rooms.preselect").max_scope,
        Scope::Profile
    );
    // configuration.md's notification rows: room scope but for the label.
    assert_eq!(meta("notifications.details.content").max_scope, Scope::Room);
    assert_eq!(meta("notifications.details.images").max_scope, Scope::Room);
    assert_eq!(
        meta("notifications.details.show_encrypted_text").max_scope,
        Scope::Room
    );
    assert_eq!(
        meta("notifications.details.show_room").max_scope,
        Scope::Room
    );
    assert_eq!(
        meta("notifications.messages.from_own_accounts").max_scope,
        Scope::Room
    );
    assert_eq!(
        meta("notifications.details.show_account").max_scope,
        Scope::Account
    );
    // D66: an account's mute is set at account scope.
    // D341: quiet hours can be set for one room, and a more specific set of
    // days replaces the wider one.
    for key in [
        "notifications.quiet.hours",
        "notifications.quiet.from",
        "notifications.quiet.to",
        "notifications.quiet.days",
        "notifications.quiet.whole_days",
    ] {
        assert_eq!(meta(key).max_scope, Scope::Room, "{key}");
        assert_eq!(meta(key).merge, MergeKind::Replace, "{key}");
    }
    assert_eq!(
        meta("writing.composer.confirm_send").merge,
        MergeKind::Replace
    );
    assert_eq!(
        meta("privacy.activity.typing_notices").merge,
        MergeKind::Replace
    );
    assert_eq!(
        meta("messages.timeline.unsupported_events").merge,
        MergeKind::Replace
    );
    assert_eq!(
        meta("privacy.screen_capture.exclude").max_scope,
        Scope::Profile
    );
    assert_eq!(meta("writing.spelling.languages").merge, MergeKind::Union);
    assert_eq!(
        meta("messages.timeline.event_visibility").merge,
        MergeKind::DeepMerge
    );
    assert_eq!(
        meta("privacy.attachments.unstrippable").merge,
        MergeKind::TightenOnly
    );
    assert_eq!(meta("network.tor.required").merge, MergeKind::TightenOnly);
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
    assert!(meta("notifications.messages.enabled").session);
}

/// configuration.md's attachment rows and privacy-and-security.md's
/// Defaults: the switches a recipient's view depends on are room
/// scope, `replace` and security-ordered (`strip` safe on, the others
/// safe off), and so is `review`, `always` before `when-unclean`, so that a
/// space someone else controls cannot switch the review off (D145);
/// `max_dimension` and `jpeg_quality` are room scope and bounded (D85).
#[test]
fn attachment_settings_have_their_documented_scopes_and_orders() {
    let reg = registry();
    let meta = |k: &str| reg.get(k).expect("registered");
    for (key, safe) in [
        ("privacy.attachments.strip", true),
        ("privacy.attachments.original_quality", false),
        ("privacy.attachments.forward_without_copying", false),
    ] {
        assert_eq!(meta(key).max_scope, Scope::Room, "{key}");
        assert_eq!(meta(key).merge, MergeKind::Replace, "{key}");
        assert!(
            matches!(meta(key).safe_order, Some(SafeOrderDecl::Bool { safe: s }) if s == safe),
            "{key} is safe at {safe}"
        );
        assert!(!meta(key).restricted, "{key}");
    }
    for (key, scope) in [
        ("writing.images.max_dimension", Scope::Room),
        ("writing.images.jpeg_quality", Scope::Room),
    ] {
        assert_eq!(meta(key).max_scope, scope, "{key}");
        assert_eq!(meta(key).merge, MergeKind::Replace, "{key}");
        assert!(meta(key).safe_order.is_none(), "{key}");
    }
    // From the safest name to the least safe (D583).
    let names = meta("privacy.attachments.filename_mode");
    assert_eq!(names.max_scope, Scope::Room);
    assert_eq!(names.merge, MergeKind::Replace);
    let Some(SafeOrderDecl::Variants(order)) = names.safe_order else {
        panic!("privacy.attachments.filename_mode is ordered by its variants");
    };
    assert_eq!(
        order().expect("variants serialize"),
        ["neutral", "random", "hash", "original"].map(|name| json!(name))
    );
    let review = meta("privacy.attachments.review");
    assert_eq!(review.max_scope, Scope::Room);
    assert_eq!(review.merge, MergeKind::Replace);
    let Some(SafeOrderDecl::Variants(order)) = review.safe_order else {
        panic!("privacy.attachments.review is ordered by its variants");
    };
    assert_eq!(
        order().expect("variants serialize"),
        [json!("always"), json!("when-unclean")]
    );
    assert!(!meta("privacy.attachments.review").restricted);
    assert_eq!(
        meta("privacy.attachments.unstrippable").max_scope,
        Scope::Room
    );
    // `review` takes its two documented values.
    let check = |key: &str, value: Value| (meta(key).check)(value).is_ok();
    assert!(check("privacy.attachments.review", json!("when-unclean")));
    assert!(!check("privacy.attachments.review", json!("never")));
    for (key, min, max) in [
        ("writing.images.max_dimension", 1, 16_384),
        ("writing.images.jpeg_quality", 1, 100),
    ] {
        assert!(check(key, json!(min)), "{key} takes {min}");
        assert!(check(key, json!(max)), "{key} takes {max}");
        for out in [
            json!(min - 1),
            json!(max + 1),
            json!(-1),
            json!(2.5),
            json!("85"),
        ] {
            assert!(!check(key, out.clone()), "{key} refuses {out}");
        }
    }
}

/// A typed read refuses a number outside the bounds as the schema does, so
/// a value that skipped the schema cannot reach the pipeline either.
#[test]
fn a_typed_read_keeps_the_attachment_bounds() {
    let read = |values: [(&str, Value); 2]| {
        SentImages::from_values(&mut |key| {
            values
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.clone())
        })
    };
    let ok = read([
        ("writing.images.max_dimension", json!(16_384)),
        ("writing.images.jpeg_quality", json!(1)),
    ])
    .expect("in bounds");
    assert_eq!(ok.max_dimension.get(), MaxDimension::MAX);
    assert_eq!(ok.jpeg_quality.get(), JpegQuality::MIN);
    for (key, value) in [
        ("writing.images.max_dimension", json!(0)),
        ("writing.images.max_dimension", json!(16_385)),
        ("writing.images.jpeg_quality", json!(0)),
        ("writing.images.jpeg_quality", json!(101)),
        ("writing.images.jpeg_quality", json!(356)),
    ] {
        let err = read([(key, value.clone()), ("", Value::Null)]).expect_err("out of bounds");
        assert_eq!(err.key, Some(key), "{key} = {value}");
    }
    assert_eq!(
        MaxDimension::try_from(0).map_err(|e| e.to_string()),
        Err("a whole number from 1 to 16384".to_owned())
    );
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
        "messages.timeline.show_membership_events" => Some(json!(false)),
        _ => None,
    })
    .expect("a valid value reads");
    assert!(!timeline.show_membership_events);
    assert_eq!(
        timeline.event_visibility,
        Timeline::default().event_visibility
    );

    let err =
        Application::from_values(&mut |_| Some(json!(3))).expect_err("a number is no profile name");
    assert_eq!(err.key, Some("general.start.profile"));
}

#[test]
fn check_reports_the_path_inside_a_value() {
    let meta = registry()
        .get("messages.timeline.event_visibility")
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
        read("messages.timeline.show_membership_events", "false"),
        Ok(json!(false))
    );
    assert_eq!(read("advanced.logs.filter", "warn"), Ok(json!("warn")));
    assert_eq!(
        read("advanced.logs.filter", "123"),
        Ok(json!("123")),
        "a string stays one"
    );
    assert_eq!(
        read("advanced.logs.filter", "\"quoted\""),
        Ok(json!("quoted"))
    );
    assert_eq!(
        read("writing.composer.send_key", "ctrl-enter"),
        Ok(json!("ctrl-enter"))
    );
    assert_eq!(
        read("writing.spelling.languages", "[\"en-GB\"]"),
        Ok(json!(["en-GB"]))
    );
    let refused = read("messages.timeline.show_membership_events", "maybe")
        .expect_err("a boolean is not `maybe`");
    assert_eq!(
        refused.key,
        Some("messages.timeline.show_membership_events")
    );
    let _refused = read("writing.composer.send_key", "shift").unwrap_err();
}

/// The settings D147 can stand in for: a value that could not be read counts
/// as the least of its setting's safety order, so no order may be without
/// one; and a room table that lost its pin counts as its spaces' values too,
/// so none with an order may be settable by a space and not by a room
/// (Q425). A setting without an order has no safer value to lose.
#[test]
fn every_lost_value_has_one_that_stands_in_for_it() {
    // The derive tests' groups, in the same binary, hold every order.
    let registry = registry();
    let settings = registry
        .settings()
        .filter(|m| !m.key.starts_with("fixture."));
    for meta in settings {
        assert!(
            !matches!(
                meta.safe_order,
                Some(SafeOrderDecl::Lower | SafeOrderDecl::Higher | SafeOrderDecl::Superset)
            ),
            "{} has an order without a least value",
            meta.key
        );
        assert!(
            meta.safe_order.is_none() || meta.max_scope != Scope::Space,
            "{} has an order, and a space may set it where a room may not",
            meta.key
        );
    }
}

/// Whether a schema admits text nobody chose from a list.
fn takes_free_text(schema: &Value) -> bool {
    match schema {
        Value::Object(map) => {
            let chosen = map.contains_key("enum") || map.contains_key("const");
            let text = match map.get("type") {
                Some(Value::String(one)) => one == "string",
                Some(Value::Array(types)) => types.contains(&json!("string")),
                _ => false,
            };
            text && !chosen || map.values().any(takes_free_text)
        }
        Value::Array(items) => items.iter().any(takes_free_text),
        _ => false,
    }
}

/// A setting that takes free text and can be sealed with an account, a space
/// or a room says whether its values can identify someone (D621).
#[test]
fn free_text_says_whether_it_identifies_someone() {
    let mut identifying = Vec::new();
    for meta in registry().settings() {
        if matches!(meta.max_scope, Scope::Account | Scope::Space | Scope::Room)
            && takes_free_text(&value_schema(meta))
        {
            assert!(
                meta.identifies.is_some(),
                "{} takes free text: declare `identifies`",
                meta.key
            );
        }
        // A browser the user added is named by its place, their home folder.
        if meta.key == "general.links.open_with" {
            assert_eq!(meta.identifies, Some(true));
            continue;
        }
        if meta.identifies == Some(true) {
            identifying.push(meta.key);
        }
    }
    let pinned = [
        "accounts.names.device",
        "accounts.names.tag",
        "messages.reactions.quick",
    ];
    assert_eq!(identifying, pinned);
}

/// An old name of a setting stands for one there is, and is itself none.
#[test]
fn renamed_settings_have_a_new_name() {
    let registry = registry();
    for (old, new) in kyubi_settings::RENAMED {
        assert!(registry.get(old).is_none(), "{old} is a setting");
        match registry.named(old) {
            Some(named) => assert_eq!(named.key, *new),
            // Those of a module, an experiment's switch among them, are
            // registered with it (D651), and there is none here.
            None => assert!(
                new.starts_with("labs.") || new.starts_with("messages.threads."),
                "{new} is no setting"
            ),
        }
    }
}

/// The groups that only the tests of this binary register.
const MADE_UP: [&str; 5] = [
    "allow.",
    "fixture.",
    "grants.",
    "privacy.third_parties.",
    "privacy.url_previews.",
];

/// Every setting has its place in the tree of areas and sections, and says
/// so in its key: `area.section.name`, or `labs.name` for an experiment
/// (D1190).
#[test]
fn every_key_is_an_area_a_section_and_a_name() {
    for meta in registry().settings() {
        if MADE_UP.iter().any(|group| meta.key.starts_with(group)) {
            continue;
        }
        let (group, name) = meta.key.rsplit_once('.').expect("a group");
        assert!(
            areas::spot(group).is_some(),
            "{}: add `{group}` to kyubi_settings::areas (docs/configuration.md, \"Where a setting goes\")",
            meta.key
        );
        assert_ne!(name, "");
    }
}

/// The names in the tree are each there once, and none of them, nor a key,
/// stands where another key would have its group: a file could then not hold
/// both nested.
#[test]
fn no_key_lies_under_another() {
    let registry = registry();
    let mut groups = Vec::new();
    for area in areas::AREAS {
        assert_eq!(
            area.sections.is_empty(),
            area.name == areas::LABS,
            "{}",
            area.name
        );
        groups.push(area.name.to_owned());
        groups.extend(
            area.sections
                .iter()
                .map(|s| format!("{}.{}", area.name, s.name)),
        );
    }
    let mut once = groups.clone();
    once.sort_unstable();
    once.dedup();
    assert_eq!(once.len(), groups.len());
    let former = kyubi_settings::RENAMED.iter().map(|(old, _)| *old);
    let keys: Vec<&str> = registry.settings().map(|m| m.key).chain(former).collect();
    for key in &keys {
        assert!(!groups.iter().any(|group| group == key), "{key} is a group");
        let under = format!("{key}.");
        let inside = keys.iter().find(|other| other.starts_with(&under));
        assert_eq!(inside, None, "inside {key}");
    }
}
