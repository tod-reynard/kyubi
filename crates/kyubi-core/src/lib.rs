// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Kyubi's verified core: every decision kyubi makes over plain data, written
//! inside `verus!` and proved with Verus against the properties in
//! [verification.md](../../docs/verification.md) (D15, D18). It depends on
//! `vstd` alone and does no I/O.
//!
//! The components so far: the workspace layout ([`layout`]), the settings
//! resolver ([`settings`]), the appearance, data-root and keyboard decisions,
//! the egress route, redirect hops and link actions ([`egress`]), account
//! policy and the Tor helper's restart rule ([`network`]), the
//! identifier parsers ([`ids`]), the key-pool policy ([`key_pool`]), the
//! sending-account checks ([`send`]), the notification decision
//! ([`notify`]), the navigator's lists and space edits ([`room_list`]),
//! pending
//! invites after a failed history share ([`invite`]), the actions each
//! verification step allows ([`key_verification`]), the log
//! redactor ([`redact`]), the
//! navigator's selection moves ([`navigator`]), the screen-capture exclusion
//! ([`capture`]), timed delays ([`timing`]), the feature gate ([`gate`]), the
//! poll tally ([`poll`]), the thread rules ([`thread_rules`]), which
//! account pages a space's hierarchy ([`space`]), the duplicate check of the
//! feature modules' registrations ([`registry`]), terms 2 and 3 of the
//! timeline filter ([`timeline`]) and the choice of a row's renderer or
//! fallback row ([`renderer`]). The `fmt` module holds the `Debug` and
//! `Display` impls of the core's types, outside `verus!` (D30).
//!
//! For a timeline panel's list: the call that follows each diff of its
//! rows, where its selection goes, and when it asks for older rows
//! ([`timeline_list`]). For the members view: which members it lists under
//! a filter, and in which order ([`members`]). For the theme validator:
//! which of a theme's colours lack the contrast the design asks of them,
//! and which of its user colours a sender gets ([`theme`]). For the service that aggregates for a feature module:
//! which edit of a custom event applies, and how a reaction row is grouped
//! ([`custom_event`]). For the pins module's actor: the list of pinned
//! events a pin or an unpin sends ([`pins`]).
//! For the navigator's room tree: its rows
//! with subspaces that fold, and which tab and folds show a room
//! ([`room_tree`]), the order the user sorts them in ([`room_order`]), and
//! the order a space keeps of its own ([`space_order`]).
//! For the log viewer: its query, which records it keeps,
//! and the edits of the query its quick keys make ([`log_filter`]), and
//! the order its table shows them in and the sort a press gives
//! ([`log_order`]), and which rows a click or a key chooses
//! ([`log_select`]). For the log's button: how many warnings and errors
//! nobody has seen ([`log_badge`]). For a room whose state is encrypted: what
//! is taken from inside such an event, which value is shown, in which form one
//! leaves and when one is sent again ([`encrypted_state`]). For a library's
//! warning that comes again and again: whether it is written or counted
//! ([`log_repeat`]). For
//! every identifier the window draws: the pieces it is drawn as, runs of
//! printable ASCII and escapes of every other character ([`id_escape`]).
//! For a view that reads what keeps changing: when it is read again
//! ([`reruns`]). For the network map: how much of each room's member list is
//! held, and which lists are fetched through whom ([`member_lists`]).
//! For every text the window draws through its own text elements: which
//! clusters are drawn as emoji, and in which face ([`emoji`]), and which of
//! them a short code finds, also a mistyped one ([`emoji_search`]). For the
//! settings editor: which settings it lists under a query, and which scope a
//! setting is set in ([`settings_search`]), and how its sections stand under
//! their areas, which fold ([`settings_outline`]). For a copy of a message's text:
//! which parts of the stretch are copied as text, and which stand for a
//! masked spoiler ([`copied`]), whether HTML goes beside it, and how the lists
//! and quotes around its parts nest there ([`formatted_copy`]). For a paste
//! into the composer: whether it is put in as Markdown or as plain text, and
//! with how many line ends around it ([`rich_paste`]).
//! For Vim keys: what a key means in the composer's modes, what a command
//! does to a text, its caret and the registers, and the counts outside text
//! ([`vim`]).
//! For the browser of a space: which rooms it lists before the homeserver has
//! answered and after, where the facts of each come from, how many are waited
//! for, and what of the answer is kept for the next time ([`space_list`]).
//! For the space rail and the account rail: which spaces and accounts they
//! show in which order, which orders a move changes, and which of them may be
//! sent to the homeserver ([`rail_order`]).
//! For the panel of one person: what it asks the homeserver, which rooms are
//! mutual, whether a device reads what the account sends, where a long text is
//! cut, which rooms and names it takes from the profile's other accounts, and
//! which device can be blocked, by which accounts and in which steps
//! ([`person`]).
//! For the mark of a device: who vouches for it, which marks are green, and
//! whether the device the account runs on is verified ([`device_trust`]).
//! For the second check on encryption trust: which master key is the account's
//! own, by Kyubi's evidence ([`own_master`]), and who is verified, what a
//! device or the key backup may be given and who sent a message, by the
//! signatures that hang from it ([`trust_chain`]).
//! For the block of a person: what the one button of all their devices does,
//! for which change of their identity the warning offers it, and what settles
//! that change then ([`person_block`]).
//! For the post-quantum upgrade of a session with one device: its steps, through
//! which session a key may go ([`pq_session`]), and what may be said of a
//! message's protection ([`pq_claim`]). Which room keys go to the key backup,
//! and what is said of it ([`key_backup`]).
//! For the readers beside a timeline's rows: which row each reader stands at,
//! their order and how many are avatars ([`readers`]). For an account's
//! identity reset: which call comes next, and that the old key backup is
//! deleted only once the server took the new keys; what else may touch the
//! account's recovery meanwhile ([`identity_reset`]). For adding an account:
//! what an add that is not kept undoes and leaves on the server, whether a user
//! has an account here already, what becomes of the page of a login through the
//! browser, and what is warned of about a proxy's address ([`add_account`]).
//! For a link in a message: whether a click opens it at once or asks, in which
//! browser, what that leaves behind, what may be opened from the panel that
//! asks, and whether a Tor Browser that already runs gets it
//! ([`link_browser`]).
//! For the inbox: which messages it lists and which count as read, its groups
//! and their order, the next unread room, and where its selection goes
//! ([`inbox`]). For the status bar: how long a message stays, whether the bar
//! and the accounts' routes are drawn, which accounts are, and what a press on
//! a view's button does ([`status_bar`]).
//! For what an account's send queue kept: when it is tried again
//! ([`send_queue`]). For timed mutes and quiet hours: whether they silence what
//! the notification decision would show, what the account's push rules mean,
//! and why a message or a room does or does not notify ([`quiet`]). For
//! received files: what opening a message does, whether the media viewer
//! fetches an image whole, which body is accepted, and its zoom ([`received`]);
//! and how large a picture, a drawing and a text may be, as the settings have it
//! ([`media_limits`]).
//! For a text file: whether a file claims to be one, when it is fetched and
//! which body is accepted, how its bytes are read, which characters are named
//! because they cannot be seen, the rows it is drawn in, and how much of it is
//! rendered and highlighted ([`text_file`]).
//! For a message sent to several rooms: which rooms a flag or the picker names,
//! through which account each goes, whether the user is asked first, and in
//! which order they are sent, also after a pause ([`broadcast`]); and whether a
//! room's send queue takes such a message, and what one that failed there comes
//! to ([`broadcast_queue`]); and which rooms a space keeps out of such messages
//! ([`broadcast_spaces`]). For a room an account is invited to, has joined or
//! has asked to join: what it may do about it, which way it is left, and what
//! leaving it warns of ([`membership`]). Against acting as
//! the wrong account: what an account may do where it is read-only, and when a
//! paste asks first ([`wrong_account`]). For administrators and moderators:
//! what an account may do to a person in a room or to the room itself, which
//! steps ask first, and what a server access list lets in ([`moderation`]); and
//! to which version a room can be upgraded, what is asked before that, and how
//! the new room takes the old one's place ([`room_upgrade`]). For
//! the profiles: which one launch activates, which are active, shown and
//! stopping, and the delays that keep them apart ([`profiles`]). For the quick
//! switcher and the new-tab panel: which places a query lists, and in which
//! order ([`switcher`]). For a profile's saved layouts: whether one may be
//! saved or renamed as typed, and which one a name means ([`saved_layouts`]).
//! For a room's notifications: which level applies in it, which messages that
//! lets through, and which unread marks the room and its space show under it
//! ([`levels`]).
//! For scrolling: how a notch of the wheel and a jump to a message glide, frame
//! by frame, and when a glide ends ([`glide`]); and how many lines and pixels a
//! turn of the wheel is ([`wheel`]).
//! For kyubi's icon in the taskbar: how many unread messages that notify there
//! are over accounts and profiles, what the icon shows of that, and when it
//! flashes ([`taskbar`]).
//! For a mention: what a message to everyone in the room counts as
//! ([`levels::everyone`]), and what of a reply the push rules are asked about
//! ([`levels::quoted`]). For the room list: which icon a room shows for a level
//! of its own ([`levels::sign`]).
//! For the index a search looks messages up in: what it holds of an event
//! however often and in whatever order the event is seen, which edits may
//! change a message, and which rooms are read again after a crash
//! ([`message_index`]); and for fetching a room's old messages into it: which
//! gap is asked for next and when, what an answer changes, and since when
//! nothing is missing ([`history`]).
//! For editing and deleting messages: which message may be edited, from which
//! text, what becomes of the draft it puts aside, and what may be deleted; what
//! holds back a room's sends; and what of a message is forwarded, and what
//! becomes of it in the room it is forwarded to ([`message_edit`]). For the
//! messages of a timeline: which are drawn without their sender's name and
//! avatar, under the message of the same person above them ([`message_heads`]);
//! and which are marked as late, which of those have the date, and which rules
//! between days are drawn ([`message_times`]); and which have a time of arrival,
//! whether it decides about that, and when it is shown ([`message_arrivals`]).
//! For the text of a message: where the web addresses in it stand, which text
//! of a formatted body is looked through for them, and whether a text is only
//! emoji ([`message_text`]); and where the Matrix links and names stand that
//! somebody typed in it, and where each leads. For the links that open a place
//! in Kyubi: what one names, how one is written, and where they stand in a text
//! ([`app_link`]); for a link that another program hands over, what a start's
//! arguments ask for, when its question shows and which answers count, and what
//! the system is told so that it hands them over, down to the command's text and the
//! line in the user's list of programs ([`outside_link`], [`link_registration`],
//! [`link_command`], [`link_list`]). For completing what is typed in
//! the composer: what a menu offers and which bytes an entry replaces, the
//! moves in the menu and in the emoji grid, and when a draft is shown, stored
//! and mirrored ([`completion`]). For slash commands: what the text behind a
//! command's name says by its table of flags, what the word at the caret is,
//! and whom a word or a pattern names ([`command`]). For reading a room: at
//! which message it opens and how long that one is looked for, where the line
//! over the new ones stands, when its panel may count as showing the newest,
//! and what the buttons over the messages show and lead to ([`reading`]). For
//! the commands bots describe in a room: which are offered, which one a name
//! means, and which parameter each word behind it is for ([`bot_command`]). For
//! the buttons under a bot's message: which are shown and in which rows, what a
//! press does, and what the form of a command sends ([`bot_button`]). For the
//! feature modules' switches: whether a module without one or with one runs,
//! whether what it shows in a room is offered there, and that an event of a
//! module that is not active leaves a trace ([`switch`]). For the privacy
//! dashboard: what the accounts of a profile expose and how serious that is,
//! what a device's name gives away, how a setting's default is restored, and
//! what a dismissal covers ([`privacy_audit`]). For the sidebar of a timeline
//! panel: whether its room's members or threads are drawn, beside the messages
//! or over them, and what the lists' buttons and keys leave of it
//! ([`room_sidebar`]). For going to another tab: which part of it gets the keys
//! ([`tab_keys`]). For avatars: which an account loads next, how many wait, and
//! which images a window drops ([`avatar_queue`]). For image packs: which are
//! listed and in which order, what an image of one is for, what a custom emoji
//! is called, and when a room's packs are asked for again ([`image_packs`]).
//! For the command palette: which commands it lists for what is typed, and in
//! which order ([`command_search`]), and which were run lately and so stand
//! first ([`recent`]). For asking to join a room: whether a window offers to
//! join, to ask or neither, what a request sends, what became of it, which
//! requests of others are listed, how often they are read and when the desktop
//! is told of them, and what is drawn of the reason somebody gives
//! ([`knocking`]). For what lies on the disk: what locks kyubi, and how long
//! until a time without input does ([`lock`]); and what a log file is by its
//! first bytes, which of its frames is read next, and what a run does with its
//! own ([`log_file`]). For the background tasks view: how far a task is, what
//! may be done to it, when its next request may begin, what of it is left, and
//! which tasks are listed and for how long ([`tasks`]). For the reactions to a
//! message: which keys are shown as one, who is counted for it, and what a
//! press on one does ([`reactions`]). For the quick reactions: which are
//! offered and which one a key sends, how the most used are counted, and the
//! moves in a menu with a row of them ([`quick_reactions`]). For a group with
//! more tabs than fit: which of them are hidden, and whether its row has the
//! button that lists them ([`tab_row`]).
//!
//! For settings that are sealed: which of an account's files counts at its
//! start and when an old plain one may go, and what becomes of a save, and of
//! the file, while they are edited as text ([`sealed_settings`]).
//!
//! For the preview of a room the account has not joined: which request may go
//! out, which of the events that came are drawn and with which text, and what
//! the panel says ([`room_preview`]).
//!
//! For what a file gives away: which files are looked at for metadata, which
//! are downloaded for that, which of the values found reach the window, and
//! when the user is warned or a message marked ([`exposure`]).
//!
//! For the line of a change of the room: when its names have their colours, what
//! became of a link between a space and a room, and what a press on a name
//! opens ([`event_lines`]).
//!
//! For the quote over a reply: when the message it answers is asked of the
//! homeserver, what came of it, and what is shown ([`replied`]).
//!
//! For somebody whose identity changed: what a room says about its members,
//! whether what goes out into it is held back, what the user's answer does, and
//! until when a verification that was asked for again is owed
//! ([`identity_change`]).
//!
//! For a room's topic: which of the forms its event holds is shown ([`topic`]).
//!
//! For an account over Tor: the stops of the picture of a circuit, what its page
//! says where there is none, and when the helper is asked ([`tor_circuit`]).
//!
//! For `/calculate` and `/convert`: which commas a sum may hold, which `in` is
//! the inch, and where the amount of a conversion ends ([`sums`]).
//!
//! For a redacted copy of an event's source: what is shown of each value, how a
//! text is cut into pieces, which of them are copied, whether the real text stays,
//! and how a time is told from the event's own ([`source_copy`]).
//!
//! For spell checking: which stretches of a draft are words, which are
//! marked, which one a caret means, which dictionaries are used and how
//! their suggestions are put together ([`spelling`]).
//!
//! For deleting many messages: how far back a room is read, which of its events
//! are deleted, when enough was read, and whether one message is deleted, asked
//! about or left ([`sweep`]).
//!
//! For cleaning up after a wave of spam: whether the question about a removal or
//! a ban offers to delete messages, whose messages are deleted once people
//! were removed or banned, who came into a room in the last minutes, and when
//! enough of its member events was read ([`cleanup`]).
//!
//! For a long message: whether it goes as a message or as a file or is asked
//! about first, what of the answer is remembered and where, and the file's
//! kind and caption ([`long_message`]).
//!
//! For received pictures and video, which a confined process of its own
//! decodes: when it may be given a file, which of its answers are believed,
//! and when it is asked or started again ([`decoding`]). For one that plays:
//! what it is asked, what it may answer, and which bytes of its file it gets
//! ([`playing`]). An SVG picture has limits of its own there
//! ([`decoding::drawing`]).
//!
//! For a theme that takes a part of the interface from another one: which
//! themes give the part its values, and in which order ([`theme_parts`]).
//!
//! For the fonts a theme brings: which files may be one font, when the user is
//! asked about it, when it is cleaned and drawn in, and which font a name means
//! ([`theme_fonts`]).
//!
//! For when an account is connected: how it starts with its profile, what
//! connects one that rests, when one pauses by itself, and which profiles never
//! run at the same time ([`connect_when`]).
//!
//! For the address that a homeserver saw: whether a line on the internet can
//! have it, what a table says of it, which word its network gets, and which
//! networks the user marked as their home network ([`address_facts`]).
//!
//! For animated pictures: whether one plays, holds its frame or stands still,
//! what a press of its badge does, which are tried and which carry a badge or
//! a button that pauses them, when a picture's file is fetched, how long a
//! frame lasts, and how many play at once ([`animation`]).
//!
//! For the lists in which several things can be ticked: what a click, a key or
//! a new listing does to the ticks, which things an act takes, and to which of
//! several messages a reaction is added ([`ticks`]).
//!
//! For the changes of a room in its timeline: which look each has, which of
//! them fold into one line and what that says, and what differs between a
//! change and what was before it ([`changes`]).
//!
//! For the move of the data folder out of the one that roams on Windows: what
//! a start does next, and when it may open the new folder ([`data_move`]).
//!
//! For sharing a room's older messages with somebody already in it: whether
//! their keys may go and what is asked first, which offers of others wait for
//! the user, what of an approved one is imported, and what a message read with
//! such a key says ([`history_share`]).
//!
//! For sharing the history of a space's rooms along with an invitation to it:
//! which rooms the invitation lists, whether a room's keys go to the person
//! without another question, what the account notes of it, of whom a room's
//! notice speaks when messages came later, and which bundles of others are
//! taken without a question ([`history_ahead`]).
//!
//! For the exit of a VPN that an account has of its own: which addresses a list
//! of exits may hold, which one is drawn, whether it changes without a press,
//! by which proxy a list is fetched, and whether what came is taken
//! ([`vpn_exits`]).
//!
//! For the profile network map: profile-isolated graph unification,
//! canonical vs. listed space edges, opposing-arc detection, shared-room
//! max merging, filtering, people capping, integer log scores, multi-account
//! room opening, canonical space hulls and keyboard stepping
//! ([`network_map`]), the steps and sliders of the numbers in its controls
//! ([`map_controls`]), and which nodes a narrowed map shows and which direct
//! chats are lines in it ([`map_view`]).
//!
//! For the settings of several rooms together: whether the rooms agree and
//! which has what, the list of changes the user agrees to, and what may still
//! be sent just before each request ([`several_rooms`]). For a forwarded
//! file: whether the message may name the file it came in, without a new
//! copy ([`same_file`]).
//!
//! Also here: attachment names, generated text and the attachment permit
//! ([`attachment`]), the account state after a rejected token
//! ([`account_state`]), device names ([`device_name`]) and the rich-text
//! sanitizer ([`rich_text`]), and what of its answer a line has room for
//! ([`rich_line`]).
//!
//! For the development build's automation endpoint: whether it may start
//! and what it may show in clear ([`dirs`]), what a `do` answers of the
//! action it dispatched ([`action_answer`]), and whether the app has
//! settled ([`settle`]). For the development tool that drives it: which
//! instance a call talks to, whether a `wait` condition holds and whether a
//! dialog blocks ([`ctl`]). What the live region announces to a screen
//! reader, and when ([`announce`]).
#![forbid(unsafe_code)]
#![warn(missing_docs, clippy::missing_errors_doc)]

