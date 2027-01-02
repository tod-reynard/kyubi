// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The crate's integration tests in one binary, one module per file in
//! `tests/` ([testing-and-automation.md, Layout](../../../../docs/testing-and-automation.md#3-unit-and-integration-tests)):
//! each test binary links the crate and its dependencies again, which costs
//! disk and link time. Select one file's tests with a nextest filter on
//! its module, such as `test(/^account::/)`.

#[path = "../account.rs"]
mod account;
#[path = "../account_edges.rs"]
mod account_edges;
#[path = "../account_state.rs"]
mod account_state;
#[path = "../actor_timelines.rs"]
mod actor_timelines;
#[path = "../adding.rs"]
mod adding;
#[path = "../app_links.rs"]
mod app_links;
#[path = "../arrivals.rs"]
mod arrivals;
#[path = "../attachments.rs"]
mod attachments;
#[path = "../avatars.rs"]
mod avatars;
#[path = "../backup_refetch.rs"]
mod backup_refetch;
#[path = "../bot_buttons.rs"]
mod bot_buttons;
#[path = "../bots.rs"]
mod bots;
#[path = "../broadcast.rs"]
mod broadcast;
#[path = "../broadcast_queue.rs"]
mod broadcast_queue;
#[path = "../changes.rs"]
mod changes;
#[path = "../cross_verify.rs"]
mod cross_verify;
#[path = "../custom_reactions.rs"]
mod custom_reactions;
#[path = "../databases.rs"]
mod databases;
#[path = "../deleting.rs"]
mod deleting;
#[path = "../device_block.rs"]
mod device_block;
#[path = "../device_name.rs"]
mod device_name;
#[path = "../device_rename.rs"]
mod device_rename;
#[path = "../device_trust_props.rs"]
mod device_trust_props;
#[path = "../direct_faces.rs"]
mod direct_faces;
#[path = "../downloads.rs"]
mod downloads;
#[path = "../drawing_claims.rs"]
mod drawing_claims;
#[path = "../drawing_rules.rs"]
mod drawing_rules;
#[path = "../edit_account.rs"]
mod edit_account;
#[path = "../encrypted_state.rs"]
mod encrypted_state;
#[path = "../event_panel.rs"]
mod event_panel;
#[path = "../exposure.rs"]
mod exposure;
#[path = "../exposure_properties.rs"]
mod exposure_properties;
#[path = "../facts.rs"]
mod facts;
#[path = "../fetching.rs"]
mod fetching;
#[path = "../file_facts.rs"]
mod file_facts;
#[path = "../file_replies.rs"]
mod file_replies;
#[path = "../filter.rs"]
mod filter;
#[path = "../first_screen_rule.rs"]
mod first_screen_rule;
#[path = "../focused.rs"]
mod focused;
#[path = "../held_by.rs"]
mod held_by;
#[path = "../identity_reset_props.rs"]
mod identity_reset_props;
#[path = "../image_packs.rs"]
mod image_packs;
#[path = "../kept_read_rules.rs"]
mod kept_read_rules;
#[path = "../key_lookup.rs"]
mod key_lookup;
#[path = "../latest_names.rs"]
mod latest_names;
#[path = "../limits_rules.rs"]
mod limits_rules;
#[path = "../links.rs"]
mod links;
#[path = "../log_events.rs"]
mod log_events;
#[path = "../long_messages.rs"]
mod long_messages;
#[path = "../looks.rs"]
mod looks;
#[path = "../mark_read.rs"]
mod mark_read;
#[path = "../matrix_to.rs"]
mod matrix_to;
#[path = "../matrix_uri.rs"]
mod matrix_uri;
#[path = "../media.rs"]
mod media;
#[path = "../media_on_disk.rs"]
mod media_on_disk;
#[path = "../member_lists_properties.rs"]
mod member_lists_properties;
#[path = "../members.rs"]
mod members;
#[path = "../membership.rs"]
mod membership;
#[path = "../membership_props.rs"]
mod membership_props;
#[path = "../message_edits.rs"]
mod message_edits;
#[path = "../message_search_rules.rs"]
mod message_search_rules;
#[path = "../message_text.rs"]
mod message_text;
#[path = "../mock_server.rs"]
mod mock_server;
#[path = "../moderation.rs"]
mod moderation;
#[path = "../moderation_props.rs"]
mod moderation_props;
#[path = "../network_map.rs"]
mod network_map;
#[path = "../network_map_properties.rs"]
mod network_map_properties;
#[path = "../network_members.rs"]
mod network_members;
#[path = "../newcomers.rs"]
mod newcomers;
#[path = "../notify.rs"]
mod notify;
#[path = "../notify_apart.rs"]
mod notify_apart;
#[path = "../own_accounts.rs"]
mod own_accounts;
#[path = "../own_deleted.rs"]
mod own_deleted;
#[path = "../own_invites.rs"]
mod own_invites;
#[path = "../own_member.rs"]
mod own_member;
#[path = "../own_member_properties.rs"]
mod own_member_properties;
#[path = "../passphrase_props.rs"]
mod passphrase_props;
#[path = "../pausing.rs"]
mod pausing;
#[path = "../permalink.rs"]
mod permalink;
#[path = "../person.rs"]
mod person;
#[path = "../person_block_props.rs"]
mod person_block_props;
#[path = "../person_props.rs"]
mod person_props;
#[path = "../person_props_library.rs"]
mod person_props_library;
#[path = "../pins.rs"]
mod pins;
#[path = "../policy.rs"]
mod policy;
#[path = "../poll_backfill.rs"]
mod poll_backfill;
#[path = "../poll_return.rs"]
mod poll_return;
#[path = "../polls.rs"]
mod polls;
#[path = "../pool_confirm.rs"]
mod pool_confirm;
#[path = "../pool_own_answer.rs"]
mod pool_own_answer;
#[path = "../preview_rules.rs"]
mod preview_rules;
#[path = "../previews.rs"]
mod previews;
#[path = "../push_rule_reasons.rs"]
mod push_rule_reasons;
#[path = "../put_out.rs"]
mod put_out;
#[path = "../quiet.rs"]
mod quiet;
#[path = "../quotes.rs"]
mod quotes;
#[path = "../rail.rs"]
mod rail;
#[path = "../read_only.rs"]
mod read_only;
#[path = "../read_only_acts.rs"]
mod read_only_acts;
#[path = "../read_together.rs"]
mod read_together;
#[path = "../readers.rs"]
mod readers;
#[path = "../receipt_goes_rules.rs"]
mod receipt_goes_rules;
#[path = "../receipts.rs"]
mod receipts;
#[path = "../recovery_apart.rs"]
mod recovery_apart;
#[path = "../removal.rs"]
mod removal;
#[path = "../removal_effects.rs"]
mod removal_effects;
#[path = "../reporting.rs"]
mod reporting;
#[path = "../require_tor.rs"]
mod require_tor;
#[path = "../reruns_properties.rs"]
mod reruns_properties;
#[path = "../resend_state.rs"]
mod resend_state;
#[path = "../restore.rs"]
mod restore;
#[path = "../room_list.rs"]
mod room_list;
#[path = "../room_list_whole.rs"]
mod room_list_whole;
#[path = "../room_settings.rs"]
mod room_settings;
#[path = "../room_upgrade_props.rs"]
mod room_upgrade_props;
#[path = "../same_file.rs"]
mod same_file;
#[path = "../saved_find.rs"]
mod saved_find;
#[path = "../sealed_changes.rs"]
mod sealed_changes;
#[path = "../search.rs"]
mod search;
#[path = "../send.rs"]
mod send;
#[path = "../send_as.rs"]
mod send_as;
#[path = "../send_queue.rs"]
mod send_queue;
#[path = "../session_saving.rs"]
mod session_saving;
#[path = "../several_messages.rs"]
mod several_messages;
#[path = "../several_rooms.rs"]
mod several_rooms;
#[path = "../space_edits.rs"]
mod space_edits;
#[path = "../space_list.rs"]
mod space_list;
#[path = "../space_list_props.rs"]
mod space_list_props;
#[path = "../space_parent.rs"]
mod space_parent;
#[path = "../spaces.rs"]
mod spaces;
#[path = "../still_tried.rs"]
mod still_tried;
#[path = "../storage.rs"]
mod storage;
#[path = "../streams.rs"]
mod streams;
#[path = "../svg_files.rs"]
mod svg_files;
#[path = "../sweep_properties.rs"]
mod sweep_properties;
#[path = "../sync_restart.rs"]
mod sync_restart;
#[path = "../texts.rs"]
mod texts;
#[path = "../threads.rs"]
mod threads;
#[path = "../timeline.rs"]
mod timeline;
#[path = "../timeline_list.rs"]
mod timeline_list;
#[path = "../typed_name.rs"]
mod typed_name;
#[path = "../unread.rs"]
mod unread;
#[path = "../uri_differential.rs"]
mod uri_differential;
#[path = "../verify_direct_room.rs"]
mod verify_direct_room;
#[path = "../vpn_exits.rs"]
mod vpn_exits;
#[path = "../window_layouts.rs"]
mod window_layouts;
