// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Settings that had another key before.

/// Settings that had another key before, as (former key, key), by former key.
/// A settings file that still says the former one is read as if it said the
/// new one, with a warning, and an edit of the setting changes or removes the
/// line where it stands; giving both is giving the setting twice.
///
/// Code and the living documents never use a former key: `scripts/setting_keys.py`
/// looks for them in `just lint`, and `just setting-keys` renames them. It
/// reads this list, so a row is a pair of plain strings.
///
/// Most rows are D1190's, which gave every key an area. All of them go before
/// the first release (TODO.md, "Drop the former setting keys").
pub const RENAMED: &[(&str, &str)] = &[
    (
        "accounts.idle_pause_minutes",
        "accounts.connection.idle_pause_minutes",
    ),
    ("accounts.marker_tag", "accounts.names.tag"),
    ("accounts.start_mode", "accounts.connection.start_mode"),
    ("appearance.contrast", "appearance.colours.contrast"),
    ("appearance.emoji", "appearance.icons.emoji"),
    (
        "appearance.expand_palette",
        "appearance.identity_colours.expand_palette",
    ),
    ("appearance.focus_border", "interface.panels.focus_mark"),
    ("appearance.focus_mark", "interface.panels.focus_mark"),
    ("appearance.icon_stroke", "appearance.icons.stroke"),
    ("appearance.mode", "appearance.colours.mode"),
    ("appearance.page_width", "interface.panels.page_width"),
    (
        "appearance.smooth_scrolling",
        "controls.mouse.smooth_scrolling",
    ),
    (
        "appearance.status_bar.accounts",
        "interface.status_bar.accounts",
    ),
    (
        "appearance.status_bar.keep_messages",
        "interface.status_bar.keep_messages",
    ),
    ("appearance.status_bar.keys", "interface.status_bar.keys"),
    ("appearance.status_bar.log", "interface.status_bar.log"),
    ("appearance.status_bar.shown", "interface.status_bar.shown"),
    ("appearance.status_bar.tasks", "interface.status_bar.tasks"),
    ("appearance.theme", "appearance.colours.theme"),
    (
        "appearance.unread_counts",
        "appearance.colours.unread_counts",
    ),
    ("appearance.zoom", "appearance.size.zoom"),
    ("application.start_profile", "general.start.profile"),
    (
        "broadcast.confirm_accounts",
        "writing.several_rooms.confirm_accounts",
    ),
    ("broadcast.keep_out", "writing.several_rooms.keep_out"),
    ("broadcast.preselect", "writing.several_rooms.preselect"),
    ("composer.confirm_send", "writing.composer.confirm_send"),
    (
        "composer.long_messages.characters",
        "writing.long_messages.characters",
    ),
    (
        "composer.long_messages.file_type",
        "writing.long_messages.file_type",
    ),
    (
        "composer.long_messages.lines",
        "writing.long_messages.lines",
    ),
    (
        "composer.long_messages.send_as_file",
        "writing.long_messages.send_as_file",
    ),
    ("composer.markdown", "writing.composer.markdown"),
    (
        "composer.notify_on_reply",
        "writing.composer.notify_on_reply",
    ),
    ("composer.paste_check", "writing.composer.paste_check"),
    ("composer.read_only", "writing.composer.read_only"),
    ("composer.send_key", "writing.composer.send_key"),
    ("composer.silly_commands", "writing.composer.silly_commands"),
    (
        "composer.spellcheck.languages",
        "writing.spelling.languages",
    ),
    (
        "encryption.backup_download",
        "security.encryption.backup_download",
    ),
    (
        "encryption.receive_from",
        "security.encryption.receive_from",
    ),
    ("encryption.send_to", "security.encryption.send_to"),
    (
        "encryption.share_after_join",
        "security.encryption.share_after_join",
    ),
    ("features.bots", "labs.bots"),
    ("key_pool.enabled", "security.key_pool.enabled"),
    ("keyboard.hint_alphabet", "controls.keyboard.hint_alphabet"),
    ("keyboard.key_badges", "controls.keyboard.key_badges"),
    (
        "keyboard.key_badges_delay_ms",
        "controls.keyboard.key_badges_delay_ms",
    ),
    ("keymap.preset", "controls.keyboard.preset"),
    ("links.browsers", "general.links.browsers"),
    ("links.leave_unasked", "general.links.leave_unasked"),
    ("links.open_with", "general.links.open_with"),
    ("links.own_server", "privacy.links.own_server"),
    ("links.system.kyubi", "general.outside_links.kyubi"),
    ("links.system.matrix", "general.outside_links.matrix"),
    ("log.filter", "advanced.logs.filter"),
    ("mouse.fast_scroll", "controls.mouse.fast_scroll"),
    ("mouse.wheel_speed", "controls.mouse.wheel_speed"),
    ("mouse.wheel_zoom", "controls.mouse.wheel_zoom"),
    ("navigator.account_rail", "interface.navigator.account_rail"),
    (
        "navigator.follow_open_room",
        "interface.navigator.follow_open_room",
    ),
    ("navigator.rows", "interface.navigator.rows"),
    (
        "navigator.share_space_order",
        "interface.navigator.share_space_order",
    ),
    ("navigator.sort", "interface.navigator.sort"),
    ("navigator.space_place", "interface.navigator.space_place"),
    ("navigator.space_tab", "interface.navigator.space_tab"),
    (
        "network.default_policy",
        "network.connections.default_policy",
    ),
    ("network.direct.ipv4_only", "network.connections.ipv4_only"),
    ("network.key_exchange", "network.connections.key_exchange"),
    ("network.require_tor", "network.tor.required"),
    ("network_map.labels", "interface.network_map.labels"),
    (
        "network_map.live_signals",
        "interface.network_map.live_signals",
    ),
    ("network_map.max_lines", "interface.network_map.max_lines"),
    (
        "network_map.max_people_per_room",
        "interface.network_map.max_people_per_room",
    ),
    (
        "network_map.max_people_total",
        "interface.network_map.max_people_total",
    ),
    (
        "network_map.show_hierarchy",
        "interface.network_map.show_hierarchy",
    ),
    ("network_map.show_hulls", "interface.network_map.show_hulls"),
    (
        "network_map.show_people",
        "interface.network_map.show_people",
    ),
    ("network_map.size_mode", "interface.network_map.size_mode"),
    ("network_map.window", "interface.network_map.window"),
    ("notifications.badge", "notifications.taskbar.badge"),
    (
        "notifications.badge_profiles",
        "notifications.taskbar.badge_profiles",
    ),
    (
        "notifications.badge_unread",
        "notifications.taskbar.badge_unread",
    ),
    ("notifications.content", "notifications.details.content"),
    (
        "notifications.direct_level",
        "notifications.messages.direct_level",
    ),
    ("notifications.enabled", "notifications.messages.enabled"),
    ("notifications.flash", "notifications.taskbar.flash"),
    (
        "notifications.from_own_accounts",
        "notifications.messages.from_own_accounts",
    ),
    ("notifications.images", "notifications.details.images"),
    ("notifications.level", "notifications.messages.level"),
    ("notifications.quiet_days", "notifications.quiet.days"),
    ("notifications.quiet_from", "notifications.quiet.from"),
    ("notifications.quiet_hours", "notifications.quiet.hours"),
    ("notifications.quiet_to", "notifications.quiet.to"),
    (
        "notifications.quiet_whole_days",
        "notifications.quiet.whole_days",
    ),
    (
        "notifications.room_mentions",
        "notifications.messages.room_mentions",
    ),
    (
        "notifications.show_account",
        "notifications.details.show_account",
    ),
    (
        "notifications.show_encrypted_text",
        "notifications.details.show_encrypted_text",
    ),
    ("notifications.show_room", "notifications.details.show_room"),
    (
        "notifications.when_on_screen",
        "notifications.messages.when_on_screen",
    ),
    (
        "privacy.at_rest.auto_lock_minutes",
        "security.lock.auto_lock_minutes",
    ),
    ("privacy.at_rest.key_storage", "security.lock.key_storage"),
    (
        "privacy.at_rest.lock_on_screen_lock",
        "security.lock.lock_on_screen_lock",
    ),
    (
        "privacy.at_rest.lock_on_sleep",
        "security.lock.lock_on_sleep",
    ),
    (
        "privacy.attachments.jpeg_quality",
        "writing.images.jpeg_quality",
    ),
    (
        "privacy.attachments.max_dimension",
        "writing.images.max_dimension",
    ),
    ("privacy.device_name", "accounts.names.device"),
    ("privacy.expect_vpn", "network.connections.expect_vpn"),
    ("privacy.tor_circuit", "network.tor.circuit"),
    ("privacy.logs.to_file", "advanced.logs.to_file"),
    ("privacy.logs.reports", "advanced.logs.reports"),
    ("privacy.receipts.send", "privacy.activity.read_receipts"),
    ("privacy.typing.send", "privacy.activity.typing_notices"),
    ("profile.label", "general.profile.label"),
    ("search.delete_after", "messages.search.delete_after"),
    ("search.history", "messages.search.history"),
    ("search.max_disk", "messages.search.max_disk"),
    ("tabs.keep_previews", "interface.tabs.keep_previews"),
    ("tabs.overflow", "interface.tabs.overflow"),
    ("tabs.pinned_names", "interface.tabs.pinned_names"),
    ("threads.notify", "messages.threads.notify"),
    ("threads.open_in", "messages.threads.open_in"),
    ("threads.subscriptions", "messages.threads.subscriptions"),
    ("threads.tab_replaces", "messages.threads.tab_replaces"),
    ("timeline.animated_images", "messages.media.animated_images"),
    (
        "timeline.event_visibility",
        "messages.timeline.event_visibility",
    ),
    (
        "timeline.most_used_reactions",
        "messages.reactions.most_used",
    ),
    ("timeline.quick_reactions", "messages.reactions.quick"),
    (
        "timeline.show_deleted_messages",
        "messages.timeline.show_deleted_messages",
    ),
    (
        "timeline.show_membership_events",
        "messages.timeline.show_membership_events",
    ),
    (
        "timeline.unsupported_events",
        "messages.timeline.unsupported_events",
    ),
];
