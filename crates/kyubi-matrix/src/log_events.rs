// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The log events `kyubi-matrix` emits, declared once
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#7-log-event-names)):
//! each name is a written-out constant passed through tracing's `name:`
//! argument, and [`EVENTS`] lists every one with its level and the names
//! and JSON types of its fields. A test pins the list. No name and no field
//! carries data, which is what makes the `kyubi logs` outline safe to read.
//!
//! # Which level an event has (D770)
//!
//! The log keeps `info` and above unless its filter says otherwise, so the
//! level decides whether anybody sees an event without having asked for it.
//!
//! | Level | What it is for | Examples |
//! |---|---|---|
//! | `error` | Something stopped or was lost and does not come back by itself: the user has to act | an account does not start; a new login's tokens could not be stored |
//! | `warn` | Something failed, or was not done because that was unsafe, and kyubi goes on or tries again | a page of messages did not load; a layout was not saved |
//! | `info` | An account, a profile, Tor or the encryption changed its state, or the user did something that lasts | an account went offline; a room was joined |
//! | `debug` | A step of the ordinary work, however it was started | a timeline opened; the layout was saved; a read receipt went out |
//! | `trace` | One item of many inside a step | a batch of a list's changes |
//!
//! - **What repeats while kyubi is merely used is `debug`**: what follows
//!   from moving about, typing, scrolling, reading or resizing.
//! - **A failure is never below `warn`.** An event that says how something
//!   ended has two levels, `debug|warn` or `info|warn`, and is emitted
//!   through [`ended!`](crate::log_events::ended). The exception is
//!   what nobody asked for by itself (`account.avatar`, `account.preview`,
//!   `account.text_preview`): servers lose many of them, and the row shows
//!   it.
//! - **A question to the user, or a refusal that the user's own setting or
//!   the room's rules asked for, is no failure.**
//!
//! # What an event says (D771)
//!
//! An event is read by somebody who asks why something happened, and who has
//! only the log. So beside what happened it says what tells one occurrence
//! from another:
//!
//! - **A failure says why**, in the fields `why`, `status` and `code` that
//!   [`Fault`](crate::fault::Fault) gives: `connection_refused` or
//!   `disk_full`, or for an answer of the homeserver its HTTP status and its
//!   Matrix error code. A `reason` or `error` is kyubi's own name for the
//!   failure, and `why` what was beneath it. Never drop an error with
//!   `map_err(|_| ..)` or `let _ = ..` without logging its fault.
//! - **A change says from what and by what**: `from`, `state`, `cause`.
//! - **What is about a room says which**, in `room`: the account's own
//!   number for it ([`RoomKey`](crate::account::rows::RoomKey)), given in
//!   the order the account met its rooms since it started, and never its ID.
//!   An equal number in another account means nothing. An event of several
//!   accounts at once has no `room`.
//! - **What can be slow says how long it took**, in `ms`.
//! - **What does nothing where the user expects something says so.**
//! - **An event has no text beside its fields**: its name says it.
//!
//! Every value is a number, a boolean or a word written out in kyubi's
//! source. The text of an error is none: it can hold a URL, an ID or what a
//! server wrote. A setting's value, a layout's or an account's name and a
//! file's name are none either.
//!
//! `tests/log_events.rs` holds every call to the level and the fields its
//! event declares.

/// One declared event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EventDecl {
    /// The event's name, lowercase and dotted.
    pub name: &'static str,
    /// Its level, by the module's table. An event with two has the usual one
    /// first and a `|` between them.
    pub level: &'static str,
    /// Its fields' names and JSON types.
    pub fields: &'static [(&'static str, &'static str)],
}

/// Emits an event that says how something ended: at the first level where
/// it went well, and at the second where it failed. A tracing event's level
/// is fixed where it is written, so there are two of them.
///
/// ```ignore
/// log_events::ended!(
///     written, debug | warn,
///     name: log_events::ACCOUNT_DRAFTS_WRITTEN,
///     written
/// );
/// ```
#[macro_export]
#[doc(hidden)]
macro_rules! __log_event_ended {
    ($ok:expr, $usual:ident | $failed:ident, name: $($event:tt)+) => {
        if $ok {
            ::tracing::$usual!(name: $($event)+);
        } else {
            ::tracing::$failed!(name: $($event)+);
        }
    };
}
pub use crate::__log_event_ended as ended;

/// The span every task of an account actor runs in; its one field is
/// `acct`, the `acct-id`, never the MXID.
pub const ACCOUNT_SPAN: &str = "account";