use vstd::prelude::*;

mod fmt;
pub mod layout;
pub mod settings;

verus! {

// Trusted models of the environment live here, and nowhere else in the crate
// (docs/verification.md, One trusted module per verified crate).
#[verus::trusted]
mod trusted;

pub mod account_edit;

pub mod account_state;

pub mod action_answer;

pub mod add_account;

pub mod address_facts;

pub mod addresses;

pub mod animation;

pub mod announce;

pub mod app_link;

pub mod appearance;

pub mod attachment;

pub mod avatar_queue;

pub mod bot_button;

pub mod bot_command;

pub mod broadcast;

pub mod broadcast_queue;

pub mod broadcast_spaces;

pub mod capture;

pub mod changes;

pub mod cleanup;

pub mod choose_profile;

pub mod command;

pub mod command_search;

pub mod completion;

pub mod composer;

pub mod connect_when;

pub mod copied;

pub mod ctl;

pub mod custom_event;

pub mod data_move;

pub mod database;

pub mod decoding;

pub mod device_name;

pub mod device_trust;

pub mod dirs;

pub mod egress;

pub mod emoji;

pub mod encrypted_state;

pub mod emoji_search;

pub mod event_lines;

pub mod exposure;

pub mod formatted_copy;

pub mod freeze;

pub mod gate;

pub mod history_ahead;

pub mod history_share;

pub mod glide;

pub mod history;

pub mod id_escape;

pub mod identity;

pub mod identity_change;

pub mod identity_reset;

pub mod ids;

pub mod image_packs;

pub mod inbox;

pub mod invite;

pub mod invite_notice;

pub mod kept_read;

pub mod key_backup;

pub mod key_pool;

pub mod key_verification;

pub mod keys;

pub mod knocking;

pub mod lock;

pub mod log_file;

pub mod levels;

pub mod link_browser;

pub mod link_servers;

pub mod log_badge;

pub mod link_command;

pub mod link_list;

pub mod link_registration;

pub mod log_filter;

pub mod log_order;

pub mod log_repeat;

pub mod log_select;

pub mod logs;

pub mod long_message;

pub mod member_lists;

pub mod map_controls;

pub mod map_view;

pub mod media_limits;

pub mod members;

pub mod message_search;

pub mod message_index;

pub mod message_arrivals;

pub mod message_edit;

pub mod membership;

pub mod message_heads;

pub mod message_text;

pub mod message_times;

pub mod moderation;

pub mod navigator;

pub mod network;

pub mod network_map;

pub mod notify;

pub mod own_master;

pub mod own_member;

pub mod outside_link;

pub mod palette;

pub mod person;

pub mod person_block;

pub mod pins;

pub mod playing;

pub mod poll;

pub mod pq_claim;

pub mod pq_session;

pub mod privacy_audit;

pub mod profiles;

pub mod quick_reactions;

pub mod quiet;

pub mod rail_order;

pub mod reactions;

pub mod readers;

pub mod reading;

pub mod read_together;

pub mod received;

pub mod recent;

pub mod redact;

pub mod registry;

pub mod renderer;

pub mod replied;

pub mod reruns;

pub mod rich_line;

pub mod rich_paste;

pub mod rich_text;

pub mod room_list;

pub mod room_order;

pub mod room_preview;

pub mod room_sidebar;

pub mod room_tree;

pub mod room_upgrade;

pub mod same_file;

pub mod saved_layouts;

pub mod sealed_settings;

pub mod see_through;

pub mod send;

pub mod send_queue;

pub mod settings_outline;

pub mod settings_search;

pub mod settle;

pub mod source_copy;

pub mod several_rooms;

pub mod space;

pub mod space_list;

pub mod space_order;

pub mod status_bar;

pub mod stills;

pub mod storage;

pub mod spelling;

pub mod strong_scheme;

pub mod sums;

pub mod switch;

pub mod sweep;

pub mod switcher;

pub mod sync_restart;

pub mod task_line;

pub mod system_looks;

pub mod window_chrome;

pub mod tasks;

pub mod tab_row;

pub mod text_file;

pub mod tab_keys;

pub mod taskbar;

pub mod theme;

pub mod theme_fonts;

pub mod theme_lookup;

pub mod theme_parts;

pub mod thread_rules;

pub mod ticks;

pub mod timeline;

pub mod timeline_list;

pub mod timing;

pub mod topic;

pub mod tor_circuit;

pub mod trust_chain;

pub mod vim;

pub mod vpn_exits;

pub mod wheel;

pub mod wrong_account;

} // verus!