/// The actor started: sync and the room list are built. `presence_offline`
/// says whether presence was set offline before the first sync.
pub const ACCOUNT_STARTED: &str = "account.started";
/// The account's state changed, `from` one to another; `cause` is what
/// reported: `sync` the sync service, `sync_answer` an answer to it, `token`
/// a rejected access token, `tor` the account's way through Tor, `server`
/// the check of what the server supports, `restore` the application's start
/// and `stop` the end of the account's actor.
pub const ACCOUNT_STATE_CHANGED: &str = "account.state_changed";
/// The account's sync ended, and why. Said once for each reason until sync
/// works again, since it is tried again and again.
pub const ACCOUNT_SYNC_FAILED: &str = "account.sync_failed";
/// The core armed a start of the account's sync after `ms` milliseconds;
/// `failures` counts the failures since the last sync response (D107).
pub const ACCOUNT_SYNC_RESTART_ARMED: &str = "account.sync_restart_armed";
/// The account's sync was started again; `state` is the account's state
/// when it was (D107).
pub const ACCOUNT_SYNC_RESTARTED: &str = "account.sync_restarted";
/// The core armed a try of the account's kept sends after `ms`
/// milliseconds; `failures` counts the timers armed since a request was
/// last sent (D320).
pub const ACCOUNT_RESEND_ARMED: &str = "account.resend_armed";
/// Every room's send queue was switched on, which sends what a failure
/// kept; `state` is the account's state when it was (D320).
pub const ACCOUNT_SEND_QUEUE_ENABLED: &str = "account.send_queue_enabled";
/// A refreshed session was written.
pub const ACCOUNT_SESSION_PERSISTED: &str = "account.session_persisted";
/// A room's timeline was opened.
pub const ACCOUNT_TIMELINE_OPENED: &str = "account.timeline_opened";
/// An open timeline was built again, because the claims of the modules
/// active for its room changed.
pub const ACCOUNT_TIMELINE_REBUILT: &str = "account.timeline_rebuilt";
/// The SDK reset an open timeline's list (after a limited sync with a gap),
/// and its first screen is filled again; `rows` is how many it kept.
pub const ACCOUNT_TIMELINE_REFILLED: &str = "account.timeline_refilled";
/// An open timeline was closed, because no panel shows its room any more;
/// `generation` is the one its next opening builds its row keys with.
pub const ACCOUNT_TIMELINE_CLOSED: &str = "account.timeline_closed";
/// A room was to be opened and could not be yet: `reason` is `unknown_room`
/// before the account's rooms are there, and `not_joined` for an invitation.
pub const ACCOUNT_TIMELINE_WAITS: &str = "account.timeline_waits";
/// A page of older messages was loaded, in `ms` milliseconds.
pub const ACCOUNT_PAGE_LOADED: &str = "account.page_loaded";
/// A watched room's room-scope settings were resolved (D54); `keys` is how
/// many.
pub const ACCOUNT_ROOM_SETTINGS: &str = "account.room_settings";
/// The account's sealed room settings were read (D146); `outcome` is
/// `missing`, `read` or `unread`.
pub const ACCOUNT_ROOMS_READ: &str = "account.rooms_read";
/// The account's sealed room settings were written, or could not be.
pub const ACCOUNT_ROOMS_WRITTEN: &str = "account.rooms_written";
/// No room key was handed out for the key backup, and some wait (D1421):
/// `keys` is how many, of how many `rooms`, and `unread` whether a room's
/// settings could not be read.
pub const ACCOUNT_BACKUP_KEPT: &str = "account.backup_kept";
/// The account's room keys were saved to a file or taken from one: `act` is
/// `save` or `load`, `keys` how many the file holds, `new` how many of them the
/// account didn't have, and `reason` why it was not done, or `none`.
pub const ACCOUNT_KEY_FILE: &str = "account.key_file";
/// A message could not be queued.
pub const ACCOUNT_SEND_FAILED: &str = "account.send_failed";
/// A verification flow moved on; `step` is its step's name.
pub const ACCOUNT_VERIFICATION_CHANGED: &str = "account.verification_changed";
/// The room subscriptions of running in-room verifications were set;
/// `rooms` counts them.
pub const ACCOUNT_VERIFICATION_ROOMS: &str = "account.verification_rooms";
/// The replies of a verification in a room did not leave at once; the
/// encryption's sync sends them with its next request.
pub const ACCOUNT_REPLIES_LATE: &str = "account.replies_late";
/// The recovery state changed.
pub const ACCOUNT_RECOVERY_CHANGED: &str = "account.recovery_changed";
/// The key-backup state changed.
pub const ACCOUNT_BACKUP_CHANGED: &str = "account.backup_changed";
/// Whether this device is verified by the account's identity changed.
pub const ACCOUNT_DEVICE_CHANGED: &str = "account.device_changed";
/// Recovery was set up, or setting it up failed.
pub const ACCOUNT_RECOVERY_ENABLED: &str = "account.recovery_enabled";
/// A reset of the account's identity moved on; `stage` is the core's name
/// for where it stands.
pub const ACCOUNT_IDENTITY_RESET: &str = "account.identity_reset";
/// The account asked for its own keys again, since its device reads as
/// unverified (D393); `number` counts such requests since the account's
/// start.
pub const ACCOUNT_OWN_KEYS_ASKED: &str = "account.own_keys_asked";
/// The device was signed out for "Remove account" (`Client::logout`); `ok`
/// says whether the server accepted it.
pub const ACCOUNT_SIGNED_OUT: &str = "account.signed_out";
/// A removal began (ST-13 to ST-17); `kind` is `remove` or
/// `forget_locally`, `keep_settings` the user's choice.
pub const ACCOUNT_REMOVAL_BEGAN: &str = "account.removal_began";
/// An account was put in another profile (D242), or its move failed and it
/// stays where it was.
pub const ACCOUNT_MOVED: &str = "account.moved";
/// The accounts of a profile got a new order (D941), or it could not be
/// written and they stay in the old one.
pub const ACCOUNT_ARRANGED: &str = "account.arranged";
/// The accounts of a profile that is renamed or deleted were put in another
/// (D243, D244); `accounts` counts them and `written` is `yes`, `no` or
/// `unknown`.
pub const PROFILE_ACCOUNTS_MOVED: &str = "profile.accounts_moved";
/// A step of a removal was reported done; `step` names it, `ok` says
/// whether it succeeded and `next` is what the core answered: `step`,
/// `finished`, `failed` or `not_running`.
pub const ACCOUNT_REMOVAL_STEP: &str = "account.removal_step";
/// An account was not added; `step` names where it stopped (`seed`, `key`,
/// `client`, `require_tor`, `offers`, `browser`, `login`, `user`, `session`,
/// `registry`, `stopped` or `task`), `failure` what the form says of it and
/// `left` what the homeserver may still hold (`nothing`, `unknown` or
/// `device`).
pub const ACCOUNT_ADD_FAILED: &str = "account.add_failed";
/// What an add that stopped or failed had made was taken back: `signed_out`
/// says whether the server took the logout of the new device, and `undone`
/// whether everything kept here is gone.
pub const ACCOUNT_ADD_UNDONE: &str = "account.add_undone";
/// The tokens a new account's client had refreshed while its identity was
/// made could not be stored.
pub const ACCOUNT_SESSION_UNSAVED: &str = "account.session_unsaved";
/// A login was kept, and the cross-signing identity its account
/// may have needed was not made.
pub const ACCOUNT_IDENTITY_FAILED: &str = "account.identity_failed";
/// The registry's accounts were listed at application start; `accounts`
/// counts them and `starting` those the start schedule holds.
pub const ACCOUNT_RESTORE_LISTED: &str = "account.restore_listed";
/// A restored account did not start; `step` names where it stopped:
/// `seed`, `keys`, `require_tor`, `databases`, `build`, `session` or `actor`; `active`
/// is a profile that was already active.
pub const ACCOUNT_RESTORE_FAILED: &str = "account.restore_failed";
/// A database that was not encrypted was to be moved into an encrypted one
/// (D630). `store` is `state`, `crypto`, `events`, `media` or `other`;
/// `outcome` is `encrypted`, `kept` (it is used as it is in this run) or
/// `shut` (the account does not start); `reason` is what the move failed at,
/// or `none`, and `code` SQLite's or the operating system's number for why,
/// or 0.
pub const ACCOUNT_DATABASE_MOVED: &str = "account.database_moved";
/// A profile was disconnected and its last account has ended (D134);
/// `accounts` counts them.
pub const PROFILE_STOPPED: &str = "profile.stopped";
/// Accounts of a profile that was being activated were to get another VPN
/// exit (D1390): `changed` counts those that did, and `kept` those that had
/// none to change to; `ok` is false where nothing could be read or written.
pub const EXITS_CHANGED: &str = "exits.changed";
/// An exit was drawn for an account or a form; `list` is `mullvad`, `ivpn`
/// or `own`, `found` says whether one was left, and `ok` whether the lists
/// could be read.
pub const EXITS_DRAWN: &str = "exits.drawn";
/// A list of VPN exits was forgotten; `ok` says whether that was written.
pub const EXITS_LIST_FORGOTTEN: &str = "exits.list_forgotten";
/// The user fetched or loaded a list of VPN exits (D1391); `exits` counts
/// the usable ones, and `reason` says why it was not taken, or is `none`.
pub const EXITS_LIST_TAKEN: &str = "exits.list_taken";
/// An invite was sent or failed; `history` says whether it shared history.
pub const ACCOUNT_INVITE_SENT: &str = "account.invite_sent";
/// Something kyubi asked the SDK or the homeserver for failed; `command`
/// names what. An event of the act itself may follow, which says what came
/// of it.
pub const ACCOUNT_COMMAND_FAILED: &str = "account.command_failed";
/// The account's server facts changed and were sent to the UI; the fields
/// count the versions, `unstable_features` flags and capabilities read.
pub const ACCOUNT_SERVER_FACTS: &str = "account.server_facts";
/// A feature module's services started; `module` is its ID, `services`
/// counts them.
pub const ACCOUNT_SERVICES_STARTED: &str = "account.services_started";
/// A feature module's services were stopped; `module` is its ID.
pub const ACCOUNT_SERVICES_STOPPED: &str = "account.services_stopped";
/// The homeserver answered the request that shares a space's place on the
/// rail (D940), or no answer came.
pub const ACCOUNT_SPACE_ORDER_SENT: &str = "account.space_order_sent";
/// A page of a space's hierarchy was asked for under a permit; `ok` says
/// whether the request succeeded, `end` whether the last page is loaded, and
/// `ms` how long the homeserver took.
pub const ACCOUNT_HIERARCHY_PAGED: &str = "account.hierarchy_paged";
/// What the homeserver said of a space's rooms could not be kept for the next
/// time, or not deleted once the space was left (D1440).
pub const ACCOUNT_SPACE_LIST_NOT_KEPT: &str = "account.space_list.not_kept";
/// A thread timeline was opened.
pub const ACCOUNT_THREAD_OPENED: &str = "account.thread_opened";
/// A threaded read receipt was asked for (MSC3771); `public` says which
/// kind, `sent` whether one was sent.
pub const ACCOUNT_THREAD_READ: &str = "account.thread_read";
/// A thread subscription was set by hand (MSC4306).
pub const ACCOUNT_THREAD_SUBSCRIPTION: &str = "account.thread_subscription";
/// A thread command failed; `command` names it and `reason` says why.
pub const ACCOUNT_THREAD_FAILED: &str = "account.thread_failed";
/// A page of a thread list was loaded; `ok` says whether the request
/// succeeded and `end` whether every thread is listed.
pub const ACCOUNT_THREADS_PAGED: &str = "account.threads_paged";
/// The thread memory learnt something; `written` says whether the store
/// took it, and `why` why not.
pub const ACCOUNT_THREAD_MEMORY: &str = "account.thread_memory";
/// The record of when a room's messages came in could not be stored (D709).
pub const ACCOUNT_ARRIVALS_NOT_KEPT: &str = "account.arrivals.not_kept";
/// The stored drafts were asked for; `read` says whether the store could be
/// read.
pub const ACCOUNT_DRAFTS_READ: &str = "account.drafts_read";
/// A draft was stored or taken away; `written` says whether the store took
/// it.
pub const ACCOUNT_DRAFTS_WRITTEN: &str = "account.drafts_written";
/// Whom a room's composer may mention was read; `ok` says whether it could
/// be and `full` whether the homeserver may have been asked.
pub const ACCOUNT_MENTIONABLE_READ: &str = "account.mentionable_read";
/// The UI was told the notification level of every joined room (D500):
/// `rooms` counts them.
pub const ACCOUNT_LEVELS_REPORTED: &str = "account.levels_reported";
/// A timed mute was set or taken off (D340); `written` says whether the
/// store took it.
pub const ACCOUNT_MUTES_KEPT: &str = "account.mutes_kept";
/// The account's sealed mutes could not be read, and count as none;
/// `reason` says whether the store or the seal failed.
pub const ACCOUNT_MUTES_UNREADABLE: &str = "account.mutes_unreadable";
/// The account was put out of a room, or what is kept of that changed
/// (D438); `told` says whether it is a new entry of the inbox.
pub const ACCOUNT_PUT_OUT: &str = "account.put_out";
/// The account's sealed list of the rooms it was put out of could not be
/// read, and counts as empty; `reason` says whether the store or the seal
/// failed.
pub const ACCOUNT_PUT_OUT_UNREADABLE: &str = "account.put_out_unreadable";
/// That list could not be written, and is lost with the session; `why` as
/// in [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_PUT_OUT_UNWRITTEN: &str = "account.put_out_unwritten";
/// Somebody else deleted messages of the account's, which the inbox lists
/// (D1081); `entries` is how many the list has now.
pub const ACCOUNT_OWN_DELETED: &str = "account.own_deleted";
/// The account's sealed list of these could not be read, and counts as empty;
/// `reason` says whether the store or the seal failed.
pub const ACCOUNT_OWN_DELETED_UNREADABLE: &str = "account.own_deleted_unreadable";
/// That list could not be written, and is lost with the session; `why` as in
/// [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_OWN_DELETED_UNWRITTEN: &str = "account.own_deleted_unwritten";
/// The homeserver was asked which rooms the account is in (D438);
/// `answered` says whether it said, and `missing` counts the rooms the
/// client had as joined that it did not name. Why it did not say is in
/// [`ACCOUNT_COMMAND_FAILED`], as `rooms_check`.
pub const ACCOUNT_ROOMS_CHECKED: &str = "account.rooms_checked";
/// A pin or unpin finished (`m.room.pinned_events`); `pin` says which and
/// `changed` whether the pinned list changed.
pub const ACCOUNT_PIN_CHANGED: &str = "account.pin_changed";
/// A pin or unpin was refused; `pin` says which and `reason` why.
pub const ACCOUNT_PIN_FAILED: &str = "account.pin_failed";
/// A room's pinned-events list was sent to the UI; `rows` counts it.
pub const ACCOUNT_PINS_LISTED: &str = "account.pins_listed";
/// The encrypted state of `room` was read, and something of it was new: `taken`
/// counts the events that could be read, `waiting` those whose key is missing
/// and `refused` those that were deleted or don't count.
pub const ACCOUNT_ENCRYPTED_STATE: &str = "account.encrypted_state";
/// The homeserver was asked for the encrypted state of `rooms` rooms; `ok`
/// says whether it answered, and `why`, `status` and `code` why not.
pub const ACCOUNT_ENCRYPTED_STATE_ASKED: &str = "account.encrypted_state_asked";
/// An encrypted state event was decrypted and not taken; `reason` is
/// `other_sender`, `not_state`, `other_state` or `stays_plain`.
pub const ACCOUNT_ENCRYPTED_STATE_REFUSED: &str = "account.encrypted_state_refused";
/// The encrypted state of `room` was sent again. `cause` is `asked`, `turned_on` or
/// `invited`; `outcome` is `done`, `in_part`, `state_not_encrypted` or why it
/// ended. `sent` counts the values that were sent, `locked` those that this
/// device can't read, `not_allowed` those that the account may not change and
/// `refused` those that the homeserver would not take.
pub const ACCOUNT_STATE_RESENT: &str = "account.state_resent";
/// A room's member list was read for the members view; `members` counts
/// it.
pub const ACCOUNT_MEMBERS_LISTED: &str = "account.members_listed";
/// A room's member list could not be read; `reason` says why.
pub const ACCOUNT_MEMBERS_FAILED: &str = "account.members_failed";
/// The members view found a member's joined direct room to open.
pub const ACCOUNT_MEMBER_CHAT_FOUND: &str = "account.member_chat_found";
/// The members view found no direct room of a member's to open; `reason`
/// a written-out word.
pub const ACCOUNT_MEMBER_CHAT_REFUSED: &str = "account.member_chat_refused";
/// The user agreed to a new direct chat with a member; `ok` whether the
/// direct room was created.
pub const ACCOUNT_MEMBER_CHAT_STARTED: &str = "account.member_chat_started";
/// A preview of a room the account is not in opened or did not; `outcome`
/// is `found`, `joined` where the account is in the room already,
/// `no_such_room` or `failed`.
pub const ACCOUNT_ROOM_PREVIEW_OPENED: &str = "account.room_preview_opened";
/// A preview asked the homeserver for something; `what` is `summary`,
/// `newest` or `older`.
pub const ACCOUNT_ROOM_PREVIEW_ASKED: &str = "account.room_preview_asked";
/// A preview's request ended; `outcome` is `answered`, `refused` or
/// `failed`.
pub const ACCOUNT_ROOM_PREVIEW_ANSWERED: &str = "account.room_preview_answered";
/// The user joined a room from its preview, or the homeserver refused.
pub const ACCOUNT_ROOM_PREVIEW_JOINED: &str = "account.room_preview_joined";
/// The person panel asked the homeserver, or something that lets nothing
/// out happened; `profile`, `mutual` and `devices` say which requests go
/// out (PV-1 to PV-4).
pub const ACCOUNT_PERSON_ASKED: &str = "account.person_asked";
/// An account's turn came to ask its homeserver about a person that a panel
/// of another account of its profile shows (D442); `rooms` and `names` say
/// which requests go out (PV-21, PV-22).
pub const ACCOUNT_PERSON_LOOKED: &str = "account.person_looked";
/// One of the person panel's requests ended; `what` is `profile`,
/// `mutual_rooms`, `devices` or `device_names`, `outcome` how.
pub const ACCOUNT_PERSON_ANSWERED: &str = "account.person_answered";
/// The account blocked a device of a person, or lifted its block (D444), or
/// could not; `act` is `block` or `unblock`, or `block_all` or `unblock_all`
/// for the person with all their devices (D1301). `outcome` is `done`,
/// `needs_turn` or why not.
pub const ACCOUNT_PERSON_BLOCKED: &str = "account.person_blocked";
/// A search ended a run; `scope` is `room` or `account`, `looked` counts the
/// messages looked through, `found` those found and `unreadable` those the
/// account could not decrypt. The query is never logged.
pub const ACCOUNT_SEARCH_RUN: &str = "account.search_run";
/// A search loaded older messages of its room; `pages` counts the pages
/// asked of the homeserver, `brought` says whether one held a message to
/// search, and `ok` whether none failed.
pub const ACCOUNT_SEARCH_OLDER: &str = "account.search_older";
/// A search could not go on; `stage` is `room` (the account knows no such
/// room), `read` (the message index, which logs what was wrong with it) or
/// `older`, and `why` as in [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_SEARCH_FAILED: &str = "account.search_failed";
/// The message index was opened (D890); `outcome` is `kept`, `new` for the
/// account's first, or `anew` where the one kept was of another version or
/// could not be read and gave way to an empty one.
pub const MESSAGE_INDEX_OPENED: &str = "message_index.opened";
/// The message index could not be used; `stage` is `open`, `rooms` (which
/// rooms it holds), `mark`, `unmark` or `miss` (noting that a room is written
/// to), `write`, `synced` (what a sync brought), `page` (what was fetched),
/// `lines` (what is missing), `keys`, `keep` (the rooms it holds nothing of),
/// `stored` (the event cache's store) or `read`, and `why` as in
/// [`ACCOUNT_COMMAND_FAILED`].
pub const MESSAGE_INDEX_FAILED: &str = "message_index.failed";
/// The account's run ended (D893); `orderly` says whether the message index
/// took in all that its syncs brought. If not, the next start asks for the
/// newest messages of each room.
pub const MESSAGE_INDEX_ENDED: &str = "message_index.ended";
/// How the fetching of the account's old messages stands now (D893):
/// `stands` is `unasked` (nobody chose how far back), `fetches`, `paused`,
/// `offline`, `full` (no space is left for them) or `done`.
pub const HISTORY_STANDS: &str = "history.stands";
/// A request for old messages was answered after `ms`; `done` says
/// whether the answer could be used.
pub const HISTORY_FETCHED: &str = "history.fetched";
/// So many of the old messages that were fetched, of so many rooms, have a
/// key that is not here (D1432). Said once for all that came since the last
/// time: when the fetching ends, rests or is paused, and when the account
/// stops.
pub const HISTORY_NO_KEY: &str = "history.no_key";
/// A request for old messages failed; `why`, and `status` and `code` where
/// the homeserver answered.
pub const HISTORY_REFUSED: &str = "history.refused";
/// An event-focused timeline opened (D68); `context` is how many events
/// of context were asked for around the event.
pub const ACCOUNT_FOCUS_OPENED: &str = "account.focus_opened";
/// The account's homeserver was asked for a message that a reply or a draft
/// answers and this device does not hold; `by` is `turn` (it is on screen)
/// or `press` (the user asked again).
pub const ACCOUNT_QUOTE_ASKED: &str = "account.quote_asked";
/// The homeserver answered that; `answer` is `readable`, `undecryptable`,
/// `deleted`, `refused` or `failed`.
pub const ACCOUNT_QUOTE_ANSWERED: &str = "account.quote_answered";
/// An event-focused timeline could not open; `stage` is `target` (the
/// event could not be resolved) or `build` (the SDK could not build it).
pub const ACCOUNT_FOCUS_FAILED: &str = "account.focus_failed";
/// The homeserver took a report; `subject` is `room`, `event` or `user`.
/// The reason the user typed is never logged.
pub const ACCOUNT_REPORT_SENT: &str = "account.report_sent";
/// A report was refused; `subject` says what it named and `error` why.
pub const ACCOUNT_REPORT_FAILED: &str = "account.report_failed";
/// The device was renamed to a name the user chose; `confirmed` says
/// whether it was one the check flagged and the user sent anyway. The
/// name is never logged.
pub const ACCOUNT_DEVICE_RENAMED: &str = "account.device_renamed";
/// A device's name is gone, as the user asked (D545); `outcome` says what
/// is left: `no_name` or `blank`, or `had_no_name` or `was_blank` where
/// nothing was sent.
pub const ACCOUNT_DEVICE_NAME_REMOVED: &str = "account.device_name_removed";
/// A device's name was to be taken away, and is not known to be gone;
/// `error` says why: `still_named`, `not_sent` or `unknown`.
pub const ACCOUNT_DEVICE_NAME_NOT_REMOVED: &str = "account.device_name_not_removed";
/// A rename was refused or failed; `error` says why (`flagged` for a name
/// the check flagged that the user has not confirmed).
pub const ACCOUNT_DEVICE_RENAME_FAILED: &str = "account.device_rename_failed";
/// The homeserver was asked what it has of the account, for the privacy
/// dashboard; each field says whether that part was answered (D591).
pub const ACCOUNT_EXPOSURE_CHECKED: &str = "account.exposure_checked";
/// The time zone was to be taken off the profile; `ok` says whether it was.
pub const ACCOUNT_TIME_ZONE_CLEARED: &str = "account.time_zone_cleared";
/// The account's devices were asked for; `ok` says whether the homeserver
/// answered and `devices` how many there are.
pub const ACCOUNT_DEVICES_LISTED: &str = "account.devices_listed";
/// Signing devices out, or deactivating the account, came to a stage; `deed`
/// says which of the two, `stage` which stage.
pub const ACCOUNT_DEED: &str = "account.deed";
/// An account was stopped to start again on another connection or on new Tor
/// circuits; `changed` says which, `written` whether the registry took the
/// change and `started` whether the account starts again.
pub const ACCOUNT_REROUTED: &str = "account.rerouted";
/// An account was stopped to rest, or connected after a rest; `act` says
/// which and on whose word (`paused_by_hand`, `paused_by_itself`,
/// `connected`), `written` whether the registry holds it.
pub const ACCOUNT_RESTED: &str = "account.rested";
/// The room list's room subscriptions were set; `rooms` counts them
/// (in-room verifications and open timelines).
pub const ACCOUNT_ROOMS_SUBSCRIBED: &str = "account.rooms_subscribed";
/// The commands of a room's bots were given to the UI; `commands` counts
/// them.
pub const ACCOUNT_BOT_COMMANDS: &str = "account.bot_commands";
/// The homeserver was asked for the commands described in a room, or for the
/// member events of the bots that described them, which `bots` counts; `ok`
/// says whether it answered, and `why`, `status` and `code` why not.
pub const ACCOUNT_BOT_COMMANDS_ASKED: &str = "account.bot_commands_asked";
/// A poll command finished; `command` names it (`create`, `respond`,
/// `end`), `ok` says whether the event was queued and `reason` why not.
pub const ACCOUNT_POLL_SENT: &str = "account.poll_sent";
/// A poll's related events were back-filled from `/relations`; `ok` says
/// whether every page loaded and `pages` counts them.
pub const ACCOUNT_POLL_BACKFILLED: &str = "account.poll_backfilled";
/// A back-fill of a poll's related events was started; `by` says what asked
/// for it (`shown`, the poll's row showing first; `wait`, a wait the core
/// gave after a failure; `vote`, a toggle on a failed poll; `return`, a wait
/// given when sync came back) and `run` is the number the poll's watch gave
/// it.
pub const ACCOUNT_POLL_BACKFILL_ASKED: &str = "account.poll_backfill_asked";
/// A failed back-fill is asked for again after `secs` seconds, the wait
/// the core gave for failure number `failure`.
pub const ACCOUNT_POLL_BACKFILL_WAITING: &str = "account.poll_backfill_waiting";
/// Sync came back, and a poll whose back-fill is not complete is asked for
/// again after `secs` seconds, the wait the core gave it.
pub const ACCOUNT_POLL_RETURN_WAITING: &str = "account.poll_return_waiting";
/// The operating system gave no seed for the wait after failure number
/// `failure` (0 for the wait given when sync came back), so none was armed:
/// only a vote, or the next return of sync, asks for the back-fill again.
pub const ACCOUNT_POLL_BACKFILL_UNSEEDED: &str = "account.poll_backfill_unseeded";
/// An event the push rules flagged was not reported for a desktop
/// notification; `reason` is `settings_gone`, `setting_unread` or
/// `level_unread`.
pub const ACCOUNT_NOTIFICATION_SKIPPED: &str = "account.notification_skipped";
/// A room whose sync answer was cut short was asked for what it missed
/// (D432): `flagged` is how many of the missed events the push rules flag,
/// `failed` whether a request failed or took too long, `why`, `status` and
/// `code` with what, as in [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_MISSED_ASKED: &str = "account.missed_asked";
/// A room was looked through for messages that waited before the session
/// started (D434): `found` is how many wait, `requests` how many were made,
/// `failed` whether the last one did, `further` whether older messages may
/// wait still. `why`, `status` and `code` are as in
/// [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_LOOKED: &str = "account.looked";
/// An open timeline was loaded back to an event the UI goes to (D435);
/// `found` is whether it holds the event now, and `ms` how long that took.
pub const ACCOUNT_EVENT_REACHED: &str = "account.event_reached";
/// Kyubi's toast history was cleared on Windows (D62), on exit or because
/// notifications were turned off; `ok` says whether Windows took it.
pub const NOTIFICATIONS_HISTORY_CLEARED: &str = "notifications.history_cleared";
/// The request of an automatic read receipt or typing notice went out under
/// the core's permit (D11, D61); `kind` is `read`, `typing` or
/// `typing_stop`, `thread` whether a read receipt was for a thread's
/// timeline, and `public` whether it was public: a private one goes to the
/// homeserver alone.
pub const ACCOUNT_RECEIPT_SENT: &str = "account.receipt_sent";
/// No request was needed for an automatic read receipt or typing notice:
/// the receipt would not have moved on, or typing notices are off for the
/// room, or none was on to end. `kind` and `thread` as for
/// `account.receipt_sent`.
pub const ACCOUNT_RECEIPT_NOT_NEEDED: &str = "account.receipt_not_needed";
/// How far the account has read a room, or a thread of it where `thread`
/// says so, was kept on this computer: `privacy.receipts.send` lets no
/// receipt go out (D522).
pub const ACCOUNT_RECEIPT_KEPT: &str = "account.receipt_kept";
/// A command was refused because its room or account is read-only
/// (`composer.read_only`, D350); `act` names what it would have done and
/// `reason` is `read_only` or `setting_unread`; or because a member's
/// identity changed (D871), with `identity_broken`, `verification_lapsed` or
/// `identity_unread`.
pub const ACCOUNT_ACT_HELD_BACK: &str = "account.act_held_back";
/// What an opened room says of its members' identities changed (D870);
/// `change` is `reset`, `broken`, `lapsed` or `none`.
pub const ACCOUNT_IDENTITY_NOTICE: &str = "account.identity_notice";
/// The user settled what was said of an identity (D870, D873); `what` is
/// `remembered`, `withdrawn`, `owed`, or `own_noted` for the account's own.
pub const ACCOUNT_IDENTITY_SETTLED: &str = "account.identity_settled";
/// Whether an identity changed could not be read; `what` names which
/// reading failed: `member`, `identity`, `own` (the account's own, or whose
/// verification is owed), `blocks` (whom the account blocks) or `list` (whom the SDK follows).
pub const ACCOUNT_IDENTITY_UNREAD: &str = "account.identity_unread";
/// The account's own identity was replaced by one this device does not
/// trust (D872), or no longer is.
pub const ACCOUNT_OWN_IDENTITY: &str = "account.own_identity";
/// Kyubi's own answer about trust differs from matrix-sdk's, which alone says
/// yes (D1414); nothing is held back by it yet. `what` is `own` (the account's
/// identity), `comparison`, `person`, `device`, `backup` or `sender`, `reason`
/// the core's reason, and `number` how many such things differ since the last
/// such record. Each is said once in a run.
pub const ACCOUNT_TRUST_DIFFERS: &str = "account.trust_differs";
/// The two answers agree; `what` names what was looked at (`person` with their
/// devices, `devices`, or as above), and `number` how many.
pub const ACCOUNT_TRUST_AGREES: &str = "account.trust_agrees";
/// Kyubi's record of the account's keys, or what it is compared with, could
/// not be read or written; `step` is `read`, `write`, `first_look`,
/// `identity`, `devices`, `backup` or `account_data`.
pub const ACCOUNT_TRUST_FAILED: &str = "account.trust_failed";
/// The emoji of a comparison are not those the user saw (KV-26), and the
/// verification was cancelled.
pub const ACCOUNT_EMOJI_CHANGED: &str = "account.emoji_changed";
/// An automatic read receipt or typing notice failed; `kind` as for
/// `account.receipt_sent`, or `not_own` for a permit that names another
/// account; `reason` a written-out word.
pub const ACCOUNT_RECEIPT_FAILED: &str = "account.receipt_failed";
/// A room was marked read from a list, its threads too (D431); `public` as
/// for `account.receipt_sent`, and `false` where none went out for the room.
pub const ACCOUNT_ROOM_MARKED_READ: &str = "account.room_marked_read";
/// Marking a room read failed; `reason` is `request`, or `no_event` where
/// the account holds no event of the room to name.
pub const ACCOUNT_ROOM_MARK_FAILED: &str = "account.room_mark_failed";
/// What another account of the profile has read could not be counted as read
/// in this one (D1249); `reason` is `store` where it could not be kept here, or
/// `request` where the homeserver was not told.
pub const ACCOUNT_READ_TOGETHER_FAILED: &str = "account.read_together_failed";
/// An avatar the UI asked for was loaded, held back or not loaded;
/// `outcome` is `loaded`, `held`, `failed` or `refused` (bytes that are no
/// image kyubi decodes).
pub const ACCOUNT_AVATAR: &str = "account.avatar";
/// The preview of an image the UI asked for was loaded, held back or not
/// loaded; `outcome` is `loaded`, `held` (until a click), `too_large`,
/// `failed` or `refused` (bytes that are no image kyubi decodes).
pub const ACCOUNT_PREVIEW: &str = "account.preview";
/// An animated image was to play; `outcome` is `playing`, `still` (it does
/// not move), `held` (until a press), `too_large` or `failed`.
pub const ACCOUNT_ANIMATION: &str = "account.animation";
/// The beginning of a text file the UI asked for was loaded or not;
/// `outcome` is `loaded`, `not_loaded` (only when it is opened), `held`,
/// `too_large`, `not_text` or `failed`.
pub const ACCOUNT_TEXT_PREVIEW: &str = "account.text_preview";
/// The store took the counts of the reactions the account sent, or deleted
/// them (D516).
pub const ACCOUNT_REACTION_USES_WRITTEN: &str = "account.reaction_uses_written";
/// The store did not take those counts, or did not delete them; `why` as in
/// [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_REACTION_USES_FAILED: &str = "account.reaction_uses_failed";
/// A room's image packs were read from the account's store; `packs` counts
/// them.
pub const ACCOUNT_IMAGE_PACKS: &str = "account.image_packs";
/// The homeserver was asked for the older-named image packs; `rooms` counts
/// the rooms asked about and `ok` says whether it answered; `why`, `status`
/// and `code` as in [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_IMAGE_PACKS_ASKED: &str = "account.image_packs_asked";
/// A message's file was fetched to be saved, or not; `outcome` is
/// `fetched`, `held` (by the room's media settings) or `failed`.
pub const ACCOUNT_FILE: &str = "account.file";
/// A fetched file was written where the user chose, or not; `outcome` is
/// `saved`, `no_room_for_mark` (saved on a file system that cannot hold the
/// system's mark of a file from the internet), `unmarked` (saved where it
/// could, and the system refused), `exists`, `no_folder`, `not_allowed`,
/// `full` or `failed`. `code` is the system's error number, or -1.
pub const ACCOUNT_FILE_SAVED: &str = "account.file_saved";
/// A message's file was fetched to be played, or not; `outcome` is `here` (it
/// was in the account's store), `whole`, `altered`, `too_large`, `lost` (its
/// rest didn't come), `left` (nobody plays it any more), `held` (by the room's
/// media settings) or `failed`.
pub const ACCOUNT_FILE_PLAYED: &str = "account.file_played";
/// An image or a text was fetched for the media viewer, or not; `outcome` is
/// as `account.preview`'s or `account.text_preview`'s.
pub const ACCOUNT_FILE_VIEWED: &str = "account.file_viewed";
/// The schemas a text editor reads beside the settings and keymap files
/// could not be written at the start; `why` says what it failed at.
pub const CONFIG_SCHEMAS_NOT_WRITTEN: &str = "config.schemas_not_written";
/// Sealed settings that an earlier run gave out as text, and could not
/// delete, are still there (D622).
pub const CONFIG_TEXTS_NOT_DELETED: &str = "config.texts_not_deleted";
/// The system reports no changes of the accounts' sealed settings, so what
/// another program changes of them counts from the next start (D623).
pub const CONFIG_SEALED_NOT_WATCHED: &str = "config.sealed_not_watched";
/// A message's file was looked at for what it gives away, or not; `outcome`
/// is `not_looked`, `waits` (an own picture that will be downloaded),
/// `not_here`, `not_read` (a type kyubi does not read) or `read`. What it
/// gives away is never said.
pub const ACCOUNT_FILE_LOOKED_AT: &str = "account.file_looked_at";
/// An own picture was downloaded to be looked at; `outcome` is `fetched`,
/// `too_large` or `failed`, and `why`, `status` and `code` are as in
/// [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_OWN_PICTURE_FETCHED: &str = "account.own_picture_fetched";
/// A check of the account's older pictures that the user started has ended
/// (D584): how many it had left, and whether the user stopped it.
pub const ACCOUNT_OLDER_PICTURES_CHECKED: &str = "account.older_pictures_checked";
/// The system reports no changes of the settings and keymap files (`of` is
/// `settings`) or of the themes (`themes`), so they are read at the start
/// alone; `some` says whether those of one folder are still watched, and
/// `why` why the first that is not is not: `file_not_found`,
/// `permission_denied`, `too_many_watches`, `too_many_open`, `not_started`,
/// `io`, `other`, or `nothing_to_watch` where no folder was named.
pub const CONFIG_FILES_NOT_WATCHED: &str = "config.files_not_watched";
/// The bundled typefaces could not be given to the text system, so the
/// platform's own are drawn; `count` is how many font files there are.
pub const UI_FONTS_NOT_LOADED: &str = "ui.fonts_not_loaded";
/// Windows refused to draw anything behind a see-through window, which then
/// is black there; `code` is the system's error number, or -1.
pub const UI_BACKDROP_REFUSED: &str = "ui.backdrop_refused";
/// A space's child was added or removed under the core's permit; `add`
/// says which, `ok` whether the SDK's edit succeeded.
pub const ACCOUNT_SPACE_EDITED: &str = "account.space_edited";
/// A Matrix link in a message was found among what the account holds, and
/// the UI opens what it names.
pub const ACCOUNT_LINK_OPENED: &str = "account.link_opened";
/// A Matrix link opens nothing; `reason` a written-out word.
pub const ACCOUNT_LINK_REFUSED: &str = "account.link_refused";
/// A Matrix link names a room the account has not joined, or a user it has
/// no direct room with: the UI asks the user; `ask` is `join` or `chat`.
pub const ACCOUNT_LINK_ASKED: &str = "account.link_asked";
/// The user followed a link to a person, whose view opens (D714); `ok`
/// whether the link's user ID is one.
pub const ACCOUNT_LINK_PERSON: &str = "account.link_person";
/// A joined room claims a link's alias, so the homeserver was asked which
/// room the alias names; `ok` whether it answered, and `why`, `status` and
/// `code` as in [`ACCOUNT_COMMAND_FAILED`] where not.
pub const ACCOUNT_LINK_ALIAS_RESOLVED: &str = "account.link_alias_resolved";
/// The user confirmed a link's join; `ok` whether the homeserver let the
/// account join.
pub const ACCOUNT_LINK_JOINED: &str = "account.link_joined";
/// The user confirmed a link's chat; `ok` whether the direct room was
/// created.
pub const ACCOUNT_LINK_CHAT_STARTED: &str = "account.link_chat_started";
/// The user created a room or a space from the navigator (D177); `space`
/// says which, `outcome` is `created`, `created_unnamed` where its encrypted
/// name didn't go out (D1093), or why it is not.
pub const ACCOUNT_ROOM_CREATED: &str = "account.room_created";
/// The user answered an invitation, asked to leave a room or withdrew a
/// request to join (D280); `ask` says which, `outcome` is `joined`, `left`,
/// `asks` (the leave question) or why nothing changed.
pub const ACCOUNT_MEMBERSHIP_CHANGED: &str = "account.membership_changed";
/// The account's homeserver was asked about a room the account may ask to
/// join (D740); `outcome` is how the account gets in (`ask`, `join`, `open`,
/// `invitation`, `waiting`, `barred`, `closed`) or why that is not known.
pub const ACCOUNT_WAY_IN_READ: &str = "account.way_in_read";
/// The account asked to join a room (D740); `outcome` is `asked`, or why
/// nothing was asked.
pub const ACCOUNT_KNOCKED: &str = "account.knocked";
/// A room's older messages were to be given to somebody in it (D1100);
/// `outcome` is `sent`, `asks` (a question first) or why nothing went.
pub const ACCOUNT_HISTORY_SHARED: &str = "account.history_shared";
/// Somebody's bundle of room keys was found (D1101): whether the account has
/// reason to hear from them, and how many offers it remembered before and
/// after.
pub const ACCOUNT_HISTORY_OFFERED: &str = "account.history_offered";
/// The user took an offer (D1101), or it was taken without being `asked`
/// for (D1107); `outcome` is `taken`, `show_again` or why
/// it was not taken.
pub const ACCOUNT_HISTORY_TAKEN: &str = "account.history_taken";
/// An invitation to a space was noted with the rooms to share ahead (D1105):
/// how many, and whether there was a place for it.
pub const ACCOUNT_HISTORY_NOTED: &str = "account.history_noted";
/// One room's keys were to go to people who are invited to its space, or who
/// joined it (`after`; D1104, D1106); `outcome` is `sent`, `never`, `stopped`
/// or why nothing went now.
pub const ACCOUNT_HISTORY_AHEAD: &str = "account.history_ahead";
/// The people who ask to join a room were read (D742); `total` counts those
/// the account may answer and `listed` those the window gets. Where that
/// failed, `why`, `status` and `code` are as in [`ACCOUNT_COMMAND_FAILED`].
pub const ACCOUNT_REQUESTS_READ: &str = "account.requests_read";
/// The account's own request to join a room came to an end (D741);
/// `outcome` says how.
pub const ACCOUNT_REQUEST_ANSWERED: &str = "account.request_answered";
/// The user acted on a person in a room (D470); `act` says how, `outcome`
/// is `done` or why nothing was done.
pub const ACCOUNT_PERSON_MODERATED: &str = "account.person_moderated";
/// Rooms were read for the messages of a command that deletes them (D467):
/// `rooms` of them, `missed` of which could not be read to the end, and in
/// all `read` events, of which `found` are to go.
pub const ACCOUNT_MESSAGES_SEARCHED: &str = "account.messages_searched";
/// The member events of rooms were read for who came in lately (D1262):
/// `rooms` of them, `missed` of which could not be read, and in all `read`
/// events, by which `found` came in and of `unclear` it is not known.
pub const ACCOUNT_ARRIVALS_READ: &str = "account.arrivals_read";
/// The user deleted several messages (D468): `asked` for, `done` and
/// `failed`; the rest was refused or not sent.
pub const ACCOUNT_MESSAGES_DELETED: &str = "account.messages_deleted";
/// The user changed the name or the picture they have in one room (D469);
/// `what` says which, `accounts` whether back to the account's own,
/// `outcome` is `done`, `same` or why nothing was changed.
pub const ACCOUNT_OWN_MEMBER_CHANGED: &str = "account.own_member_changed";
/// The user acted on one of several messages (D1011); `act` says how,
/// `outcome` is `done` or why nothing was done.
pub const ACCOUNT_MESSAGE_ACTED: &str = "account.message_acted";
/// The user changed what a room is set to (D471); `edit` says what,
/// `outcome` is `done` or why nothing was changed.
pub const ACCOUNT_ROOM_EDITED: &str = "account.room_edited";
/// A step of a room's upgrade ended (D1266); `step` is `upgrade` or `space`,
/// `outcome` is `replaced`, `placed` or why it was not done. The invitations
/// are [`ACCOUNT_PERSON_MODERATED`].
pub const ACCOUNT_ROOM_UPGRADED: &str = "account.room_upgraded";
/// What a room is set to was read for the Manage view; `outcome` is `read`
/// or why it could not be.
pub const ACCOUNT_ROOM_ADMIN_READ: &str = "account.room_admin_read";
/// What several rooms are set to was read for their page; `rooms` says how
/// many were, `unread` how many of them the account is not in any more.
pub const ACCOUNT_SEVERAL_ROOMS_READ: &str = "account.several_rooms_read";
/// A row's permalink was written for the UI to copy.
pub const ACCOUNT_PERMALINK_WRITTEN: &str = "account.permalink_written";
/// A row has no permalink; `reason` a written-out word.
pub const ACCOUNT_PERMALINK_REFUSED: &str = "account.permalink_refused";

/// `key_pool.enabled` changed for a profile.
pub const KEY_POOL_ENABLED: &str = "key_pool.enabled";
/// An open timeline showed a row the account could not decrypt;
/// `eligible` is whether the core's `SeenRows::sight` took the row up.
pub const KEY_POOL_ROW_SEEN: &str = "key_pool.row_seen";
/// A candidate answered a pooled decryption; `answer` names the outcome.
pub const KEY_POOL_ANSWERED: &str = "key_pool.answered";
/// A candidate decrypted a row; `shown` is the core's `show_pooled`.
pub const KEY_POOL_SETTLED: &str = "key_pool.settled";
/// No candidate's decryption is shown for a row; `asked` counts the
/// candidates asked.
pub const KEY_POOL_UNANSWERED: &str = "key_pool.unanswered";
/// The account received room keys; `keys` counts them and `retried` the
/// waiting rows the core asks it for again.
pub const KEY_POOL_KEYS_RECEIVED: &str = "key_pool.keys_received";
/// Whether the account's own client may be read changed, which the pool
/// handles as a lag of its room-key stream (KS-45); `permit` is the new
/// answer and `rows` counts the account's own rows read again.
pub const KEY_POOL_LAG: &str = "key_pool.lag";
/// The account asked its own key backup for one session's key (KS-42);
/// `outcome` names how that ended.
pub const BACKUP_KEY_FETCHED: &str = "backup.key_fetched";
/// The account's own client was asked about a row of its own; `permit`
/// is whether it was read under an `OwnReadPermit`, and `answer` names
/// what it gave.
pub const KEY_POOL_OWN_READ: &str = "key_pool.own_read";

/// The startup duplicate check dropped a feature-module registration in a
/// release build; `dropped` and `kept` name the two registrations by the
/// module ID and the name kyubi's code declares, never a Matrix
/// identifier. `kyubi` emits it; it is declared here with the others.
pub const FEATURES_DUPLICATE: &str = "features.duplicate";
/// On Windows, the data directory was moved out of the roaming folder, or
/// something is still there (D792); `moved` is whether this start moved
/// anything, `behind` what is left: `nothing`, `in_use`, `old`, `aside` or
/// `copied`. `kyubi` emits it; it is declared here with the others.
pub const DATA_MOVE: &str = "data.move";
/// An attachment went through the processing step, or could not:
/// `outcome` is what the step did or why it stopped, `findings` how many
/// kinds of thing the parse of what would be uploaded found.
pub const ACCOUNT_ATTACHMENT_PREPARED: &str = "account.attachment_prepared";
/// The windows' saved layouts were read at start (D110); `outcome` is
/// `none`, `read`, `set_aside`, `failed` (not read, or not set aside) or
/// `no_registry` (the accounts were not listed).
pub const LAYOUT_READ: &str = "layout.read";
/// The windows' one writer carried out a write; `outcome` is `written`,
/// `failed` or `refused` (a set-aside before it failed), and `superseded`
/// counts the earlier writes it replaced.
pub const LAYOUT_WRITTEN: &str = "layout.written";
/// The set-aside copies of the windows' saved layouts were deleted, after
/// an account's removal; `ok` whether every one was, `copies` how many.
pub const LAYOUT_REJECTED_CLEARED: &str = "layout.rejected_cleared";
/// The windows' saved layouts were set aside as a `rejected-<n>` copy;
/// `reason` is `unreadable`, `unparsed` or `not_as_written`, `ok` whether
/// the file is out of the way and `copy` whether there was one to move.
pub const LAYOUT_SET_ASIDE: &str = "layout.set_aside";
/// A window's layout was restored from the saved file; `case` is the
/// core's case, `rejected` how many regions were replaced,
/// `dropped_panels` how many panels the core dropped (their account is not
/// at home), `dropped_links` how many links, `waiting` how many room and
/// thread panels wait for their account's answer, and `kept` how many
/// other panels were kept as written, as placeholders.
pub const LAYOUT_RESTORED: &str = "layout.restored";
/// One account answered which of a restored layout's rooms it still has;
/// `revived` counts its panels shown again, `closed` those closed because
/// it no longer has their room, and `waiting` its thread panels that wait
/// for the threads feature.
pub const LAYOUT_ACCOUNT_FOUND: &str = "layout.account_found";
/// A layout the profile keeps under a name was opened (D480); `rooms` is
/// whether it has its rooms, `panels` counts the panels it opened with and
/// `dropped` those the core dropped. Never its name.
pub const LAYOUT_OPENED: &str = "layout.opened";
/// The workspace was kept as a layout under a name (D480); `rooms` is whether
/// it keeps its rooms and `panels` counts its panels. Never its name.
pub const LAYOUT_KEPT: &str = "layout.kept";
/// A save is ready to be written; `panels` counts its panels and
/// `unnamed` those saved by their view alone, whose context could not be
/// named.
pub const LAYOUT_SAVE_PREPARED: &str = "layout.save_prepared";
/// No save was made; `reason` is a written-out word.
pub const LAYOUT_SAVE_SKIPPED: &str = "layout.save_skipped";
/// A dictionary for spell checking could not be used (D1383); `reason` is a
/// written-out word. Never which, as it may be a file of the user's.
pub const DICTIONARY_NOT_READ: &str = "dictionary.not_read";
/// The window opened in its profile's saved state (D121): `state` is
/// `windowed`, `maximized` or `full_screen`, and `moved` whether no display
/// showed enough of its saved bounds, so that it was centred on the main
/// display. Never its bounds or its display.
pub const LAYOUT_WINDOW_PLACED: &str = "layout.window_placed";
/// The machine resumed or its network changed, and every running account
/// was told to try its sync again soon (D107): `cause` is `resumed` or
/// `network_changed`, `accounts` how many actors took the wake.
pub const ACCOUNTS_WOKEN: &str = "accounts.woken";
/// What the operating system granted a release build at its start (D632):
/// that a crash leaves no copy of its memory, that the user's other programs
/// cannot read it, and that no library is loaded from another machine.
/// `kyubi` emits it.
pub const PROCESS_HARDENED: &str = "process.hardened";
/// The system refused to keep kyubi's keys out of its page file (D639); they
/// are kept in ordinary memory of the same kind. `kyubi` emits it, once.
pub const KEYS_NOT_LOCKED: &str = "keys.not_locked";
/// One of kyubi's folders was not the user's alone at the start (D633):
/// `folder` is `config`, `data` or `cache`; `outcome` is `mended`, `exposed`
/// where others can still read it, or `unprotected` where its drive keeps no
/// rights. `kyubi` emits it.
pub const FOLDER_CHECKED: &str = "folder.checked";
/// The log files could not be written, and none is until the setting is
/// turned on again: `os_error` is the system's error code, or -1. `kyubi`
/// emits it.
pub const LOG_FILE_FAILED: &str = "log_file.failed";
/// The window answered nothing for `seconds` or a little longer, and does
/// again (D1160); `reported` says whether there is a report of it. `kyubi`
/// emits it.
pub const WINDOW_FROZE: &str = "window.froze";
/// Kyubi's code panicked at `line` of the source file `file`, a name without
/// its folder (D1160); `reported` says whether there is a report of it. `kyubi`
/// emits it, once for each place.
pub const CODE_PANICKED: &str = "code.panicked";
/// A report of a freeze or a panic could not be written: `os_error` is the
/// system's error code, or -1. `kyubi` emits it.
pub const REPORT_NOT_WRITTEN: &str = "report.not_written";
/// What a move of the keys left behind was seen to (D634): `step` is
/// `put_back` or `deleted` for the old key file, `forgotten` for the
/// keyring's copies, or `failed`. `kyubi` emits it.
pub const KEYS_LEFTOVER: &str = "keys.leftover";
/// Later starts cannot give this kyubi a link from outside (D711): `os_error`
/// is the system's error code, or 0. `kyubi` emits it.
pub const LINKS_WAY_IN_FAILED: &str = "links.way_in_failed";
/// The system's entries of what opens a link were made to agree with the
/// settings (D712), or could not be: what became of `matrix:` links and of
/// `kyubi:` links. `kyubi` emits it.
pub const LINKS_REGISTERED: &str = "links.registered";
/// A link from outside kyubi arrived (D711): `outcome` is `asks`, `waits`
/// until kyubi is unlocked, or `unknown` or `dropped` for one this version
/// does not know. Nothing of the link is told.
pub const LINK_ARRIVED: &str = "links.arrived";
/// The question about a link from outside is over: `outcome` is `opened` or
/// `dismissed`.
pub const LINK_ANSWERED: &str = "links.answered";
/// Something outside kyubi's window, such as the menu of the taskbar's icon,
/// asked for the list of profiles (D1340): `outcome` is `opens`, `stays`
/// where the switcher was open, or `waits` for the passphrase.
pub const PROFILES_WISHED: &str = "profiles.wished";
/// The entry in the menu of the taskbar's icon could not be written (D1341):
/// `os_error` is the system's error code, or 0. `kyubi` emits it.
pub const TASKBAR_MENU_FAILED: &str = "taskbar.menu_failed";
/// Whether the system's own `lock` and its `sleep` are reported, so that kyubi
/// can lock too (D636). `kyubi` emits it.
pub const SESSION_WATCH: &str = "session.watch";
/// The platform's wake reports were registered at startup: `resume` and
/// `network` say whether this platform reports each. `kyubi` emits it.
pub const ACCOUNTS_WAKE_WATCH: &str = "accounts.wake_watch";
/// The platform refused the wake registrations, so accounts wait out their
/// delays after a sleep or a network change: `os_error` is the system's
/// error code, or -1. `kyubi` emits it.
pub const ACCOUNTS_WAKE_WATCH_FAILED: &str = "accounts.wake_watch_failed";

/// A message starts to go to several rooms (D132): `rooms` counts the rooms
/// and threads, `accounts` the accounts it goes through. `kyubi-ui` emits
/// the three events of a broadcast, outside every account's span: a line
/// that named two accounts would link them.
pub const BROADCAST_PLANNED: &str = "broadcast.planned";
/// One of them ended: `outcome` is `sent` or `failed`. `kyubi-ui` emits it.
pub const BROADCAST_STEP: &str = "broadcast.step";
/// All of them ended, or the user stopped them: how many were `sent`,
/// `failed` and `not_reached`. `kyubi-ui` emits it.
pub const BROADCAST_DONE: &str = "broadcast.done";

/// Every event `kyubi-matrix` emits.
pub const EVENTS: &[EventDecl] = &[
    EventDecl {
        name: DATA_MOVE,
        level: "info",
        fields: &[("moved", "boolean"), ("behind", "string")],
    },
    EventDecl {
        name: ACCOUNT_STARTED,
        level: "info",
        fields: &[("presence_offline", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_STATE_CHANGED,
        level: "info",
        fields: &[("from", "string"), ("state", "string"), ("cause", "string")],
    },
    EventDecl {
        name: ACCOUNT_SYNC_FAILED,
        level: "warn",
        fields: &[("why", "string"), ("status", "number"), ("code", "string")],
    },
    EventDecl {
        name: ACCOUNT_SYNC_RESTART_ARMED,
        level: "debug",
        fields: &[("ms", "number"), ("failures", "number")],
    },
    EventDecl {
        name: ACCOUNT_SYNC_RESTARTED,
        level: "debug",
        fields: &[("state", "string")],
    },
    EventDecl {
        name: ACCOUNT_RESEND_ARMED,
        level: "debug",
        fields: &[("ms", "number"), ("failures", "number")],
    },
    EventDecl {
        name: ACCOUNT_SEND_QUEUE_ENABLED,
        level: "debug",
        fields: &[("state", "string")],
    },
    EventDecl {
        name: ACCOUNT_SESSION_PERSISTED,
        level: "debug|error",
        fields: &[("ok", "boolean"), ("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_TIMELINE_OPENED,
        level: "debug",
        fields: &[("room", "number"), ("rows", "number"), ("ms", "number")],
    },
    EventDecl {
        name: ACCOUNT_TIMELINE_REBUILT,
        level: "debug",
        fields: &[("room", "number"), ("generation", "number")],
    },
    EventDecl {
        name: ACCOUNT_TIMELINE_REFILLED,
        level: "debug",
        fields: &[("room", "number"), ("rows", "number")],
    },
    EventDecl {
        name: ACCOUNT_TIMELINE_CLOSED,
        level: "debug",
        fields: &[("room", "number"), ("generation", "number")],
    },
    EventDecl {
        name: ACCOUNT_TIMELINE_WAITS,
        level: "debug",
        fields: &[("room", "number"), ("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_PAGE_LOADED,
        level: "debug",
        fields: &[
            ("room", "number"),
            ("ms", "number"),
            ("reached_start", "boolean"),
        ],
    },
    EventDecl {
        name: ACCOUNT_ROOM_SETTINGS,
        level: "debug",
        fields: &[("keys", "number")],
    },
    EventDecl {
        name: ACCOUNT_BACKUP_KEPT,
        level: "debug",
        fields: &[
            ("keys", "number"),
            ("rooms", "number"),
            ("unread", "boolean"),
        ],
    },
    EventDecl {
        name: ACCOUNT_KEY_FILE,
        level: "info|warn",
        fields: &[
            ("act", "string"),
            ("keys", "number"),
            ("new", "number"),
            ("reason", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_ROOMS_READ,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_ROOMS_WRITTEN,
        level: "debug|warn",
        fields: &[("ok", "boolean"), ("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_SEND_FAILED,
        level: "warn",
        fields: &[
            ("reason", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_VERIFICATION_CHANGED,
        level: "info",
        fields: &[("step", "string")],
    },
    EventDecl {
        name: ACCOUNT_VERIFICATION_ROOMS,
        level: "debug",
        fields: &[("rooms", "number")],
    },
    EventDecl {
        name: ACCOUNT_REPLIES_LATE,
        level: "warn",
        fields: &[("why", "string"), ("status", "number"), ("code", "string")],
    },
    EventDecl {
        name: ACCOUNT_RECOVERY_CHANGED,
        level: "info",
        fields: &[("state", "string")],
    },
    EventDecl {
        name: ACCOUNT_BACKUP_CHANGED,
        level: "info",
        fields: &[("state", "string")],
    },
    EventDecl {
        name: ACCOUNT_DEVICE_CHANGED,
        level: "info",
        fields: &[("state", "string")],
    },
    EventDecl {
        name: ACCOUNT_PERSON_BLOCKED,
        level: "info|warn",
        fields: &[("act", "string"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_IDENTITY_RESET,
        level: "info",
        fields: &[("stage", "string")],
    },
    EventDecl {
        name: ACCOUNT_IDENTITY_NOTICE,
        level: "debug",
        fields: &[
            ("room", "number"),
            ("change", "string"),
            ("people", "number"),
            ("holds", "boolean"),
        ],
    },
    EventDecl {
        name: ACCOUNT_IDENTITY_SETTLED,
        level: "info",
        fields: &[("what", "string")],
    },
    EventDecl {
        name: ACCOUNT_IDENTITY_UNREAD,
        level: "warn",
        fields: &[
            ("what", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_OWN_IDENTITY,
        level: "warn",
        fields: &[("replaced", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_TRUST_DIFFERS,
        level: "info",
        fields: &[
            ("what", "string"),
            ("reason", "string"),
            ("number", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_TRUST_AGREES,
        level: "debug",
        fields: &[("what", "string"), ("number", "number")],
    },
    EventDecl {
        name: ACCOUNT_TRUST_FAILED,
        level: "warn",
        fields: &[
            ("step", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_EMOJI_CHANGED,
        level: "warn",
        fields: &[("step", "string")],
    },
    EventDecl {
        name: ACCOUNT_OWN_KEYS_ASKED,
        level: "debug",
        fields: &[("number", "number")],
    },
    EventDecl {
        name: ACCOUNT_RECOVERY_ENABLED,
        level: "info|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_SIGNED_OUT,
        level: "info|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_MOVED,
        level: "info|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_ARRANGED,
        level: "info|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_REMOVAL_BEGAN,
        level: "info",
        fields: &[("kind", "string"), ("keep_settings", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_REMOVAL_STEP,
        level: "info|warn",
        fields: &[("step", "string"), ("ok", "boolean"), ("next", "string")],
    },
    EventDecl {
        name: ACCOUNT_ADD_FAILED,
        level: "warn",
        fields: &[
            ("step", "string"),
            ("failure", "string"),
            ("left", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_ADD_UNDONE,
        level: "info|warn",
        fields: &[("signed_out", "boolean"), ("undone", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_SESSION_UNSAVED,
        level: "error",
        fields: &[("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_IDENTITY_FAILED,
        level: "warn",
        fields: &[("why", "string"), ("status", "number"), ("code", "string")],
    },
    EventDecl {
        name: ACCOUNT_RESTORE_LISTED,
        level: "info",
        fields: &[("accounts", "number"), ("starting", "number")],
    },
    EventDecl {
        name: PROFILE_ACCOUNTS_MOVED,
        level: "info|warn",
        fields: &[("accounts", "number"), ("written", "string")],
    },
    EventDecl {
        name: PROFILE_STOPPED,
        level: "info",
        fields: &[("accounts", "number")],
    },
    EventDecl {
        name: EXITS_CHANGED,
        level: "info|warn",
        fields: &[("changed", "number"), ("kept", "number"), ("ok", "boolean")],
    },
    EventDecl {
        name: EXITS_DRAWN,
        level: "info|warn",
        fields: &[("list", "string"), ("found", "boolean"), ("ok", "boolean")],
    },
    EventDecl {
        name: EXITS_LIST_FORGOTTEN,
        level: "info|warn",
        fields: &[("list", "string"), ("ok", "boolean")],
    },
    EventDecl {
        name: EXITS_LIST_TAKEN,
        level: "info|warn",
        fields: &[
            ("list", "string"),
            ("exits", "number"),
            ("reason", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_RESTORE_FAILED,
        level: "error|warn",
        fields: &[
            ("step", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_DATABASE_MOVED,
        level: "info|warn",
        fields: &[
            ("store", "string"),
            ("outcome", "string"),
            ("reason", "string"),
            ("code", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_INVITE_SENT,
        level: "info|warn",
        fields: &[("history", "boolean"), ("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_COMMAND_FAILED,
        level: "warn",
        fields: &[
            ("command", "string"),
            ("room", "number"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_SERVER_FACTS,
        level: "debug",
        fields: &[
            ("versions", "number"),
            ("flags", "number"),
            ("capabilities", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_SERVICES_STARTED,
        level: "debug",
        fields: &[("module", "string"), ("services", "number")],
    },
    EventDecl {
        name: ACCOUNT_SERVICES_STOPPED,
        level: "debug",
        fields: &[("module", "string")],
    },
    EventDecl {
        name: ACCOUNT_SPACE_ORDER_SENT,
        level: "debug|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_HIERARCHY_PAGED,
        level: "debug|warn",
        fields: &[("ok", "boolean"), ("end", "boolean"), ("ms", "number")],
    },
    EventDecl {
        name: ACCOUNT_SPACE_LIST_NOT_KEPT,
        level: "warn",
        fields: &[("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_THREAD_OPENED,
        level: "debug",
        fields: &[("room", "number"), ("rows", "number")],
    },
    EventDecl {
        name: ACCOUNT_THREAD_READ,
        level: "debug",
        fields: &[("public", "boolean"), ("sent", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_THREAD_SUBSCRIPTION,
        level: "info",
        fields: &[("subscribed", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_THREAD_FAILED,
        level: "warn",
        fields: &[
            ("command", "string"),
            ("reason", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_THREADS_PAGED,
        level: "debug|warn",
        fields: &[("ok", "boolean"), ("end", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_THREAD_MEMORY,
        level: "debug|warn",
        fields: &[("written", "boolean"), ("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_ARRIVALS_NOT_KEPT,
        level: "warn",
        fields: &[("written", "boolean"), ("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_DRAFTS_READ,
        level: "debug|warn",
        fields: &[("read", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_DRAFTS_WRITTEN,
        level: "debug|warn",
        fields: &[("written", "boolean"), ("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_MENTIONABLE_READ,
        level: "debug|warn",
        fields: &[("ok", "boolean"), ("full", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_LEVELS_REPORTED,
        level: "debug",
        fields: &[("rooms", "number")],
    },
    EventDecl {
        name: ACCOUNT_MUTES_KEPT,
        level: "info|warn",
        fields: &[("written", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_MUTES_UNREADABLE,
        level: "warn",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_PIN_CHANGED,
        level: "info",
        fields: &[("pin", "boolean"), ("changed", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_ENCRYPTED_STATE,
        level: "debug",
        fields: &[
            ("room", "number"),
            ("taken", "number"),
            ("waiting", "number"),
            ("refused", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_ENCRYPTED_STATE_ASKED,
        level: "debug|warn",
        fields: &[
            ("rooms", "number"),
            ("ok", "boolean"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_STATE_RESENT,
        level: "info|warn",
        fields: &[
            ("room", "number"),
            ("cause", "string"),
            ("outcome", "string"),
            ("sent", "number"),
            ("locked", "number"),
            ("not_allowed", "number"),
            ("refused", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_ENCRYPTED_STATE_REFUSED,
        level: "warn",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_PIN_FAILED,
        level: "warn",
        fields: &[
            ("pin", "boolean"),
            ("reason", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_PINS_LISTED,
        level: "debug",
        fields: &[("rows", "number")],
    },
    EventDecl {
        name: ACCOUNT_MEMBERS_LISTED,
        level: "debug",
        fields: &[("members", "number"), ("rest", "string")],
    },
    EventDecl {
        name: ACCOUNT_MEMBERS_FAILED,
        level: "warn",
        fields: &[
            ("reason", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_MEMBER_CHAT_FOUND,
        level: "debug",
        fields: &[("room", "number")],
    },
    EventDecl {
        name: ACCOUNT_MEMBER_CHAT_REFUSED,
        level: "info",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_MEMBER_CHAT_STARTED,
        level: "info|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_PREVIEW_OPENED,
        level: "info",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_PREVIEW_ASKED,
        level: "info",
        fields: &[("what", "string")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_PREVIEW_ANSWERED,
        level: "info",
        fields: &[("what", "string"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_PREVIEW_JOINED,
        level: "info",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_PERSON_ASKED,
        level: "debug",
        fields: &[
            ("profile", "boolean"),
            ("mutual", "boolean"),
            ("devices", "boolean"),
        ],
    },
    EventDecl {
        name: ACCOUNT_PERSON_LOOKED,
        level: "debug",
        fields: &[("rooms", "boolean"), ("names", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_PERSON_ANSWERED,
        level: "debug|warn",
        fields: &[
            ("what", "string"),
            ("outcome", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_SEARCH_RUN,
        level: "debug",
        fields: &[
            ("scope", "string"),
            ("looked", "number"),
            ("found", "number"),
            ("unreadable", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_SEARCH_OLDER,
        level: "debug|warn",
        fields: &[
            ("pages", "number"),
            ("brought", "boolean"),
            ("ok", "boolean"),
        ],
    },
    EventDecl {
        name: ACCOUNT_SEARCH_FAILED,
        level: "warn",
        fields: &[("stage", "string"), ("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_FOCUS_OPENED,
        level: "debug",
        fields: &[("context", "number")],
    },
    EventDecl {
        name: ACCOUNT_QUOTE_ASKED,
        level: "debug",
        fields: &[("by", "string")],
    },
    EventDecl {
        name: ACCOUNT_QUOTE_ANSWERED,
        level: "debug|warn",
        fields: &[("answer", "string")],
    },
    EventDecl {
        name: ACCOUNT_FOCUS_FAILED,
        level: "warn",
        fields: &[
            ("stage", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: MESSAGE_INDEX_OPENED,
        level: "info",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: MESSAGE_INDEX_FAILED,
        level: "warn",
        fields: &[("stage", "string"), ("why", "string")],
    },
    EventDecl {
        name: MESSAGE_INDEX_ENDED,
        level: "debug",
        fields: &[("orderly", "boolean")],
    },
    EventDecl {
        name: HISTORY_STANDS,
        level: "info",
        fields: &[("stands", "string")],
    },
    EventDecl {
        name: HISTORY_FETCHED,
        level: "debug",
        fields: &[("ms", "number"), ("done", "boolean")],
    },
    EventDecl {
        name: HISTORY_NO_KEY,
        level: "info",
        fields: &[("rooms", "number"), ("messages", "number")],
    },
    EventDecl {
        name: HISTORY_REFUSED,
        level: "info",
        fields: &[("why", "string"), ("status", "number"), ("code", "string")],
    },
    EventDecl {
        name: ACCOUNT_REPORT_SENT,
        level: "info",
        fields: &[("subject", "string")],
    },
    EventDecl {
        name: ACCOUNT_REPORT_FAILED,
        level: "warn",
        fields: &[
            ("subject", "string"),
            ("error", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_EXPOSURE_CHECKED,
        level: "debug|warn",
        fields: &[
            ("devices", "boolean"),
            ("profile", "boolean"),
            ("bound", "boolean"),
        ],
    },
    EventDecl {
        name: ACCOUNT_TIME_ZONE_CLEARED,
        level: "info|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_DEVICE_RENAMED,
        level: "info",
        fields: &[("confirmed", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_DEVICE_NAME_REMOVED,
        level: "info",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_DEVICE_NAME_NOT_REMOVED,
        level: "warn",
        fields: &[("error", "string")],
    },
    EventDecl {
        name: ACCOUNT_DEVICE_RENAME_FAILED,
        level: "warn",
        fields: &[
            ("error", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_DEVICES_LISTED,
        level: "debug|warn",
        fields: &[("ok", "boolean"), ("devices", "number")],
    },
    EventDecl {
        name: ACCOUNT_DEED,
        level: "info|warn",
        fields: &[("deed", "string"), ("stage", "string")],
    },
    EventDecl {
        name: ACCOUNT_REROUTED,
        level: "info|warn",
        fields: &[
            ("changed", "boolean"),
            ("written", "boolean"),
            ("started", "boolean"),
        ],
    },
    EventDecl {
        name: ACCOUNT_RESTED,
        level: "info|warn",
        fields: &[("act", "string"), ("written", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_ROOMS_SUBSCRIBED,
        level: "debug",
        fields: &[("rooms", "number")],
    },
    EventDecl {
        name: ACCOUNT_BOT_COMMANDS,
        level: "debug",
        fields: &[("commands", "number")],
    },
    EventDecl {
        name: ACCOUNT_BOT_COMMANDS_ASKED,
        level: "debug|warn",
        fields: &[
            ("bots", "number"),
            ("ok", "boolean"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_POLL_SENT,
        level: "info|warn",
        fields: &[
            ("command", "string"),
            ("ok", "boolean"),
            ("reason", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_POLL_BACKFILLED,
        level: "debug|warn",
        fields: &[("ok", "boolean"), ("pages", "number")],
    },
    EventDecl {
        name: ACCOUNT_POLL_BACKFILL_ASKED,
        level: "debug",
        fields: &[("by", "string"), ("run", "number")],
    },
    EventDecl {
        name: ACCOUNT_POLL_BACKFILL_WAITING,
        level: "debug",
        fields: &[("secs", "number"), ("failure", "number")],
    },
    EventDecl {
        name: ACCOUNT_POLL_RETURN_WAITING,
        level: "debug",
        fields: &[("secs", "number")],
    },
    EventDecl {
        name: ACCOUNT_POLL_BACKFILL_UNSEEDED,
        level: "warn",
        fields: &[("failure", "number")],
    },
    EventDecl {
        name: ACCOUNT_NOTIFICATION_SKIPPED,
        level: "warn",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_MISSED_ASKED,
        level: "debug|warn",
        fields: &[
            ("flagged", "number"),
            ("failed", "boolean"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_LOOKED,
        level: "debug|warn",
        fields: &[
            ("room", "number"),
            ("found", "number"),
            ("requests", "number"),
            ("failed", "boolean"),
            ("further", "boolean"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_PUT_OUT,
        level: "info",
        fields: &[("told", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_PUT_OUT_UNREADABLE,
        level: "warn",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_PUT_OUT_UNWRITTEN,
        level: "warn",
        fields: &[("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_OWN_DELETED,
        level: "info",
        fields: &[("entries", "number")],
    },
    EventDecl {
        name: ACCOUNT_OWN_DELETED_UNREADABLE,
        level: "warn",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_OWN_DELETED_UNWRITTEN,
        level: "warn",
        fields: &[("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_ROOMS_CHECKED,
        level: "debug|warn",
        fields: &[("answered", "boolean"), ("missing", "number")],
    },
    EventDecl {
        name: ACCOUNT_EVENT_REACHED,
        level: "debug|warn",
        fields: &[("room", "number"), ("found", "boolean"), ("ms", "number")],
    },
    EventDecl {
        name: NOTIFICATIONS_HISTORY_CLEARED,
        level: "debug|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_ACT_HELD_BACK,
        level: "info",
        fields: &[("act", "string"), ("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_RECEIPT_SENT,
        level: "debug",
        fields: &[
            ("kind", "string"),
            ("thread", "boolean"),
            ("public", "boolean"),
        ],
    },
    EventDecl {
        name: ACCOUNT_RECEIPT_KEPT,
        level: "debug",
        fields: &[("thread", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_RECEIPT_NOT_NEEDED,
        level: "debug",
        fields: &[("kind", "string"), ("thread", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_MARKED_READ,
        level: "debug",
        fields: &[("public", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_MARK_FAILED,
        level: "warn",
        fields: &[
            ("reason", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_READ_TOGETHER_FAILED,
        level: "warn",
        fields: &[
            ("reason", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: CONFIG_SCHEMAS_NOT_WRITTEN,
        level: "warn",
        fields: &[("why", "string")],
    },
    EventDecl {
        name: CONFIG_FILES_NOT_WATCHED,
        level: "warn",
        fields: &[("of", "string"), ("some", "boolean"), ("why", "string")],
    },
    EventDecl {
        name: UI_FONTS_NOT_LOADED,
        level: "warn",
        fields: &[("count", "number")],
    },
    EventDecl {
        name: UI_BACKDROP_REFUSED,
        level: "warn",
        fields: &[("code", "number")],
    },
    EventDecl {
        name: ACCOUNT_AVATAR,
        level: "debug",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_PREVIEW,
        level: "debug",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_ANIMATION,
        level: "debug",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_OLDER_PICTURES_CHECKED,
        level: "info",
        fields: &[("left", "number"), ("stopped", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_TEXT_PREVIEW,
        level: "debug",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_REACTION_USES_WRITTEN,
        level: "debug",
        fields: &[],
    },
    EventDecl {
        name: ACCOUNT_REACTION_USES_FAILED,
        level: "warn",
        fields: &[("why", "string")],
    },
    EventDecl {
        name: ACCOUNT_IMAGE_PACKS,
        level: "debug",
        fields: &[("packs", "number")],
    },
    EventDecl {
        name: ACCOUNT_IMAGE_PACKS_ASKED,
        level: "debug|warn",
        fields: &[
            ("rooms", "number"),
            ("ok", "boolean"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_FILE,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_FILE_SAVED,
        level: "info|warn",
        fields: &[("outcome", "string"), ("code", "number")],
    },
    EventDecl {
        name: ACCOUNT_FILE_PLAYED,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_FILE_VIEWED,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: CONFIG_TEXTS_NOT_DELETED,
        level: "warn",
        fields: &[],
    },
    EventDecl {
        name: CONFIG_SEALED_NOT_WATCHED,
        level: "warn",
        fields: &[],
    },
    EventDecl {
        name: ACCOUNT_FILE_LOOKED_AT,
        level: "debug",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_OWN_PICTURE_FETCHED,
        level: "debug|warn",
        fields: &[
            ("outcome", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_RECEIPT_FAILED,
        level: "warn",
        fields: &[
            ("kind", "string"),
            ("reason", "string"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_SPACE_EDITED,
        level: "info|warn",
        fields: &[("add", "boolean"), ("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_LINK_OPENED,
        level: "debug",
        fields: &[("room", "number")],
    },
    EventDecl {
        name: ACCOUNT_LINK_REFUSED,
        level: "info",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: ACCOUNT_LINK_ASKED,
        level: "debug",
        fields: &[("ask", "string")],
    },
    EventDecl {
        name: ACCOUNT_LINK_PERSON,
        level: "debug|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_LINK_ALIAS_RESOLVED,
        level: "debug|warn",
        fields: &[
            ("ok", "boolean"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_LINK_JOINED,
        level: "info|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_LINK_CHAT_STARTED,
        level: "info|warn",
        fields: &[("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_CREATED,
        level: "info|warn",
        fields: &[("outcome", "string"), ("space", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_MEMBERSHIP_CHANGED,
        level: "info|warn",
        fields: &[("ask", "string"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_WAY_IN_READ,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_KNOCKED,
        level: "info|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_HISTORY_SHARED,
        level: "info|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_HISTORY_OFFERED,
        level: "debug",
        fields: &[
            ("known", "boolean"),
            ("before", "number"),
            ("after", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_HISTORY_TAKEN,
        level: "info|warn",
        fields: &[("asked", "boolean"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_HISTORY_NOTED,
        level: "info|warn",
        fields: &[("rooms", "number"), ("ok", "boolean")],
    },
    EventDecl {
        name: ACCOUNT_HISTORY_AHEAD,
        level: "info|warn",
        fields: &[("after", "boolean"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_REQUESTS_READ,
        level: "debug|warn",
        fields: &[
            ("room", "number"),
            ("ok", "boolean"),
            ("total", "number"),
            ("listed", "number"),
            ("why", "string"),
            ("status", "number"),
            ("code", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_REQUEST_ANSWERED,
        level: "info",
        fields: &[("room", "number"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_PERSON_MODERATED,
        level: "info|warn",
        fields: &[("act", "string"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_MESSAGES_SEARCHED,
        level: "info",
        fields: &[
            ("rooms", "number"),
            ("read", "number"),
            ("found", "number"),
            ("missed", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_ARRIVALS_READ,
        level: "info",
        fields: &[
            ("rooms", "number"),
            ("read", "number"),
            ("found", "number"),
            ("unclear", "number"),
            ("missed", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_MESSAGES_DELETED,
        level: "info|warn",
        fields: &[
            ("asked", "number"),
            ("done", "number"),
            ("failed", "number"),
        ],
    },
    EventDecl {
        name: ACCOUNT_OWN_MEMBER_CHANGED,
        level: "info|warn",
        fields: &[
            ("what", "string"),
            ("accounts", "boolean"),
            ("outcome", "string"),
        ],
    },
    EventDecl {
        name: ACCOUNT_MESSAGE_ACTED,
        level: "info|warn",
        fields: &[("act", "string"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_EDITED,
        level: "info|warn",
        fields: &[("edit", "string"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_UPGRADED,
        level: "info|warn",
        fields: &[("step", "string"), ("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_ROOM_ADMIN_READ,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: ACCOUNT_SEVERAL_ROOMS_READ,
        level: "debug|warn",
        fields: &[("rooms", "number"), ("unread", "number")],
    },
    EventDecl {
        name: ACCOUNT_PERMALINK_WRITTEN,
        level: "debug",
        fields: &[("room", "number")],
    },
    EventDecl {
        name: ACCOUNT_PERMALINK_REFUSED,
        level: "info",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: KEY_POOL_ENABLED,
        level: "info",
        fields: &[("enabled", "boolean")],
    },
    EventDecl {
        name: KEY_POOL_ROW_SEEN,
        level: "debug",
        fields: &[("eligible", "boolean")],
    },
    EventDecl {
        name: KEY_POOL_ANSWERED,
        level: "debug",
        fields: &[("answer", "string")],
    },
    EventDecl {
        name: KEY_POOL_SETTLED,
        level: "debug",
        fields: &[("shown", "boolean")],
    },
    EventDecl {
        name: KEY_POOL_UNANSWERED,
        level: "debug",
        fields: &[("asked", "number")],
    },
    EventDecl {
        name: KEY_POOL_KEYS_RECEIVED,
        level: "debug",
        fields: &[("keys", "number"), ("retried", "number")],
    },
    EventDecl {
        name: KEY_POOL_LAG,
        level: "debug",
        fields: &[("permit", "boolean"), ("rows", "number")],
    },
    EventDecl {
        name: BACKUP_KEY_FETCHED,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: KEY_POOL_OWN_READ,
        level: "debug",
        fields: &[("permit", "boolean"), ("answer", "string")],
    },
    EventDecl {
        name: FEATURES_DUPLICATE,
        level: "warn",
        fields: &[("dropped", "string"), ("kept", "string")],
    },
    EventDecl {
        name: ACCOUNT_ATTACHMENT_PREPARED,
        level: "debug|warn",
        fields: &[("outcome", "string"), ("findings", "number")],
    },
    EventDecl {
        name: LAYOUT_READ,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: LAYOUT_WRITTEN,
        level: "debug|warn",
        fields: &[
            ("outcome", "string"),
            ("superseded", "number"),
            ("why", "string"),
        ],
    },
    EventDecl {
        name: LAYOUT_REJECTED_CLEARED,
        level: "debug|warn",
        fields: &[("ok", "boolean"), ("copies", "number")],
    },
    EventDecl {
        name: LAYOUT_SET_ASIDE,
        level: "warn",
        fields: &[
            ("reason", "string"),
            ("ok", "boolean"),
            ("copy", "boolean"),
            ("why", "string"),
        ],
    },
    EventDecl {
        name: LAYOUT_RESTORED,
        level: "info",
        fields: &[
            ("case", "string"),
            ("rejected", "number"),
            ("dropped_panels", "number"),
            ("dropped_links", "number"),
            ("waiting", "number"),
            ("kept", "number"),
        ],
    },
    EventDecl {
        name: LAYOUT_ACCOUNT_FOUND,
        level: "debug",
        fields: &[
            ("revived", "number"),
            ("closed", "number"),
            ("waiting", "number"),
        ],
    },
    EventDecl {
        name: LAYOUT_OPENED,
        level: "info",
        fields: &[
            ("rooms", "boolean"),
            ("panels", "number"),
            ("dropped", "number"),
        ],
    },
    EventDecl {
        name: LAYOUT_KEPT,
        level: "info",
        fields: &[("rooms", "boolean"), ("panels", "number")],
    },
    EventDecl {
        name: LAYOUT_SAVE_PREPARED,
        level: "debug",
        fields: &[("panels", "number"), ("unnamed", "number")],
    },
    EventDecl {
        name: LAYOUT_SAVE_SKIPPED,
        level: "warn",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: DICTIONARY_NOT_READ,
        level: "warn",
        fields: &[("reason", "string")],
    },
    EventDecl {
        name: LAYOUT_WINDOW_PLACED,
        level: "debug",
        fields: &[("state", "string"), ("moved", "boolean")],
    },
    EventDecl {
        name: ACCOUNTS_WOKEN,
        level: "info",
        fields: &[("cause", "string"), ("accounts", "number")],
    },
    EventDecl {
        name: KEYS_NOT_LOCKED,
        level: "warn",
        fields: &[],
    },
    EventDecl {
        name: PROCESS_HARDENED,
        level: "info",
        fields: &[
            ("no_dumps", "boolean"),
            ("closed_to_others", "boolean"),
            ("no_foreign_libraries", "boolean"),
        ],
    },
    EventDecl {
        name: FOLDER_CHECKED,
        level: "warn",
        fields: &[("folder", "string"), ("outcome", "string")],
    },
    EventDecl {
        name: LOG_FILE_FAILED,
        level: "warn",
        fields: &[("os_error", "number")],
    },
    EventDecl {
        name: WINDOW_FROZE,
        level: "warn",
        fields: &[("seconds", "number"), ("reported", "boolean")],
    },
    EventDecl {
        name: CODE_PANICKED,
        level: "error",
        fields: &[
            ("file", "string"),
            ("line", "number"),
            ("reported", "boolean"),
        ],
    },
    EventDecl {
        name: REPORT_NOT_WRITTEN,
        level: "warn",
        fields: &[("os_error", "number")],
    },
    EventDecl {
        name: KEYS_LEFTOVER,
        level: "info|warn",
        fields: &[("step", "string")],
    },
    EventDecl {
        name: LINKS_WAY_IN_FAILED,
        level: "warn",
        fields: &[("os_error", "number")],
    },
    EventDecl {
        name: LINKS_REGISTERED,
        level: "info|warn",
        fields: &[("ok", "boolean"), ("matrix", "string"), ("kyubi", "string")],
    },
    EventDecl {
        name: LINK_ARRIVED,
        level: "info",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: LINK_ANSWERED,
        level: "info",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: PROFILES_WISHED,
        level: "info",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: TASKBAR_MENU_FAILED,
        level: "warn",
        fields: &[("os_error", "number")],
    },
    EventDecl {
        name: SESSION_WATCH,
        level: "info",
        fields: &[("lock", "boolean"), ("sleep", "boolean")],
    },
    EventDecl {
        name: ACCOUNTS_WAKE_WATCH,
        level: "debug",
        fields: &[("resume", "boolean"), ("network", "boolean")],
    },
    EventDecl {
        name: ACCOUNTS_WAKE_WATCH_FAILED,
        level: "warn",
        fields: &[("os_error", "number")],
    },
    EventDecl {
        name: BROADCAST_PLANNED,
        level: "info",
        fields: &[("rooms", "number"), ("accounts", "number")],
    },
    EventDecl {
        name: BROADCAST_STEP,
        level: "debug|warn",
        fields: &[("outcome", "string")],
    },
    EventDecl {
        name: BROADCAST_DONE,
        level: "info|warn",
        fields: &[
            ("sent", "number"),
            ("failed", "number"),
            ("not_reached", "number"),
        ],
    },
];
