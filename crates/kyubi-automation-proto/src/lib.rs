// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The dev-only automation protocol (D25): line-delimited JSON over a
//! per-user local socket, shared by `kyubi-automation` (the app side) and
//! `kyubi-ctl` (the shell side). Each line is one [`Request`] or one
//! [`Reply`]; the first request on a connection is [`Request::Hello`]
//! with the token from the discovery file
//! ([testing-and-automation.md](../../docs/testing-and-automation.md#transport-discovery-and-the-token)).
//!
//! No message carries a Matrix identifier: panels are named by their
//! `PanelId` and their view kind, never by an account or room.

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};

/// The protocol version. The server rejects a client that is newer.
pub const PROTOCOL_VERSION: u32 = 100;

/// The name of the discovery file's directory inside the isolated data root.
pub const DISCOVERY_DIR: &str = "automation";

/// The release-check sentinel: an automation build's `hello` carries it in its
/// build ID, so the string is reachable from code that always runs when the
/// endpoint is compiled in, and the release job fails if a binary contains it.
pub const SENTINEL: &str = "kyubi-automation-endpoint-sentinel-v1";

/// What the app writes to `<data root>/automation/<pid>.json`, owner-only.
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Discovery {
    /// The app's process ID.
    pub pid: u32,
    /// When the app started, in Unix milliseconds.
    pub started_at: u64,
    /// The endpoint: a named pipe path on Windows, a socket path elsewhere.
    pub endpoint: String,
    /// The connection token, 64 hex digits.
    pub token: String,
    /// [`PROTOCOL_VERSION`] of the app.
    pub protocol_version: u32,
    /// The build ID, which carries the release-check sentinel.
    pub build_id: String,
}

/// One request from `kyubi-ctl`.
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Request {
    /// The first message: the token and the client's protocol version.
    Hello {
        /// The token from the discovery file.
        token: String,
        /// The client's [`PROTOCOL_VERSION`].
        protocol_version: u32,
    },
    /// List every registered action with its documentation.
    Actions,
    /// Dispatch one action by name, with optional JSON arguments, to the
    /// focused element, or along one panel's dispatch path.
    Do {
        /// `namespace::Name`.
        action: String,
        /// The action's arguments, or null.
        #[serde(default)]
        args: serde_json::Value,
        /// The `PanelId` of the panel to dispatch it in, as if that panel
        /// were focused; none for the focused element. The app refuses an
        /// action that panel's path does not handle.
        #[serde(default)]
        panel: Option<u64>,
    },
    /// Send keystrokes through the real keymap, space-separated as GPUI
    /// writes them (`ctrl-w v`).
    Keys {
        /// The keystrokes.
        keys: String,
    },
    /// The semantic snapshot: regions, groups, panels, focus and the
    /// panels' view models. Display text is redacted to a length marker
    /// unless `unredacted` is set and the session is a fixture automation
    /// session.
    Snapshot {
        /// Ask for the display text in clear.
        #[serde(default)]
        unredacted: bool,
    },
    /// Type text into the focused element, one keystroke per character,
    /// through the real keymap.
    Type {
        /// The text.
        text: String,
    },
    /// The idle signal's inputs.
    Idle,
    /// The log outline (D22): records after `since`, with the stored,
    /// redacted values of the fields named in `show` only.
    Logs {
        /// The last sequence number already seen; 0 for all.
        #[serde(default)]
        since: u64,
        /// Field names whose values to include.
        #[serde(default)]
        show: Vec<String>,
    },
    /// Render the window to a PNG file at `path`.
    Screenshot {
        /// An absolute path the app writes the PNG to.
        path: String,
    },
    /// Close the window and exit.
    Shutdown,
    /// Whether this automation session is a fixture one. `kyubi-ctl`'s
    /// OS-channel `a11y` subcommands ask before they read the OS tree,
    /// which bypasses the snapshot's redaction. The app draws a frame
    /// first, so that the OS tree is current.
    Session,
    /// The accessibility tree GPUI last sent to the platform
    /// (`Window::debug_a11y_tree_json`), after drawing a frame. Labels,
    /// values and descriptions are redacted to a length marker unless
    /// `unredacted` is set and the session is a fixture automation session.
    A11yDump {
        /// Ask for the text in clear.
        #[serde(default)]
        unredacted: bool,
    },
    /// Block the app's main thread, as a defect that freezes the window
    /// would, to try what kyubi does about one (D1160).
    Stall {
        /// For how long, in milliseconds; at most [`LONGEST_STALL_MS`].
        ms: u32,
    },
}

/// The longest time a [`Request::Stall`] blocks the app.
pub const LONGEST_STALL_MS: u32 = 30_000;

/// One response from the app.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "result", rename_all = "snake_case")]
pub enum Response {
    /// The answer to `hello`.
    Hello {
        /// The app's [`PROTOCOL_VERSION`].
        protocol_version: u32,
        /// The app's build ID.
        build_id: String,
    },
    /// The answer to `actions`.
    Actions {
        /// Every action, sorted by name, as the focused element sees it
        /// after a frame.
        actions: Vec<ActionInfo>,
    },
    /// The request succeeded and has no other payload.
    Done,
    /// The answer to `do` and `keys`: the input was dispatched and the next
    /// frame drawn.
    Dispatched {
        /// Whether the workspace changed (its edit revision moved).
        revision_changed: bool,
    },
    /// The answer to `snapshot`.
    Snapshot(Box<Snapshot>),
    /// The answer to `logs`.
    Logs {
        /// The records, oldest first.
        records: Vec<LogOutline>,
    },
    /// The answer to `idle`.
    Idle {
        /// Operations the UI waits on that are in flight.
        busy: usize,
        /// The workspace's edit revision.
        revision: u64,
        /// The account-data revision.
        data_revision: u64,
    },
    /// The answer to `session`.
    Session {
        /// Whether every account in the session is on the harness
        /// homeserver, so it is a fixture automation session.
        fixture: bool,
    },
    /// The answer to `a11y_dump`: GPUI's JSON dump, with its text
    /// redacted unless revealed.
    A11yTree {
        /// The dump: `root`, `gpui_focus`, `frame` and `nodes`.
        tree: serde_json::Value,
        /// Whether the text in it is in clear.
        unredacted: bool,
    },
    /// The request failed.
    Error {
        /// A stable machine-readable code.
        code: ErrorCode,
        /// A message that names the step, never the data.
        message: String,
    },
}

/// Why a request failed.
#[derive(Serialize, Deserialize, schemars::JsonSchema, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// The first message was not a valid `hello`, or its token was wrong.
    Unauthorized,
    /// The client is newer than the app.
    ProtocolMismatch,
    /// The line was not a valid request.
    BadRequest,
    /// No action has that name, or its arguments did not parse.
    UnknownAction,
    /// The layout refused the edit the action asked for.
    Refused,
    /// The app could not do what was asked (for example, render the frame).
    Failed,
    /// The request needs a fixture automation session and this is not one.
    NotFixtureSession,
    /// No assistive-technology client has activated the window's
    /// accessibility tree, so GPUI has built none.
    A11yInactive,
    /// The action is not handled along the dispatch path asked for, or
    /// the panel asked for is not drawn.
    NotAvailable,
}

/// Where the app stood when it answered: the workspace's edit revision and
/// how many frames the window has drawn, so a caller can put its calls in
/// order.
#[derive(Clone, Copy, Serialize, Deserialize, schemars::JsonSchema)]
pub struct Stamp {
    /// The workspace's edit revision.
    pub revision: u64,
    /// How many frames the window has drawn since the app started.
    pub frame: u64,
}

/// One line from the app: a [`Response`] and, for every request the app
/// answered on its main thread, the [`Stamp`] it answered at. `hello` and
/// the refusals before it carry none.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct Reply {
    /// Where the app stood when it answered.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub at: Option<Stamp>,
    /// The answer.
    #[serde(flatten)]
    pub response: Response,
}

/// One registered action.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ActionInfo {
    /// `namespace::Name`.
    pub name: String,
    /// The first line of its documentation, if it has any.
    pub doc: Option<String>,
    /// The JSON Schema of its arguments; none for an action that takes
    /// none.
    #[serde(default)]
    pub schema: Option<serde_json::Value>,
    /// The key binding that runs it from the focused element now, as GPUI
    /// writes keystrokes (`ctrl-w v`); none when no binding reaches it or
    /// it takes arguments.
    #[serde(default)]
    pub binding: Option<String>,
    /// Whether the focused element's dispatch path handles it now.
    #[serde(default)]
    pub available: bool,
}

/// The semantic snapshot of a window: what the core's layout says, plus
/// each panel's view kind and label.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct Snapshot {
    /// Light or dark, as the app resolved it.
    pub appearance: String,
    /// The centre, then the left, right and bottom docks.
    pub regions: Vec<RegionSnapshot>,
    /// The focused tab group's ID, as `index.generation`.
    pub focus_group: String,
    /// The focused panel's ID.
    pub focus_panel: u64,
    /// The zoomed tab group, if any.
    pub zoomed: Option<String>,
    /// The workspace's edit revision.
    pub revision: u64,
    /// The account-data revision.
    pub data_revision: u64,
    /// Operations the UI waits on that are in flight.
    pub busy: usize,
    /// Whether display text is in clear: only when asked for and the
    /// session is a fixture automation session.
    pub unredacted: bool,
    /// The accounts, as `acct:<n>` in the order they were added.
    pub accounts: Vec<AccountSnapshot>,
    /// The labels hint mode shows, while it runs, and the key badges on screen
    /// while a modifier is held (D861).
    #[serde(default)]
    pub hints: Vec<HintSnapshot>,
    /// What the live-region announcer says now, if anything: display
    /// text, redacted like the rest.
    #[serde(default)]
    pub announcement: Option<String>,
    /// How the process delivers desktop notifications, and how many went
    /// each way.
    #[serde(default)]
    pub notifications: NotificationsSnapshot,
    /// Every profile there is, `default` first; the regions, panels and
    /// accounts above are those of the one that is `shown` (protocol 49).
    #[serde(default)]
    pub profiles: Vec<ProfileSnapshot>,
    /// The profile switcher, while it is open (protocol 49).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub switcher: Option<SwitcherSnapshot>,
    /// The question about a link from outside Kyubi, while one waits for its
    /// answer (D711, protocol 84).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_question: Option<LinkQuestionSnapshot>,
    /// The media viewer, while it is open: `kyubi.media_viewer` (D301,
    /// protocol 40).
    #[serde(default)]
    pub viewer: Option<ViewerSnapshot>,
    /// The question before people are removed, banned or given another role,
    /// while it is open (D470, protocol 46).
    #[serde(default)]
    pub acting: Option<ActingSnapshot>,
    /// The question before several messages are deleted, while it is open
    /// (D467, protocol 77).
    #[serde(default)]
    pub deleting: Option<DeletingSnapshot>,
    /// The question before a request to join is sent, while it is open
    /// (D740, protocol 71).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub knock: Option<KnockSnapshot>,
    /// The question before a room's older messages are shared with somebody
    /// in it, while it is open (D1100, protocol 84).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sharing_history: Option<SharingHistorySnapshot>,
    /// The rooms somebody asks to join whom an account may answer (D742,
    /// protocol 71).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub requests: Vec<RequestsSnapshot>,
    /// The message being sent to several rooms (D132) or being prepared,
    /// and how many rooms the last one did not reach.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub broadcast: Option<BroadcastSnapshot>,
}

/// The question before several messages are deleted (D467): nobody by name,
/// and no message.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct DeletingSnapshot {
    /// The panel it stands in.
    pub panel: u64,
    /// `reading`, `asked`, `acting` or `finished`.
    pub stage: String,
    /// How many events were read to find them.
    pub read: usize,
    /// How many messages were found so far, or are on the list.
    pub messages: usize,
    /// How many edits go with them.
    pub edits: usize,
    /// How many of all these agreeing would delete.
    pub going: usize,
    /// Of each person in each room.
    pub people: Vec<DeletedSnapshot>,
    /// How many rooms could not be read to their end.
    pub missed_rooms: usize,
    /// Whether it only shows what would happen, as `--dry-run` asks for.
    pub dry_run: bool,
    /// The reason's length.
    pub reason_chars: usize,
}

/// What the question before messages are deleted says of one person in one
/// room.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct DeletedSnapshot {
    /// The room, as `room:N`.
    pub room: String,
    /// The person, as `user:N`.
    pub user: String,
    /// How many messages and edits of theirs are on the list.
    pub listed: usize,
    /// How many of those the account may not delete.
    pub refused: usize,
    /// How many are deleted.
    pub done: usize,
    /// How many could not be.
    pub failed: usize,
}

/// The question before a request to join is sent (D740).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct KnockSnapshot {
    /// The panel it stands in.
    pub panel: u64,
    /// Whether it names the room.
    pub named: bool,
    /// Whether the request is out.
    pub sending: bool,
    /// The reason's length.
    pub reason_chars: usize,
}

/// The question before a room's older messages are shared with somebody in
/// it (D1100): nobody by name.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SharingHistorySnapshot {
    /// The panel it stands in.
    pub panel: u64,
    /// `room:<n>`: the room.
    pub room: String,
    /// `user:<n>`: the person.
    pub user: String,
    /// Whether the keys are on their way.
    pub sending: bool,
    /// How many of the person's devices get nothing for want of their
    /// signature.
    pub not_signed: usize,
    /// How many get nothing because the user blocked them.
    pub blocked: usize,
    /// Whether somebody else in the room has their name: `nobody`,
    /// `not_read` or `somebody`.
    pub same_name: String,
    /// `verified`, `not_verified` or `replaced`: how the user knows them.
    pub known_as: String,
}

/// Older messages that somebody offers in a room (D1101): nobody by name.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct OfferedHistorySnapshot {
    /// `offer:<k>`: the key `share_history::GetMessages` and `NotNow` take
    /// as `{"offer": k}`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `user:<n>`: who offers them.
    pub user: String,
    /// `verified`, `not_verified` or `replaced`: how the user knows them;
    /// none where they could not be approved any more.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub known_as: Option<String>,
    /// `waiting`, `fetching`, `failed` or `dismissed`.
    pub phase: String,
}

/// Whom the user invited to a space and who lacks keys to a room's messages
/// (D1107): nobody by name.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct LackingKeysSnapshot {
    /// `user:<n>` of each.
    pub people: Vec<String>,
    /// Whether the keys are on their way.
    pub sharing: bool,
}

/// What goes along with an invitation to a space (D1105): no room by name.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SharingAheadSnapshot {
    /// Each room whose older messages can go along.
    pub rooms: Vec<SharingAheadRoomSnapshot>,
    /// Whether the rooms are listed, to choose among them.
    pub listed: bool,
    /// The place of the room the keys are on, while they are listed.
    pub selected: Option<usize>,
    /// What becomes of messages written after the invitation: `ask`,
    /// `with-my-next-message`, `when-they-join` or `never`.
    pub after: String,
    /// How many more rooms the space has that can't go along.
    pub left_out: usize,
    /// How many of the people get nothing, for want of an identity.
    pub without_identity: usize,
}

/// One room whose older messages can go along with an invitation.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SharingAheadRoomSnapshot {
    /// `room:<k>`.
    pub room: String,
    /// Whether they do.
    pub ticked: bool,
}

/// Who asks to join one room (D742): nobody by name.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RequestsSnapshot {
    /// `acct:<n>`: the account that may answer.
    pub account: String,
    /// `room:<k>`.
    pub room: String,
    /// `user:<k>` of each who is listed, the newest first.
    pub people: Vec<String>,
    /// How many ask, those who are not listed included.
    pub total: usize,
}

/// The question before people are acted on (D470): nobody by name.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ActingSnapshot {
    /// The panel it stands in.
    pub panel: u64,
    /// `invite`, `remove`, `ban`, `unban` or `set_level`.
    pub act: String,
    /// The power level a change of role gives.
    pub level: Option<i64>,
    /// `checking`, `asked`, `acting` or `finished`.
    pub stage: String,
    /// Each person in each room it is about.
    pub people: Vec<ActedOnSnapshot>,
    /// How many agreeing would act on.
    pub going: usize,
    /// Whether it only shows what would happen, as `--dry-run` asks for
    /// (protocol 60).
    #[serde(default)]
    pub dry_run: bool,
    /// Whether the rooms of the space are taken in; none where the question
    /// is not about a space.
    pub space_rooms: Option<bool>,
    /// How far back their messages are deleted too, as a time such as `1h`
    /// (protocol 93).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delete_past: Option<String>,
    /// Whether the question can have their messages deleted too
    /// (protocol 93).
    #[serde(default)]
    pub offers_delete: bool,
    /// The reason's length.
    pub reason_chars: usize,
    /// The older messages that go along with an invitation to a space;
    /// none where none can (protocol 85).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ahead: Option<SharingAheadSnapshot>,
}

/// One person in one room of the question before people are acted on.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ActedOnSnapshot {
    /// `room:<k>`.
    pub room: String,
    /// `user:<k>`.
    pub user: String,
    /// What the act would do or did, by its name, once that is known.
    pub answer: Option<String>,
}

/// One line of a Manage view: a thing a room or a space is set to.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ManageLineSnapshot {
    /// What it sets, such as `join`, `level.ban` or `entry.31`: the end of
    /// its `kyubi.panel.manage.<p>.` accessibility ID.
    pub line: String,
    /// Its value as edited, in words; a text field's length alone.
    pub value: String,
    /// Whether it holds a change that waits to be saved.
    pub changed: bool,
    /// Whether the panel's account may not change it.
    pub locked: bool,
}

/// One line of a page for several rooms.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SeveralLineSnapshot {
    /// What it sets, such as `notifications.messages.level`: the end of its
    /// `kyubi.panel.several_rooms.<p>.line.` accessibility ID.
    pub line: String,
    /// What the rooms have: `same`, `different`, `unread` where some could
    /// not be read, or `nowhere`.
    pub state: String,
    /// The place of the chosen value among those it offers, from 0.
    pub chosen: Option<usize>,
    /// How many values it offers.
    pub offers: usize,
    /// Whether a value was chosen for all the rooms.
    pub edited: bool,
    /// Whether it cannot be changed.
    pub locked: bool,
    /// How many warnings stand under it.
    pub warnings: usize,
}

/// One change in the list of a page for several rooms.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SeveralChangeSnapshot {
    /// `room:<k>`.
    pub room: String,
    /// What it sets, as the page's line names it.
    pub line: String,
    /// Whether it is to be made.
    pub on: bool,
    /// What became of it: `done` or `not`.
    pub told: Option<String>,
}

/// The window's messages to several rooms. No room is named, and neither is
/// the message's text.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct BroadcastSnapshot {
    /// The one being prepared: its picker, or its question.
    pub flow: Option<BroadcastFlowSnapshot>,
    /// The one being sent.
    pub run: Option<BroadcastRunSnapshot>,
    /// How many rooms the last one did not reach.
    pub unsent: usize,
}

/// A message to several rooms before it is sent.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct BroadcastFlowSnapshot {
    /// `reading`, `picking`, `checking`, `asking` or `confirming`.
    pub stage: String,
    /// Whether the picker is drawn.
    pub picker: bool,
    /// Whether a file is sent, with the message as its caption (D232).
    #[serde(default)]
    pub file: bool,
    /// The picker's rows, top to bottom; `kyubi.broadcast.row.<place>` names
    /// each.
    pub rows: Vec<BroadcastRowSnapshot>,
    /// The selected row's place.
    pub selected: usize,
    /// Each account the ticked rooms go through, with how many of them.
    pub accounts: Vec<BroadcastShareSnapshot>,
    /// How many rooms a flag or a retry named that cannot receive.
    pub left_out: usize,
    /// How many rooms a tick on several, a flag or a retry passed over
    /// because they are kept out of messages to several rooms.
    pub passed_over: usize,
    /// How many rooms the last tick left with the account they had.
    pub left_first: usize,
}

/// A row of the picker.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct BroadcastRowSnapshot {
    /// `window`, `relation`, `group`, `account`, `space`, `room` or
    /// `thread`.
    pub kind: String,
    /// How deep it stands, from 0.
    pub depth: usize,
    /// `none`, `some` or `all`.
    pub checked: String,
    /// `not_joined`, `space`, `upgraded`, `cannot_send`, `no_threads`,
    /// `kept_out`, `keep_out_unread` or `offline`; none for a row that can be
    /// ticked.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub barred: Option<String>,
    /// Whether it is folded.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub folded: bool,
}

/// One account of a message to several rooms.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct BroadcastShareSnapshot {
    /// `acct:<n>`.
    pub account: String,
    /// How many rooms and threads it sends to.
    pub rooms: usize,
}

/// How far a message to several rooms is.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct BroadcastRunSnapshot {
    /// Rooms and threads that have it.
    pub sent: usize,
    /// Those whose send failed.
    pub failed: usize,
    /// Those being sent to.
    pub sending: usize,
    /// Those not begun.
    pub waiting: usize,
}

/// One profile (D134).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ProfileSnapshot {
    /// Its number for as long as kyubi runs, which accessibility IDs use.
    #[serde(rename = "ref")]
    pub reference: u32,
    /// What it is called, or a length marker.
    pub label: String,
    /// `shown`, `background`, `stopping`, `inactive` or `waiting`: to be
    /// connected once a profile it never runs together with has been gone
    /// for a while.
    pub state: String,
    /// How many accounts it has, whether they run or not.
    pub accounts: usize,
    /// How many mentions wait in it, while it runs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mentions: Option<u64>,
    /// Whether it is not active and connecting it would show a server an
    /// address that an active profile's accounts already use.
    pub shares_address: bool,
}

/// The profile switcher.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SwitcherSnapshot {
    /// What it asks for: `profile`, or the name of a new one (`new_label`)
    /// or of one there is (`label`), or where an account moves to
    /// (`move_to`, and `new_for` for the name of a new one), or what becomes of
    /// the accounts of a profile to be deleted (`delete`) and of one of them
    /// (`fate`), or whether to disconnect others for a profile (`disconnect`)
    /// or to leave out the rest of its wait (`connect_now`).
    pub asking: String,
    /// The number of the profile selected in it, or for `delete` of the
    /// account in the list, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<u32>,
}

/// The question about a link from outside Kyubi. It never holds the link.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct LinkQuestionSnapshot {
    /// What it is about: a `matrix` link, a link to a `setting`, or whether
    /// to `join` the room that a link names.
    pub about: String,
    /// How many answers it has. The last opens nothing.
    pub answers: usize,
    /// The one that is chosen, counted from 0.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub chosen: Option<usize>,
}

/// The open media viewer (D301).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ViewerSnapshot {
    /// The panel whose image or text file it shows.
    pub panel: u64,
    /// The row the file is in, as `msg:<k>`; none for the picture of a
    /// person view (protocol 51).
    pub row: Option<String>,
    /// `loading`, `shown`, `too_large`, `held`, `not_text` (protocol 61) or
    /// `failed`; of a video `ready`, `playing`, `paused`, `waiting` or `done`
    /// in place of `shown` (protocol 83).
    pub image: String,
    /// What the image does (D750, protocol 84): `plays`, `holds` its frame,
    /// `ended` after its last round, or `still`.
    pub motion: String,
    /// What a text file is shown as (D570, protocol 61): `text`, or for a
    /// Markdown file `document` or `source`
    /// (`media_viewer::ToggleSource`); none for an image, and until it is
    /// there.
    #[serde(default)]
    pub text: Option<String>,
    /// The number of the line at the top of a text file (protocol 61); none
    /// while a document is shown.
    #[serde(default)]
    pub line: Option<u32>,
    /// Where a video is, in milliseconds (protocol 83).
    #[serde(default)]
    pub position_ms: Option<u64>,
    /// How long it is, as far as it says so (protocol 83).
    #[serde(default)]
    pub length_ms: Option<u64>,
    /// How loud videos play, in hundredths (protocol 83).
    #[serde(default)]
    pub volume: Option<u8>,
    /// Whether they are muted (protocol 83).
    #[serde(default)]
    pub muted: Option<bool>,
    /// The scale in thousandths of a device pixel for each image pixel; none
    /// while the image is fitted to the window.
    pub scale: Option<u32>,
    /// Its place among the panel's images and text files, from 1; none once its row has
    /// left the loaded ones.
    pub nth: Option<usize>,
    /// How many images and text files the panel has loaded.
    pub count: usize,
}

/// How the process delivers desktop notifications. An automation session
/// withholds every one from the operating system.
#[derive(Serialize, Deserialize, schemars::JsonSchema, Default)]
pub struct NotificationsSnapshot {
    /// `system` (posted to the operating system) or `withheld` (decided
    /// and recorded, never posted).
    pub delivery: String,
    /// How many were posted to the operating system.
    pub posted: u64,
    /// How many the core said to show and were withheld.
    pub withheld: u64,
    /// Whether "do not disturb" is on.
    #[serde(default)]
    pub do_not_disturb: bool,
    /// How many unread messages notify, over the profiles that
    /// `notifications.taskbar.badge_profiles` counts: what the window title shows
    /// (since protocol 66; the shown profile's mentions before, D830).
    #[serde(default)]
    pub badge: u64,
    /// What the taskbar's icon shows of them, or would where the session
    /// withholds it: `none`, `dot` or `number` (protocol 66, D830).
    #[serde(default)]
    pub icon_badge: String,
    /// Whether the icon asks for attention, or would (protocol 66, D831).
    #[serde(default)]
    pub icon_flashing: bool,
    /// How many times it has started to (protocol 66, D831).
    #[serde(default)]
    pub icon_flashes: u64,
    /// The latest notification's title, posted or withheld, or a length
    /// marker.
    #[serde(default)]
    pub latest_title: Option<String>,
    /// The latest notification's body, or a length marker.
    #[serde(default)]
    pub latest_body: Option<String>,
    /// How many accounts are muted for a while (protocol 42, D340).
    #[serde(default)]
    pub muted_accounts: usize,
    /// How many rooms are, over all accounts (protocol 42, D340).
    #[serde(default)]
    pub muted_rooms: usize,
    /// The dialog of mutes and of "Does this notify?", while it is open
    /// (protocol 42, D340, D342).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub dialog: Option<QuietDialogSnapshot>,
}

/// The dialog of mutes and of "Does this notify?".
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct QuietDialogSnapshot {
    /// Its title, or a length marker: it may name a room or an account.
    pub title: String,
    /// What it says, a line for each paragraph.
    pub text: String,
    /// Its buttons, by the last part of their IDs, `kyubi.quiet.choice.<id>`.
    pub choices: Vec<String>,
    /// The button of the level that is set, in the dialog of the levels
    /// (protocol 63, D500).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<String>,
    /// Its checkboxes that are ticked, by ID (protocol 77, D506).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ticked: Vec<String>,
    /// Which button is selected, from 0.
    pub selected: usize,
}

/// One label of hint mode.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct HintSnapshot {
    /// The label's letters.
    pub label: String,
    /// The target, by its `accessibility_id`: `kyubi.group.<index.generation>`
    /// for a tab group, and for any other element that can be pressed the
    /// id it carries in the accessibility tree (protocol 31, D122).
    pub target: String,
}

/// One log record's outline: names and types, and values only of the
/// fields asked for.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct LogOutline {
    /// The record's sequence number in this run.
    pub seq: u64,
    /// When it was recorded, in Unix milliseconds.
    pub time_ms: u64,
    /// Its level.
    pub level: String,
    /// The module path that emitted it.
    pub target: String,
    /// The event's name.
    pub name: String,
    /// The fields of the spans it is in.
    pub spans: Vec<FieldOutline>,
    /// Its own fields.
    pub fields: Vec<FieldOutline>,
}

/// One field of a record.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct FieldOutline {
    /// The field's name.
    pub name: String,
    /// Its JSON type: `string`, `number` or `boolean`.
    #[serde(rename = "type")]
    pub kind: String,
    /// Its stored, redacted value, only when asked for by name.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
}

/// One account.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct AccountSnapshot {
    /// `acct:<n>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Its local `acct-id`, `acct-` and a random UUID: no Matrix
    /// identifier, and the same from one start to the next, where
    /// `acct:<n>` follows the rail (protocol 16). `fixture login` keeps it
    /// for the role it logged in.
    pub id: String,
    /// Its label, or a length marker.
    pub label: String,
    /// `starting`, `syncing`, `offline`, `error`, `soft_logged_out`,
    /// `signed_out` or `stopped`; `removed` for an account removed in this
    /// session, whose `acct:<n>` stays its own (protocol 14); `locked`,
    /// `paused`, `waiting_for_tor` and `unsupported`, which a restored
    /// account can be in (protocol 16).
    pub state: String,
    /// How many rooms it lists.
    pub rooms: usize,
    /// How its last `account_manager::Recover` went: `recovering`,
    /// `recovered` or `failed`; none before one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery: Option<String>,
    /// The encryption states its marker shows, device first:
    /// `unverified_device`, then `recovery_not_set_up` or
    /// `recovery_incomplete`; empty when none has a mark (protocol 20).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub marks: Vec<String>,
}

/// A panel's view model.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PanelModel {
    /// The navigator (D38).
    Navigator {
        /// The browsed account, `acct:<n>`; none before any account.
        account: Option<String>,
        /// The account rail: one marker per account of the window's profile.
        rail: Vec<RailSnapshot>,
        /// The pinned tabs, then the browsed account's space tabs.
        tabs: Vec<TabSnapshot>,
        /// The text in the filter field, or a length marker; none while it
        /// is empty (protocol 24).
        #[serde(default)]
        filter: Option<String>,
        /// The order of the rooms: `recent`, `name` or `space-order`, the
        /// `interface.navigator.sort` of the browsed account (protocol 36) or of the
        /// space shown (protocol 50).
        #[serde(default)]
        sort: Option<String>,
        /// Whether that order is the shown space's own (D450, protocol 50).
        #[serde(default)]
        sort_own: bool,
        /// `compact` or `preview`, the browsed account's `interface.navigator.rows`
        /// (protocol 36).
        #[serde(default)]
        rows: Option<String>,
        /// The dialog that creates a room or a space or joins one, while it
        /// is open in place of the rows (protocol 36).
        #[serde(default)]
        create: Option<CreateJoinSnapshot>,
        /// The question before a room is left, while it waits (D280,
        /// protocol 39).
        #[serde(default)]
        leaving: Option<LeavingSnapshot>,
        /// The question before several rooms are left (D1010, protocol 77).
        #[serde(default)]
        rooms: Option<RoomsSnapshot>,
        /// The rows shown, each seen through the browsed account: the
        /// chosen tab's rooms and subspaces as a tree, or what the filter
        /// lists.
        entries: Vec<EntrySnapshot>,
        /// The report dialog, while it is open (`reporting::ReportRoom`
        /// for the selected room).
        #[serde(default)]
        report: Option<ReportSnapshot>,
    },
    /// A timeline of (account, room).
    Timeline {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// The loaded message and event rows, oldest first.
        rows: Vec<RowSnapshot>,
        /// How many other people are typing in the room, whom
        /// `kyubi.panel.timeline.<p>.typing` names (D186, protocol 38).
        #[serde(default)]
        typing: usize,
        /// How many characters the composer's draft holds.
        draft_chars: usize,
        /// `msg:<k>`: the selected row.
        selected: Option<String>,
        /// Whether the selected row is drawn as selected: only while the
        /// panel's list holds the keys, as of the last frame.
        #[serde(default)]
        selection_shown: bool,
        /// `msg:<k>`: the row the next message replies to.
        reply_to: Option<String>,
        /// What the bell on the reply says, while one is shown: `notifies`
        /// or `silent` (protocol 85).
        #[serde(default)]
        reply_bell: Option<String>,
        /// `msg:<k>`: the row the composer edits (protocol 48).
        #[serde(default)]
        editing: Option<String>,
        /// The question before a deletion, while it waits (protocol 48).
        #[serde(default)]
        deletion: Option<Box<DeletionSnapshot>>,
        /// What of the messages failed to be sent, while something did
        /// (protocol 48).
        #[serde(default)]
        unsent: Option<Box<UnsentSnapshot>>,
        /// What the room says of its members' changed identities, until it
        /// is settled (protocol 84).
        #[serde(default)]
        identity: Option<Box<IdentitySnapshot>>,
        /// The composer's completion menu, while it is open (protocol 51).
        #[serde(default)]
        completion: Option<Box<CompletionSnapshot>>,
        /// The mode of the composer, with Vim's keys (protocol 64).
        #[serde(default)]
        vim: Option<VimSnapshot>,
        /// The slash command the composer holds, while it holds one
        /// (protocol 60).
        #[serde(default)]
        command: Option<Box<CommandSnapshot>>,
        /// The question before rooms are joined or left by a command
        /// (protocol 60).
        #[serde(default)]
        rooms: Option<Box<RoomsSnapshot>>,
        /// The emoji picker, while it is open over this panel (protocol 51).
        #[serde(default)]
        emoji_picker: Option<Box<EmojiPickerSnapshot>>,
        /// The pinned-events list above the rows, while it is shown.
        #[serde(default)]
        pinned: Option<PinnedSnapshot>,
        /// The report dialog, while it is open.
        #[serde(default)]
        report: Option<ReportSnapshot>,
        /// The confirmation before acting on a row decrypted with another
        /// account's keys, while it waits (D46).
        confirm: Option<ConfirmSnapshot>,
        /// The confirmation `writing.composer.confirm_send` asks for, while a send
        /// waits for it.
        #[serde(default)]
        send_as: Option<SendAsSnapshot>,
        /// The question about a long message, while it waits (D670,
        /// protocol 64).
        #[serde(default)]
        long_message: Option<LongMessageSnapshot>,
        /// Whether the room is read-only for the account, so that a notice
        /// stands in place of the composer (D350, protocol 45).
        #[serde(default)]
        read_only: bool,
        /// The question before text copied as another account is pasted, or
        /// a length marker, while it waits (D351, protocol 45).
        #[serde(default)]
        paste: Option<String>,
        /// A link's question, while it waits (protocol 18).
        #[serde(default)]
        link: Option<Box<LinkAskSnapshot>>,
        /// What stands in place of the composer where the account was put out
        /// of the room (D438, protocol 75).
        #[serde(default)]
        put_out: Option<PutOutSnapshot>,
        /// The poll dialog, while it is open (polls module).
        #[serde(default)]
        poll: Option<PollDraftSnapshot>,
        /// The attachment review dialog, while it is open.
        #[serde(default)]
        attachment: Option<Box<AttachmentReviewSnapshot>>,
        /// The invite dialog, while it is open (protocol 20).
        #[serde(default)]
        invite: Option<InviteDialogSnapshot>,
        /// The room's invites through the panel's account that failed and
        /// wait for the user's choice, oldest first (protocol 20).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        failed_invites: Vec<FailedInviteSnapshot>,
        /// The older messages that others offer in the room (D1101,
        /// protocol 84).
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        offered_history: Vec<OfferedHistorySnapshot>,
        /// Whom the user invited to a space and who lacks keys to messages
        /// of this room (D1107, protocol 85).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        lacking_keys: Option<LackingKeysSnapshot>,
        /// The invitation shown in the place of the rows, or the account's
        /// request to join (D280, protocol 39).
        #[serde(default)]
        invitation: Option<Box<InvitationSnapshot>>,
        /// The question before the room is left, while it waits (D280,
        /// protocol 39).
        #[serde(default)]
        leaving: Option<Box<LeavingSnapshot>>,
        /// The member sidebar, while it is drawn: a `Members` model of the
        /// panel's room, whose report dialog is the panel's `report`
        /// (protocol 24).
        #[serde(default)]
        members: Option<Box<PanelModel>>,
        /// The room's threads at the timeline's side, while they are drawn: a
        /// `ThreadList` model of the panel's room (protocol 62).
        #[serde(default)]
        threads: Option<Box<PanelModel>>,
    },
    /// A settings editor: the window's, or one of a room or a space.
    Settings {
        /// `acct:<n>` for the account whose tab is shown (protocol 65), or
        /// whose room or space it is; none for the other tabs.
        account: Option<String>,
        /// `room:<k>` for the editor of a room or a space, where a list or a
        /// panel names it too (protocol 44).
        #[serde(default)]
        room: Option<String>,
        /// Whether it asks before it resets everything the room sets of its
        /// own (protocol 44).
        #[serde(default)]
        resetting: bool,
        /// Its scope tabs: `application`, `profile:<name>` and `acct:<n>`
        /// for each account of the profile (protocol 65), or `room` or
        /// `space` alone (protocol 44).
        targets: Vec<SettingsTargetSnapshot>,
        /// The edited file's format: `jsonc`, `toml` or `yaml`.
        format: String,
        /// The YAML style notice (D40), while the edited file is YAML.
        notice: Option<String>,
        /// Whether the value field is open.
        editing: bool,
        /// How many characters the value field holds.
        draft_chars: usize,
        /// The value selected in the open list of a setting's values
        /// (protocol 34).
        #[serde(default)]
        choosing: Option<String>,
        /// What is searched for, or a length marker (protocol 34).
        #[serde(default)]
        search: String,
        /// How many settings there are, listed or not (protocol 34).
        #[serde(default)]
        total: usize,
        /// The editor's last message: a write's outcome or a refusal. It
        /// names the step, never a value.
        message: Option<String>,
        /// Whether that message reports a failure.
        error: bool,
        /// What is said of the settings shown while they are open in a text
        /// editor (protocol 63).
        #[serde(default)]
        text_edit: Option<TextEditSnapshot>,
        /// The areas folded in the list of sections, by name (protocol 91).
        #[serde(default)]
        folded: Vec<String>,
        /// The settings the search lists, in the editor's order.
        rows: Vec<SettingRowSnapshot>,
    },
    /// A space browser: one space's children, browsed as one account
    /// (features-and-mscs.md, Spaces).
    SpaceBrowser {
        /// `acct:<n>`: the account the panel browses as, which alone pages
        /// the space's hierarchy.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `space:<k>`: the space as the window interns it; kept when the
        /// panel browses as another account.
        space: String,
        /// The space's name, or a length marker.
        space_name: String,
        /// `more`, `loading`, `end` or `failed`.
        paging: String,
        /// How many more rooms the space names, of which nothing is known
        /// until the homeserver has answered (protocol 99).
        waiting: usize,
        /// The children with a row, in the space's order.
        entries: Vec<SpaceEntrySnapshot>,
        /// `room:<k>`: the child the browser asks to join, while it waits.
        confirm: Option<String>,
        /// A child's summary, while the browser shows it (`spaces::Preview`).
        preview: Option<SpacePreviewSnapshot>,
        /// The leave question, while it waits (`spaces::Leave`).
        leave: Option<SpaceLeaveSnapshot>,
        /// An edit of the space's children, while it waits
        /// (`spaces::AddChild`, `spaces::RemoveChild`).
        #[serde(default)]
        edit: Option<SpaceEditSnapshot>,
    },
    /// A thread panel: one thread's rows, seen through one account
    /// (features-and-mscs.md, Threads).
    Thread {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// `thread:<k>`.
        thread: String,
        /// The root's sender, or a length marker, once loaded.
        root_sender: Option<String>,
        /// The root's text, or a length marker, once loaded.
        root_text: Option<String>,
        /// The loaded rows, oldest first, the root among them.
        rows: Vec<RowSnapshot>,
        /// How many characters the composer's draft holds.
        draft_chars: usize,
        /// `msg:<k>`: the selected row.
        selected: Option<String>,
        /// `msg:<k>`: the message of the thread that the next one replies to
        /// (protocol 98).
        #[serde(default)]
        reply_to: Option<String>,
        /// What the bell on the reply says, while one is shown: `notifies`
        /// or `silent` (protocol 98).
        #[serde(default)]
        reply_bell: Option<String>,
        /// The report dialog, while it is open (protocol 98).
        #[serde(default)]
        report: Option<ReportSnapshot>,
        /// The confirmation before acting on a row decrypted with another
        /// account's keys, while it waits (D46, protocol 98).
        #[serde(default)]
        confirm: Option<ConfirmSnapshot>,
        /// `unavailable`, `unknown`, `unsubscribed` or `subscribed`.
        subscription: String,
        /// Whether subscribing is offered here (TH-11).
        subscription_offered: bool,
        /// `none`, `quiet`, `unread` or `mention` (TH-5).
        mark: String,
        /// What the thread adds to its room's count.
        count: u64,
        /// Its unread mentions.
        mentions: u64,
        /// `msg:<k>`: the row the composer edits (protocol 48).
        #[serde(default)]
        editing: Option<String>,
        /// The question before a deletion, while it waits (protocol 48).
        #[serde(default)]
        deletion: Option<Box<DeletionSnapshot>>,
        /// What of the messages failed to be sent, while something did
        /// (protocol 48).
        #[serde(default)]
        unsent: Option<Box<UnsentSnapshot>>,
        /// What the room says of its members' changed identities, until it
        /// is settled (protocol 84).
        #[serde(default)]
        identity: Option<Box<IdentitySnapshot>>,
        /// The composer's completion menu, while it is open (protocol 51).
        #[serde(default)]
        completion: Option<Box<CompletionSnapshot>>,
        /// The mode of the composer, with Vim's keys (protocol 64).
        #[serde(default)]
        vim: Option<VimSnapshot>,
        /// The slash command the composer holds, while it holds one
        /// (protocol 60).
        #[serde(default)]
        command: Option<Box<CommandSnapshot>>,
        /// The question before rooms are joined or left by a command
        /// (protocol 60).
        #[serde(default)]
        rooms: Option<Box<RoomsSnapshot>>,
        /// The emoji picker, while it is open over this panel (protocol 51).
        #[serde(default)]
        emoji_picker: Option<Box<EmojiPickerSnapshot>>,
        /// The confirmation `writing.composer.confirm_send` asks for, while a reply
        /// waits for it.
        #[serde(default)]
        send_as: Option<SendAsSnapshot>,
        /// The question about a long message, while it waits (D670,
        /// protocol 64).
        #[serde(default)]
        long_message: Option<LongMessageSnapshot>,
        /// Whether the room is read-only for the account, so that a notice
        /// stands in place of the composer (D350, protocol 45).
        #[serde(default)]
        read_only: bool,
        /// The question before text copied as another account is pasted, or
        /// a length marker, while it waits (D351, protocol 45).
        #[serde(default)]
        paste: Option<String>,
        /// The question a link asks before it opens, while it waits.
        #[serde(default)]
        link: Option<Box<LinkAskSnapshot>>,
        /// What stands in place of the composer where the account was put out
        /// of the room (D438, protocol 75).
        #[serde(default)]
        put_out: Option<PutOutSnapshot>,
        /// The attachment review dialog, while it is open (protocol 85).
        #[serde(default)]
        attachment: Option<Box<AttachmentReviewSnapshot>>,
    },
    /// A members view of (account, room): the members of one membership,
    /// in the core's order under the filter.
    Members {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// `loading`, `shown` or `failed`.
        state: String,
        /// The membership shown: `joined`, `invited`, `left` or `banned`.
        membership: String,
        /// The filter's text, or a length marker; empty for no filter.
        filter: String,
        /// The members of that membership the filter keeps, in the core's
        /// order (`member_order`).
        members: Vec<MemberSnapshot>,
        /// `user:<k>`: the selected member.
        selected: Option<String>,
        /// The report dialog, while it is open (`reporting::ReportUser`).
        #[serde(default)]
        report: Option<ReportSnapshot>,
        /// The question before a new direct chat with a member, while it
        /// waits (`room::StartDm`; protocol 23).
        #[serde(default)]
        chat: Option<ChatAskSnapshot>,
    },
    /// A Manage view of (account, room): what the room is set to, and the
    /// changes that wait to be saved (D471, protocol 46). No server's name
    /// is in it.
    Manage {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// `loading`, `shown` or `failed`.
        state: String,
        /// Whether it is a space.
        space: bool,
        /// The lines, in order.
        lines: Vec<ManageLineSnapshot>,
        /// The selected line's place, from 0.
        selected: usize,
        /// How many changes wait to be saved.
        changes: usize,
        /// How far a save is: `checking`, `asked` or `saving`. Or how far an
        /// upgrade of the room is: `upgrade_looking`, `upgrade_asked` or
        /// `upgrade_running`.
        saving: Option<String>,
        /// What the question before a save warns of, each by its name.
        questions: Vec<String>,
        /// How many reasons are shown why something was not saved.
        problems: usize,
    },
    /// A page that sets several rooms together (D1020, protocol 83): its
    /// lines, or the list of changes that waits for an answer. No value
    /// somebody wrote is in it.
    SeveralRooms {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `everyone` for what everyone in the rooms sees, `mine` for
        /// Kyubi's own settings.
        side: String,
        /// `room:<k>` of each room and space it is about.
        rooms: Vec<String>,
        /// Whether the rooms' values were read.
        read: bool,
        /// The lines, in order.
        lines: Vec<SeveralLineSnapshot>,
        /// The place of the selected line, or change, from 0.
        selected: usize,
        /// How many settings would be changed.
        settings: usize,
        /// How far the list of changes is: `asking`, `making` or `made`.
        review: Option<String>,
        /// The list's changes, in order.
        changes: Vec<SeveralChangeSnapshot>,
        /// How many of them are to be made.
        to_make: usize,
    },
    /// A search view (D360, protocol 43): the messages of one room, of
    /// every room of the account or of every account (protocol 74) that hold
    /// what is typed, newest first.
    Search {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// How far it looks: `room`, `account` or `all`.
        scope: String,
        /// How many accounts are not searched, as they are paused or stopped.
        left_out: usize,
        /// `room:<k>`: the room searched; none for every room.
        room: Option<String>,
        /// That room's name, or a length marker.
        room_name: Option<String>,
        /// What is typed, or a length marker; empty for nothing.
        query: String,
        /// `searching`, `shown` or `failed`.
        state: String,
        /// How many messages were found, shown or not.
        found: usize,
        /// Whether there are exactly as many, or at most.
        exact: bool,
        /// How many messages were looked through; one that several accounts
        /// have counts for each.
        looked: usize,
        /// How many could not be decrypted.
        unreadable: usize,
        /// What the view says of the messages that are not on this computer
        /// (D893). It names no room and nobody.
        here: Option<String>,
        /// Where the view asks how far back to fetch old messages, what is
        /// picked, as the setting `messages.search.history` has it.
        asks_depth: Option<String>,
        /// Whether older messages can be loaded: `never`, `can`,
        /// `loading`, `failed` or `start`, when the whole room is loaded.
        older: String,
        /// The messages shown.
        results: Vec<FoundSnapshot>,
        /// `found:<n>`: the selected message.
        selected: Option<String>,
    },
    /// A room info view (D362, protocol 43). The room's address and ID are
    /// not here.
    RoomInfo {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// `loading`, `shown` or `unknown`.
        state: String,
        /// The room's topic, or a length marker.
        topic: Option<String>,
        /// Whether it has an address to copy.
        has_address: bool,
        /// How many members have joined it.
        joined: u64,
        /// How many are invited.
        invited: u64,
        /// Whether it is encrypted, once the account knows.
        encrypted: Option<bool>,
        /// Who can join it: `public`, `invite`, `knock`, `restricted`,
        /// `knock_restricted`, `private` or `other`.
        join_rule: Option<String>,
        /// Who can read it: `world_readable`, `shared`, `invited`,
        /// `joined` or `other`.
        history: Option<String>,
        /// The account's own role, as a member's.
        role: Option<String>,
        /// The room version.
        version: Option<String>,
        /// Where the room's keys go from this device: `goes` to the key
        /// backup, `stays`, `waits` for the settings, or `no_backup`; none
        /// where that isn't known or there are none (protocol 99).
        key_backup: Option<String>,
    },
    /// A person view (D440, protocol 51): who somebody is, as one account
    /// knows them. The user ID, the device IDs and what is in the profile
    /// fields kyubi does not know are not here.
    Person {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`: the room they were met in.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// `user:<k>`.
        user: String,
        /// `loading`, `shown` or `unknown`.
        state: String,
        /// Whether it is the account's own user.
        own: bool,
        /// Their display name, or a length marker.
        name: Option<String>,
        /// Their large picture: `loading`, `shown`, `held`, `too_large`,
        /// `failed` or `updated`; none where they have none.
        picture: Option<String>,
        /// The same of their banner.
        banner: Option<String>,
        /// Whether the account verified them: `unknown`, `no`, `yes` or
        /// `changed`.
        verified: Option<String>,
        /// Their membership of the room, as a member's.
        membership: Option<String>,
        /// How far asking for the profile got: `no`, `running`,
        /// `answered`, `missing` or `failed`.
        profile: Option<String>,
        /// The profile's own display name, or a length marker, as the next
        /// four.
        profile_name: Option<String>,
        /// Their status.
        status: Option<String>,
        /// Their pronouns.
        pronouns: Option<String>,
        /// What they wrote about themselves.
        bio: Option<String>,
        /// The time it is for them.
        time: Option<String>,
        /// How many profile fields kyubi does not know.
        other_fields: usize,
        /// Whether those are shown.
        fields_open: bool,
        /// Their devices, as the account knows them.
        devices: Vec<PersonDeviceSnapshot>,
        /// Whether the account blocks them with all their devices, those they
        /// add later too; none where that is not known (protocol 95).
        blocked: Option<bool>,
        /// What `person::BlockPerson` does: `block` or `unblock` (protocol
        /// 95).
        block_button: Option<String>,
        /// Whether the account keeps the list of devices up to date.
        devices_followed: bool,
        /// How far asking for the devices got, as `profile`.
        devices_asked: Option<String>,
        /// `acct:<n>`: the account the names of devices came through, where
        /// the panel's own has none (protocol 64).
        names_through: Option<String>,
        /// The rooms the person shares with the profile's accounts.
        rooms: Vec<PersonRoomSnapshot>,
        /// The spaces (protocol 64).
        spaces: Vec<PersonRoomSnapshot>,
        /// How far the panel's account got asking for those, as `profile`.
        rooms_asked: Option<String>,
        /// What the panel says of asking for them through all accounts, or a
        /// length marker (protocol 64).
        rooms_note: Option<String>,
        /// `shared:<k>`: the selected one of them.
        selected: Option<String>,
        /// `device:<k>`: the selected device (protocol 65).
        device: Option<String>,
        /// The question about a device, while it waits (protocol 65).
        block: Option<BlockAskSnapshot>,
        /// The question before a new direct chat, while it waits.
        chat: Option<ChatAskSnapshot>,
        /// The report dialog, while it is open (`reporting::ReportUser`).
        report: Option<ReportSnapshot>,
    },
    /// An event panel (D68): an event a timeline had not loaded, with its
    /// context, seen through one account. Read-only.
    Event {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// `pinned`, `thread` or `link`: what the timeline opened it from;
        /// `preview` for a preview of a room (`preview::Open`).
        opened_from: String,
        /// How the preview of a room stands, where it is one (D730).
        #[serde(default)]
        preview: Option<Box<RoomPreviewSnapshot>>,
        /// `loading`, `shown` or `failed`.
        state: String,
        /// The rows, oldest first.
        rows: Vec<RowSnapshot>,
        /// `msg:<k>`: the focused event's row, once loaded.
        target: Option<String>,
        /// `msg:<k>`: the selected row, the one `event::SelectRow` or a
        /// move (`event::SelectNextRow` and the others) selected, or else
        /// the focused event's.
        #[serde(default)]
        selected: Option<String>,
        /// The question a link asks before it opens, while it waits.
        #[serde(default)]
        link: Option<Box<LinkAskSnapshot>>,
    },
    /// A room's thread list, seen through one account.
    ThreadList {
        /// `acct:<n>`.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// `all` or `mine` (TH-10).
        filter: String,
        /// `loading`, `more`, `end` or `failed`.
        paging: String,
        /// The threads the filter shows, in the SDK's order.
        entries: Vec<ThreadEntrySnapshot>,
        /// `thread:<k>`: the selected thread.
        selected: Option<String>,
        /// Whether the room badge shows unread (TH-7).
        room_unread: bool,
        /// The room badge's count (TH-6).
        room_count: u64,
        /// The room badge's mentions (TH-6).
        room_mentions: u64,
    },
    /// The account manager: its selection and its device-rename dialog.
    AccountManager {
        /// `acct:<n>`: the selected account.
        selected: Option<String>,
        /// The rename dialog, while it is open.
        rename: Option<RenameSnapshot>,
        /// The removal dialog, while it is open (protocol 14).
        #[serde(default)]
        removal: Option<RemovalSnapshot>,
        /// The form for a new account, while it is open (protocol 25).
        #[serde(default)]
        add: Option<AddAccountSnapshot>,
        /// The form for another connection, while it is open (protocol
        /// 61).
        #[serde(default)]
        connection: Option<ConnectionSnapshot>,
        /// The list of the account's devices, while it is open (protocol
        /// 61).
        #[serde(default)]
        devices: Option<DevicesSnapshot>,
        /// The question about signing devices out or deactivating the
        /// account, while it is open (protocol 63).
        #[serde(default)]
        deed: Option<DeedSnapshot>,
        /// The lists of VPN exits, while they are open (protocol 96).
        #[serde(default)]
        exits: Option<ExitsSnapshot>,
        /// Whether the selected account has a VPN exit of its own
        /// (protocol 96).
        #[serde(default)]
        exit: bool,
        /// Whether the selected account is being reconnected (protocol 63).
        #[serde(default)]
        reconnecting: bool,
        /// Whether a change of its connection left the selected account
        /// stopped (protocol 63).
        #[serde(default)]
        left_stopped: bool,
        /// The selected account's Tor circuits, where it goes through Tor
        /// (protocol 93).
        #[serde(default)]
        circuit: Option<CircuitSnapshot>,
    },
    /// An account's verification panel: its verifications, each with the
    /// emoji to compare and the actions the app offers at its step, and the
    /// account's device, recovery and backup states. It never carries the
    /// recovery key, or what the recovery-key field holds.
    Verification {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// This device: `unknown`, `verified` or `unverified`.
        device: String,
        /// Recovery: `unknown`, `enabled`, `disabled` or `incomplete`.
        recovery: String,
        /// The key backup: `unknown`, `creating`, `enabling`, `resuming`,
        /// `enabled`, `downloading` or `disabling`.
        backup: String,
        /// The verifications, oldest first.
        flows: Vec<FlowSnapshot>,
        /// `flow:<k>`: the selected verification.
        selected: Option<String>,
        /// Whether the recovery key is shown now (never the key).
        recovery_key_shown: bool,
        /// Whether the recovery-key field is open (never its value).
        recovery_entry_open: bool,
        /// What the open form about a file of message keys does: `export`,
        /// `export_room` or `import`; never what it holds (protocol 99).
        key_file: Option<String>,
        /// Whether the account's own identity was replaced elsewhere, until
        /// the user settles it (protocol 84).
        #[serde(default)]
        replaced: bool,
        /// The latest recovery command: `setting_up`, `set_up`,
        /// `setup_failed`, `recovering`, `recovered` or `recovery_failed`.
        recovery_task: Option<String>,
        /// The latest copy of the recovery key: `copied`, `refused` (the
        /// platform cannot mark it), `failed` or `cleared`.
        clipboard: Option<String>,
        /// The reset of the account's identity, and what the panel asks
        /// (protocol 48).
        #[serde(default)]
        reset: Option<ResetSnapshot>,
    },
    /// The Features view: each account's feature modules, whether each is
    /// active for the account and why, and what its services last
    /// reported (protocol 19).
    Features {
        /// One row per (account, module), accounts in order, modules by ID.
        rows: Vec<FeatureRowSnapshot>,
    },
    /// A new-tab panel (D104, D112): what it lists for its filter, in order (protocol 30).
    NewTab {
        /// The filter's text, or a length marker; none while it is empty.
        filter: Option<String>,
        /// What it offers for the filter, in order.
        entries: Vec<NewTabEntrySnapshot>,
        /// The selected entry's position in `entries`; none when it is empty.
        selected: Option<usize>,
    },
    /// The inbox (D430, D433): the unread messages of every account of the
    /// window that would have notified, under their rooms, and the
    /// invitations.
    Inbox {
        /// The tab shown (D437): `messages`, which was `notifications` before
        /// protocol 92, `invites`, `requests` (protocol 80) or `removals`
        /// (protocol 92).
        tab: String,
        /// Which messages the first tab lists: `all`, `mentions`, `direct`
        /// or `threads`.
        filter: String,
        /// Whether the messages already read are listed.
        show_read: bool,
        /// How many messages, invitations, requests to join and removals
        /// wait, whatever the tab and the filter.
        waiting: usize,
        /// How many of them are invitations.
        invites: usize,
        /// How many of them are requests to join a room (protocol 80).
        #[serde(default)]
        requests: usize,
        /// How many of them are removals from a room, bans and messages that
        /// somebody else deleted (protocol 92).
        #[serde(default)]
        removals: usize,
        /// How many rooms are still to be looked through for older unread
        /// messages (D434).
        to_look: usize,
        /// The rows, in order.
        rows: Vec<InboxRowSnapshot>,
        /// The selected row's position in `rows`.
        selected: Option<usize>,
        /// How many rooms the open question would mark read.
        asking: Option<usize>,
        /// The question about an invitation, where one is open.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        leaving: Option<Box<LeavingSnapshot>>,
    },
    /// The background tasks (D680): nobody and no room by name
    /// (protocol 74).
    Tasks {
        /// The tasks that are listed, in order.
        tasks: Vec<TaskSnapshot>,
        /// The selected row's position among the tasks and the steps that
        /// are listed.
        selected: Option<usize>,
        /// How many tasks go on.
        active: usize,
        /// How many ended with a part not done and were not looked at since.
        missed: usize,
    },
    /// The theme editor (D889).
    ThemeEditor {
        /// The id of the theme that the tab's part comes from.
        theme: String,
        /// Whether that is the user's own.
        own: bool,
        /// `colours`, `shape`, `text` or `icons`.
        tab: String,
        /// The slider the keys move: `lightness`, `colourfulness` or `hue`.
        slider: String,
        /// `field`, `choices`, `themes` or `name`, while one is open.
        open: Option<String>,
        /// Whether a click in the window selects the colour drawn there.
        pointing: bool,
        /// How many changes are not saved.
        unsaved: usize,
        /// The values of the tab, in order.
        rows: Vec<ThemeRowSnapshot>,
    },
    /// The 2D profile network map (D1070, protocol 84): counts, active controls,
    /// and the currently inspected node. Never carries a Matrix identifier.
    NetworkMap {
        /// Visible space count.
        spaces: usize,
        /// Visible room count.
        rooms: usize,
        /// Visible locally observed person count.
        people: usize,
        /// Visible own-account count.
        accounts: usize,
        /// Visible canonical space edges.
        canonical_edges: usize,
        /// Visible non-canonical listed space edges.
        listed_edges: usize,
        /// Lines between two people.
        people_lines: usize,
        /// How many nodes the map is narrowed to, with their connections; 0
        /// when it shows everything.
        chosen: usize,
        /// How many connections from a chosen node are shown.
        connections: u32,
        /// How many nodes the user hid.
        hidden: usize,
        /// Direct chats as `lines`, as `rooms`, or `hidden`.
        direct_chats: String,
        /// Whether replies and mentions are lines between people.
        talk_lines: bool,
        /// Whether every node is a circle.
        circles: bool,
        /// Whether a node's colour says what it is.
        type_colours: bool,
        /// Whether nodes show their pictures.
        pictures: bool,
        /// Whether a space's size counts the members of its rooms.
        space_rooms: bool,
        /// Filtered account (`acct:<n>`), or `None` for all accounts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        account_filter: Option<String>,
        /// `dual`, `members`, or `activity`.
        size_mode: String,
        /// `24h`, `7d`, `30d`, or `all`.
        window: String,
        /// `auto`, `all`, or `none`.
        labels: String,
        /// Whether space hierarchy arcs are shown.
        show_hierarchy: bool,
        /// Whether canonical space hulls are shown.
        show_hulls: bool,
        /// Whether locally observed people are shown.
        show_people: bool,
        /// Whether live message signals are enabled.
        live_signals: bool,
        /// Whether local message history coverage is partial.
        activity_partial: bool,
        /// Visible rooms and spaces whose full member list is locally cached (D1071).
        members_synced_rooms: usize,
        /// Total visible rooms and spaces in the current view (D1071).
        members_total_rooms: usize,
        /// Whether an opt-in member-list fetch is currently running (D1071).
        syncing_members: bool,
        /// Camera zoom percentage.
        zoom_pct: u32,
        /// Whether the right-hand inspector is open.
        inspector_open: bool,
        /// Eligible accounts (`acct:<n>`) when asking which account opens a shared room.
        #[serde(default, skip_serializing_if = "Vec::is_empty")]
        choosing_account: Vec<String>,
        /// Currently selected node summary, if any.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        selected: Option<SelectedNetworkNodeSnapshot>,
    },
    /// The privacy dashboard (D590): what it counts and offers. No name,
    /// address or identifier is in it.
    Privacy {
        /// `all`, `high`, `medium` or `info`.
        severity: String,
        /// The only account listed, `acct:<n>`.
        account: Option<String>,
        /// Whether addresses are drawn.
        shows_addresses: bool,
        /// Whether the dismissed findings are listed.
        shows_dismissed: bool,
        /// How many findings are dismissed.
        dismissed: usize,
        /// How many High findings are open.
        high: usize,
        /// The accounts of the table, in order.
        accounts: Vec<PrivacyAccountSnapshot>,
        /// The findings listed, in order.
        findings: Vec<PrivacyFindingSnapshot>,
        /// The selected finding's number.
        selected: Option<u64>,
    },
    /// A source panel (`timeline::ViewSource`): which row of which room
    /// it shows and how the row was encrypted, never the row's JSON
    /// (protocol 22).
    Source {
        /// `acct:<n>`: the account the panel is bound to.
        account: String,
        /// That account's label, or a length marker.
        account_label: String,
        /// `room:<k>`.
        room: String,
        /// The room's name, or a length marker.
        room_name: String,
        /// `msg:<k>`: the row whose source it shows.
        row: String,
        /// Whether the panel holds a source to show.
        held: bool,
        /// Whether the account's mirror of the room's timeline still
        /// holds the row; when not, the panel shows what it took when
        /// it opened.
        loaded: bool,
        /// Whether the row is a local echo the server has not sent back.
        local_echo: bool,
        /// Whether the row has a latest edit, whose JSON the panel shows
        /// too.
        edited: bool,
        /// Whether the event arrived encrypted.
        encrypted: bool,
        /// `none`, `grey` or `red`.
        shield: String,
        /// The shield's code, as matrix-sdk-ui gives it.
        shield_code: Option<String>,
        /// Whether the panel shows the source redacted (D1120; protocol 84).
        redacted: bool,
        /// Whether the redacted source keeps the text people wrote.
        real_text: bool,
        /// Whether it says which other people in it are the user's own
        /// accounts.
        my_accounts: bool,
    },
    /// The log viewer (D108, D155): its query, its sort and the records it
    /// keeps by number, level and names; never a value (protocol 35).
    Log {
        /// The query line's text, or a length marker.
        query: String,
        /// The terms the core ignored, each `<n>: <why>`, `n` from 1.
        malformed: Vec<String>,
        /// How many records the filter keeps.
        kept: u64,
        /// How many records this run dropped from the ring.
        dropped: u64,
        /// The kept records in the table's order, at most 200: those around
        /// the selected one.
        rows: Vec<LogRowSnapshot>,
        /// The number of the record the keys are on.
        selected: Option<u64>,
        /// The first record of the open range in the table's order, while
        /// there is one.
        range_start: Option<u64>,
        /// The last record of the open range, while there is one.
        range_end: Option<u64>,
        /// How many records are selected (protocol 61).
        chosen: u64,
        /// Whether records were marked, so that the keys leave the selected
        /// ones as they are (protocol 61).
        marking: bool,
        /// Whether the panel follows the newest record.
        follow: bool,
        /// Whether the selected record's fields are listed.
        detail: bool,
        /// The field under the detail's cursor, by name.
        field: Option<String>,
        /// The column the table is sorted by: `time`, `level`, `account`,
        /// `event`, `source` or `details`.
        sort_column: String,
        /// Whether that column's first order is reversed.
        descending: bool,
        /// Whether `advanced.logs.filter` is set for this session.
        session_filter: bool,
        /// Whether the session filter's field is open.
        editing_session_filter: bool,
    },
}

/// One record a log panel keeps: its number and names, never a value
/// (protocol 29).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct LogRowSnapshot {
    /// The record's sequence number.
    pub seq: u64,
    /// `error`, `warn`, `info`, `debug` or `trace`.
    pub level: String,
    /// The tag of its account's `acct-id`, if it is in an account span.
    pub account: Option<String>,
    /// The module path that emitted it.
    pub target: String,
    /// Its event name.
    pub name: String,
    /// The names of its span fields, then of its fields.
    pub fields: Vec<String>,
    /// Whether it is selected, for a copy to take (protocol 61).
    pub chosen: bool,
}

/// One (account, module) row of the Features view (protocol 19).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct FeatureRowSnapshot {
    /// `acct:<n>`.
    pub account: String,
    /// The module's ID, such as `threads`.
    pub module: String,
    /// Whether the module is active for the account; none before the
    /// account's server facts arrived.
    pub active: Option<bool>,
    /// Why: `unresolved`; when inactive, the check that failed (`flag`,
    /// `network_policy`, `server`, `capability`, `room`); when active, the
    /// server tier (`spec`, `stable_flag`, `unstable`).
    pub reason: String,
    /// Each service that reported a status, with the status word it
    /// reported last.
    pub services: Vec<ServiceStatusSnapshot>,
}

/// One entry of a new-tab panel (protocol 30).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct NewTabEntrySnapshot {
    /// The view it opens: `timeline` for a room, else the view's name.
    pub view: String,
    /// For a room, `acct:<n>`.
    pub account: Option<String>,
    /// For a room, `room:<k>`.
    pub room: Option<String>,
    /// A room's name, or a length marker; a view's title.
    pub name: String,
}

/// One background task.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct TaskSnapshot {
    /// Its number: what `tasks::Select` and the other actions take.
    pub task: u64,
    /// `acct:<n>`; none for a message that goes out through several.
    pub account: Option<String>,
    /// `people`, `rooms`, `messages`, `settings`, `broadcast`, `save`,
    /// `upload`, `images`, `removal`, `tor`, `recovery` or `fetch`.
    pub kind: String,
    /// `running`, `pausing`, `paused`, `cancelling`, `done`, `missed`,
    /// `cancelled` or `cut_off`.
    pub state: String,
    /// Whether it waits because the homeserver asked for a pause.
    pub put_off: bool,
    /// How many steps it has.
    pub steps: usize,
    /// How many were done.
    pub done: usize,
    /// How many were refused or failed.
    pub not_done: usize,
    /// How many may be done, since no answer came.
    pub unclear: usize,
    /// How many were never sent.
    pub not_sent: usize,
    /// Whether its steps are listed.
    pub open: bool,
    /// What it offers now: `pause`, `go_on`, `cancel` and `try_again`.
    pub offers: Vec<String>,
}

/// One value of the theme editor.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ThemeRowSnapshot {
    /// What `theme_editor::Select` takes.
    pub name: String,
    /// What it is called.
    pub title: String,
    /// Its value as text.
    pub value: String,
    /// Whether it is changed and not saved.
    pub changed: bool,
    /// Whether it is a colour that is hard to read.
    pub hard_to_read: bool,
    /// Whether it is selected.
    pub selected: bool,
}

/// One selected node of the 2D profile network map (D1070, protocol 84).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SelectedNetworkNodeSnapshot {
    /// `account`, `space`, `room`, or `person`.
    pub kind: String,
    /// Opaque profile-interned handle.
    pub id: u64,
    /// Node label, or a length marker outside a fixture session.
    pub label: String,
    /// Joined memberships (rooms/spaces) or connected rooms.
    pub members: u64,
    /// Window-normalized messages per day in tenths.
    pub msgs_per_day_tenths: u64,
    /// Normalized membership score (`0..=1000`).
    pub member_score: u16,
    /// Normalized activity score (`0..=1000`).
    pub activity_score: u16,
    /// Whether this node is pinned in place.
    pub pinned: bool,
    /// Active-profile accounts (`acct:<n>`) observing this node.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub seen_by: Vec<String>,
    /// Canonical parent space count.
    pub canonical_parents: usize,
    /// Non-canonical listed space count.
    pub listed_parents: usize,
}

/// One account of the privacy dashboard's table.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PrivacyAccountSnapshot {
    /// `acct:<n>`.
    pub account: String,
    /// How it reaches its homeserver.
    pub route: String,
    /// `never`, `waiting`, `asking`, `part` or `done`.
    pub checked: String,
    /// Whether its line is selected.
    pub selected: bool,
}

/// One finding of the privacy dashboard.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PrivacyFindingSnapshot {
    /// Its number: what `privacy::Select` takes.
    pub number: u64,
    /// What it is, such as `address` or `device`.
    pub kind: String,
    /// `high`, `medium` or `info`.
    pub severity: String,
    /// The accounts it concerns, each `acct:<n>`.
    pub accounts: Vec<String>,
    /// Its title, or a length marker.
    pub title: String,
    /// Whether it is dismissed.
    pub dismissed: bool,
    /// What its buttons say, in order.
    pub ways: Vec<String>,
}

/// One row of the inbox.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct InboxRowSnapshot {
    /// `room`, `invitation`, `message`, `put_out` for having been removed or
    /// banned (protocol 75), `more`, `older`, `bans` for the folded line of
    /// bans from rooms one was never in, `ban` for one of these
    /// (protocol 80), or `request` for somebody who asks to join a room
    /// (protocol 80).
    pub kind: String,
    /// `acct:<n>`, with 0 for the line of bans, which is of all.
    pub account: String,
    /// `room:<k>`, with 0 for the line of bans.
    pub room: String,
    /// The message's number, for a message: what `notifications::Select`
    /// takes.
    pub message: Option<u64>,
    /// The interned key of who asks to join, for a request: what
    /// `notifications::Select` takes beside the room.
    #[serde(default)]
    pub user: Option<u64>,
    /// The room's name, the sender's for a message, or that of who asks to
    /// join, or a length marker.
    pub name: String,
    /// The message's text, the room's latest message where its line shows
    /// it, or the reason somebody gives for asking to join, or a length
    /// marker.
    pub text: Option<String>,
    /// A room's unread messages, how many more a row would show, or how
    /// many of the bans were not seen.
    pub unread: u64,
    /// Whether it mentions the account, or a room's unread messages do.
    pub mention: bool,
    /// Whether the message is to everyone in the room, and to the account
    /// only so (protocol 77, D506).
    #[serde(default)]
    pub everyone: bool,
    /// Whether the message is a reply in a thread.
    pub thread: bool,
    /// Whether it counts as read.
    pub read: bool,
}

/// A module service's last status (protocol 19).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ServiceStatusSnapshot {
    /// The service's name, unique within its module.
    pub service: String,
    /// The status word it reported last.
    pub status: String,
}

/// The reset of an account's identity in a verification panel, and the
/// question the panel asks. It carries no password, no key and no address.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ResetSnapshot {
    /// What the panel asks: `reset` or `new_recovery_key`.
    pub question: Option<String>,
    /// The ways that keep the identity, which the reset's question names
    /// first: `device`, `recovery_key`.
    pub safer: Vec<String>,
    /// The stage of the reset, `idle` when none runs.
    pub stage: String,
    /// What the account last said about it.
    pub said: Option<String>,
    /// Whether the server gave a page to approve the reset on.
    pub approval: bool,
    /// The actions the stage offers.
    pub offers: Vec<String>,
}

/// One verification of a verification panel, named by the app's key: no
/// flow ID, device or user ID.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct FlowSnapshot {
    /// `flow:<k>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `created`, `requested`, `ready`, `sas_created`, `sas_started`,
    /// `sas_accepted`, `emoji`, `confirmed`, `sas_done`, `done` or
    /// `cancelled`.
    pub step: String,
    /// Whether this side asked for it.
    pub outgoing: bool,
    /// Whether the other device is the account's own user's, when known.
    pub own_user: Option<bool>,
    /// The emoji to compare, in order, while they are shown. In clear:
    /// they are what the user compares, and say nothing once the flow has
    /// ended.
    pub emoji: Vec<EmojiSnapshot>,
    /// The actions offered at the step: `accept`, `start_sas`,
    /// `accept_sas`, `confirm`, `cancel`.
    pub actions: Vec<String>,
}

/// One emoji of a SAS comparison.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct EmojiSnapshot {
    /// The emoji.
    pub symbol: String,
    /// Its English name from the specification's table.
    pub description: String,
}

/// The account manager's removal dialog (accounts-and-crypto.md, Removing
/// an account).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RemovalSnapshot {
    /// `acct:<n>`: the account it removes.
    pub account: String,
    /// `remove` (sign the device out, then delete) or `forget_locally`.
    pub kind: String,
    /// `confirm`, `reading` (the key-loss facts), `key_loss` (the warning
    /// waits for `account_removal::ConfirmKeyLoss`), `running` or `failed`.
    pub stage: String,
    /// The step the run is at, or failed at: `sign_out`, `close_panels`,
    /// `stop_actor`, `delete_secrets`, `delete_data`, `delete_cache`,
    /// `delete_settings` or `delete_entry`.
    pub step: Option<String>,
}

/// The account manager's form for a new account, without what was typed.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct AddAccountSnapshot {
    /// How many characters the username field holds.
    pub user_chars: usize,
    /// How many characters the field for the homeserver's address holds;
    /// `null` while the field is hidden.
    pub homeserver_chars: Option<usize>,
    /// Whether the password field holds anything.
    pub password: bool,
    /// How the account will connect: `direct`, `tor`, `tor_external` or
    /// `proxy`.
    pub connection: String,
    /// The connections it may have.
    pub connections: Vec<String>,
    /// How many characters the address it connects through holds; `null`
    /// while that field is hidden.
    pub endpoint_chars: Option<usize>,
    /// What the form warns of about that address: `resolves_name` (the
    /// system resolver learns it) and `clear_hop` (the way there is not
    /// encrypted).
    pub warnings: Vec<String>,
    /// Whether that address is a VPN exit picked from a list (protocol 96).
    #[serde(default)]
    pub exit: bool,
    /// `here` when an account here is the user typed, `unknown` when that
    /// cannot be told.
    pub signed_in: Option<String>,
    /// Whether the login is out.
    pub sending: bool,
    /// Whether the user has stopped it.
    pub stopping: bool,
    /// What may be done with the server's login page, while the login waits
    /// for the browser: `open`, `ask_first` (the browser misses the proxy),
    /// `show_only` (copy the link) or `refuse`.
    pub page: Option<String>,
    /// Whether the address pasted last was no answer to this login.
    pub not_an_answer: bool,
    /// Why the last try added no account: `empty`, `username`, `server`,
    /// `endpoint`, `address`, `proxy_address`, `not_allowed`, `tor_down`,
    /// `no_server`, `not_through` (nothing answered through the proxy or
    /// the own Tor), `no_sliding_sync`, `tor_required`, `credentials`,
    /// `too_many_tries`, `no_password_login`, `no_browser_login`,
    /// `needs_oauth` (the question waits), `browser_refused`,
    /// `answer_refused`, `closed`, `login`, `no_answer`, `other_user`,
    /// `not_kept` or `local`.
    pub problem: Option<String>,
    /// What the last try left on the server: `device`, or `unknown` when it
    /// may have.
    pub left: Option<String>,
}

/// The rooms, or the spaces, the profile's accounts share with the sender of
/// an invitation, as far as the device knows.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct InCommonSnapshot {
    /// How many there are.
    pub all: usize,
    /// Those the page lists, in its order.
    pub listed: Vec<CommonRoomSnapshot>,
}

/// One of them, by its number in the window.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct CommonRoomSnapshot {
    /// `shared:<k>`, as a person view gives it.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `acct:<n>`: the accounts in it.
    pub accounts: Vec<String>,
}

/// What a panel says of a room the account was removed from or banned from,
/// without who did it or what they wrote.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PutOutSnapshot {
    /// `removed`, `banned`, or `ended` where the homeserver does not say.
    pub how: String,
    /// Whether the ban was lifted since.
    pub lifted: bool,
    /// Whether it names who did it.
    pub by: bool,
    /// How many characters of the reason are shown.
    pub reason_chars: usize,
    /// Whether it offers to join again.
    pub rejoins: bool,
    /// Whether the account is joining again.
    pub rejoining: bool,
}

/// The page of a room the account is not in, without who invited it or
/// what they wrote.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct InvitationSnapshot {
    /// `invited`, `asked` for the account's own request to join, or `gone`
    /// once neither is there any more.
    #[serde(rename = "as")]
    pub state: String,
    /// Whether it is an invitation to a space.
    pub space: bool,
    /// Whether the page names who sent it.
    pub inviter: bool,
    /// How many characters of their reason are shown.
    pub reason_chars: usize,
    /// What became of the account's own request to join: `let_in`, `joined`,
    /// `turned_down`, `banned`, `withdrawn` or `ended` (D741, protocol 71).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered: Option<String>,
    /// Whether the account has verified them: `yes`, `no`, `changed` or
    /// `unknown`; none until the invitation was read.
    pub verified: Option<String>,
    /// Whether the invitation says that the room is encrypted.
    pub encrypted: bool,
    /// The rooms the profile's accounts share with them.
    pub rooms: InCommonSnapshot,
    /// The spaces the profile's accounts share with them.
    pub spaces: InCommonSnapshot,
    /// `accept`, `decline` or `withdraw` while that request is out.
    pub sending: Option<String>,
}

/// The question before a room is left or, since protocol 63, its invitation
/// declined with a reason.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct LeavingSnapshot {
    /// `room:<k>`: the room.
    pub room: String,
    /// `leave` or `decline` (protocol 63).
    pub ask: String,
    /// `reading` while what it says is read, `asked`, or `leaving` once the
    /// request is out.
    pub state: String,
    /// What it warns of: `empties`, `last_manager` or `members_unknown`,
    /// and one of `freely`, `from_another_room`, `by_asking` and
    /// `by_invitation` for how the account can come back.
    pub warnings: Vec<String>,
    /// How many characters the reason has (protocol 63).
    pub reason_chars: usize,
}

/// The navigator's dialog that creates or joins, without what was typed.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct CreateJoinSnapshot {
    /// `room`, `space` or `address`.
    pub page: String,
    /// How many characters the page's field holds.
    pub chars: usize,
    /// Whether a new room will be encrypted; `false` on the other pages.
    pub encrypted: bool,
    /// Whether its name and topic will be too, where that is offered
    /// (protocol 83).
    #[serde(default)]
    pub encrypted_state: Option<bool>,
    /// The word on the button.
    pub submit: String,
    /// Whether the request is out.
    pub sending: bool,
    /// Why the last try did nothing: `empty`, `address`, `stopped`,
    /// `request`, `not_allowed`, `too_many_tries`, `refused` or `link`; or
    /// `unclear`, when the homeserver may have created it.
    pub problem: Option<String>,
}

/// The account manager's form for another connection, without the address
/// typed (protocol 63).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ConnectionSnapshot {
    /// `acct:<n>`: the account it is about.
    pub account: String,
    /// The connection the account has: `direct`, `tor`, `tor_external` or
    /// `proxy`.
    pub now: String,
    /// The chosen one.
    pub connection: String,
    /// Those the account may have.
    pub connections: Vec<String>,
    /// How many characters the address it connects through holds, while its
    /// field is shown.
    pub endpoint_chars: Option<usize>,
    /// What the form warns of about that address: `resolves_name` and
    /// `clear_hop`.
    pub warnings: Vec<String>,
    /// Whether that address is a VPN exit picked from a list (protocol 96).
    #[serde(default)]
    pub exit: bool,
    /// Whether the last try changed nothing.
    pub problem: bool,
}

/// The account manager's lists of VPN exits. It tells how many each holds,
/// and names none (protocol 96).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ExitsSnapshot {
    /// The lists that are kept; none until they were read.
    pub lists: Option<Vec<ExitListSnapshot>>,
    /// `fetching` or `changing`, while something is done to them.
    pub busy: Option<String>,
    /// Why the last of that failed: `not_allowed`, `no_tunnel`,
    /// `no_answer`, `too_large`, `nothing_usable`, `unreadable`, `no_file`
    /// or `not_kept`.
    pub problem: Option<String>,
    /// Whether providers may be asked for their lists.
    pub may_fetch: bool,
}

/// One list of VPN exits (protocol 96).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ExitListSnapshot {
    /// `mullvad`, `ivpn` or `own`.
    pub list: String,
    /// How many exits it has.
    pub exits: usize,
    /// How many of them are in service.
    pub up: usize,
    /// In how many countries they stand.
    pub countries: usize,
}

/// The account manager's list of an account's devices, without their names,
/// IDs and addresses (protocol 63).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct DevicesSnapshot {
    /// `acct:<n>`: the account.
    pub account: String,
    /// `asking`, `listed` or `failed`.
    pub state: String,
    /// The devices, in the order of the list.
    pub devices: Vec<DeviceSnapshot>,
    /// Whether they are signed out on the homeserver's page.
    pub by_page: bool,
    /// Whether their addresses are drawn.
    pub addresses: bool,
    /// The homeserver's page, once it was asked for: `asking`, `none`,
    /// `failed`, `open`, `ask_first`, `show_only` or `refuse`.
    pub page: Option<String>,
}

/// What an account's page shows of its Tor circuits (protocol 93): no
/// address, no country and no network.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct CircuitSnapshot {
    /// `unseen`, `not_connected`, `asking`, `none_in_use` or `circuits`.
    pub says: String,
    /// The circuits in use, the newest connection's first, each with what
    /// its stops are: `computer`, `entry`, `bridge`, `middle`, `meeting`,
    /// `exit`, `onion_relays`, `homeserver` or `onion_homeserver`. One that
    /// cannot be drawn has none.
    pub circuits: Vec<Vec<String>>,
    /// Whether the relays' addresses are drawn.
    pub addresses: bool,
}

/// One of an account's devices (protocol 63).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct DeviceSnapshot {
    /// Its number, as `account::Devices` takes it.
    pub device: u64,
    /// Whether it is the one the app runs as.
    pub this: bool,
    /// Whether it is verified, where the client knows keys of it.
    pub verified: Option<bool>,
    /// Who vouches for it, as in a person view; none where the client knows
    /// no keys of it (protocol 91).
    pub trust: Option<String>,
    /// Whether it is the selected one.
    pub selected: bool,
}

/// The account manager's question about signing devices out or deactivating
/// the account (protocol 63).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct DeedSnapshot {
    /// `acct:<n>`: the account.
    pub account: String,
    /// `sign_out` or `deactivate`.
    pub kind: String,
    /// How many devices are signed out.
    pub devices: usize,
    /// `beginning`, `asked`, `sent`, `password`, `wrong_password`,
    /// `sent_with_password`, `done`, `refused`, `no_way`, `unknown` or
    /// `cancelled`.
    pub stage: String,
    /// Whether the homeserver is to hide the account's messages.
    pub erase: bool,
    /// What it warns of: `keys` and `identity`.
    pub warnings: Vec<String>,
    /// The homeserver's page, as in [`DevicesSnapshot`].
    pub page: Option<String>,
}

/// The account manager's device-rename dialog, without the name.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RenameSnapshot {
    /// `acct:<n>`: the account whose device it renames.
    pub account: String,
    /// Whether it is another device than this one (protocol 63).
    #[serde(default)]
    pub other_device: bool,
    /// `warning`, `naming`, `flagged`, `sending`, `question` (whether to take
    /// the name away) or `removing` (the last two since protocol 82).
    pub stage: String,
    /// How many characters the name field holds.
    pub name_chars: usize,
    /// What a flagged name holds: `localpart`, `server_name`, `host_name`
    /// or `user_name`.
    pub flagged: Option<String>,
}

/// One thread of a thread list.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ThreadEntrySnapshot {
    /// `thread:<k>`; its accessibility ID is
    /// `kyubi.panel.thread_list.<p>.entry.<k>`, or at a timeline's side
    /// `kyubi.panel.timeline.<p>.thread_list.entry.<k>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The root's sender, or a length marker.
    pub root_sender: String,
    /// The root's text, or a length marker.
    pub root_text: String,
    /// How many replies it has.
    pub replies: u32,
    /// `none`, `quiet`, `unread` or `mention` (TH-5).
    pub mark: String,
    /// What it adds to its room's count.
    pub count: u64,
    /// Its unread mentions.
    pub mentions: u64,
    /// `unavailable`, `unknown`, `unsubscribed` or `subscribed`.
    pub subscription: String,
    /// Whether the user started it or replied in it.
    pub participated: bool,
    /// Whether someone mentioned the user in it.
    pub mentioned: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether a thread panel shows the thread (protocol 62).
    #[serde(default)]
    pub open: bool,
}

/// One child of a space browser.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SpaceEntrySnapshot {
    /// `room:<k>`, the child's key in the panel account's interner.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The interned (account, room) context its accessibility ID carries:
    /// `kyubi.panel.space_browser.<p>.entry.<entry>`.
    pub entry: u64,
    /// Its name, or a length marker.
    pub name: String,
    /// Its topic, or a length marker.
    pub topic: Option<String>,
    /// `space` or `room`.
    pub kind: String,
    /// How many members have joined it.
    pub members: u64,
    /// `public`, `invite`, `knock`, `restricted`, `knock_restricted`,
    /// `private` or `other`.
    pub join_rule: String,
    /// The panel account's membership: `joined`, `invited`, `knocked`,
    /// `left`, `banned` or `none`.
    pub membership: String,
    /// Whether the space suggests it.
    pub suggested: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// `acct:<n>`: the local accounts that have joined it, from their own
    /// room lists.
    #[serde(default)]
    pub joined_by: Vec<String>,
    /// 0 for a child of the browser's space, one more for each subspace
    /// above it that is shown in place (`spaces::Expand`).
    #[serde(default)]
    pub depth: usize,
    /// Whether it is a subspace shown in place.
    #[serde(default)]
    pub expanded: bool,
}

/// How a preview of a room the account is not in stands (D730).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(inline)]
pub struct RoomPreviewSnapshot {
    /// What the panel says: `joined`, `loading`, `no_such_room`,
    /// `summary_failed`, `members_only`, `not_given`, `messages_failed`,
    /// `empty`, `none_yet` or `shown`.
    pub says: String,
    /// The request under way: `summary`, `newest` or `older`.
    pub asking: Option<String>,
    /// The request that failed last, while what came before it stays.
    pub failed: Option<String>,
    /// Whether older messages may be asked for.
    pub older: bool,
    /// What `preview::Join` does: `go`, `accept`, `join`, `ask` for a room
    /// that takes requests to join, or `waiting` where one waits.
    pub way_in: Option<String>,
    /// Whether a join is under way.
    pub joining: bool,
    /// How many are in the room, once the homeserver said so.
    pub members: Option<u64>,
    /// How long its topic is, in characters.
    pub topic_chars: Option<usize>,
}

/// A child's summary in a space browser, through the panel's account.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SpacePreviewSnapshot {
    /// `room:<k>`, the child.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `loading`, `shown` or `failed`.
    pub state: String,
    /// Its name, or a length marker, once shown.
    pub name: Option<String>,
    /// Its topic, or a length marker, once shown.
    pub topic: Option<String>,
    /// `space` or `room`.
    pub kind: String,
    /// How many members have joined it.
    pub members: u64,
    /// Its join rule, as a space entry names it.
    pub join_rule: String,
    /// The panel account's membership, as a space entry names it.
    pub membership: String,
    /// Whether anyone may read its history, when the server says.
    pub world_readable: Option<bool>,
}

/// An edit of a space's children.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SpaceEditSnapshot {
    /// `add` or `remove`.
    pub kind: String,
    /// Whether the accounts are still being asked.
    pub loading: bool,
    /// `acct:<n>`: the account offered.
    pub account: Option<String>,
    /// `acct:<n>`: every account the core offers.
    pub offered: Vec<String>,
    /// Whether the room picker is open for it.
    pub picking: bool,
    /// Whether the box that makes the space the home space of the room to
    /// add is ticked; none while it is not shown.
    pub home: Option<bool>,
}

/// A space browser's leave question.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SpaceLeaveSnapshot {
    /// Whether the account has not listed the rooms yet.
    pub loading: bool,
    /// The space and the rooms under it the account has joined, deepest
    /// first, the space last.
    pub rooms: Vec<LeaveRoomSnapshot>,
    /// How many characters the reason has (protocol 63).
    pub reason_chars: usize,
}

/// One room of a leave question.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct LeaveRoomSnapshot {
    /// `room:<k>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The interned (account, room) context its accessibility ID carries:
    /// `kyubi.panel.space_browser.<p>.leave.<entry>`.
    pub entry: u64,
    /// Its name, or a length marker.
    pub name: String,
    /// `space` or `room`.
    pub kind: String,
    /// Whether it is the browser's own space, which is always left.
    pub target: bool,
    /// Whether the account is its last owner.
    pub last_owner: bool,
    /// Whether it is chosen to leave.
    pub chosen: bool,
    /// Whether it is selected.
    pub selected: bool,
}

/// One scope a settings editor can edit.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SettingsTargetSnapshot {
    /// `application`, `profile:<name>` or `account`.
    pub name: String,
    /// Whether it is the edited scope.
    pub selected: bool,
}

/// Settings that are open in a text editor (protocol 63).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct TextEditSnapshot {
    /// Whether the last save was not taken.
    pub refused: bool,
    /// What became of the last save.
    pub text: String,
    /// How many notes on the text's lines are shown.
    pub notes: usize,
}

/// One setting of a settings editor.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SettingRowSnapshot {
    /// The setting's key, such as `writing.composer.send_key`.
    pub key: String,
    /// Its title (protocol 34).
    #[serde(default)]
    pub title: String,
    /// The name of the section it is listed under (protocol 34).
    #[serde(default)]
    pub section: String,
    /// Its widget: `toggle`, `choice`, `number`, `text`, `words`,
    /// `json` (protocol 34) or `set` (protocol 42).
    #[serde(default)]
    pub widget: String,
    /// Its value in the editor's context, as JSON, or a length marker.
    pub value: String,
    /// Where the value came from: `default`, `application`,
    /// `profile:<name>`, `account`, `space`, `room`, `session`,
    /// `command-line`, `policy`, `machine-policy` or `derived-policy`.
    pub origin: String,
    /// The value a reset would remove, as JSON, or a length marker: the
    /// edited scope's own, or that of the scope in `set_in`. None when there
    /// is none.
    pub here: Option<String>,
    /// The scope a change is written to: the edited one, or the nearest
    /// that may hold the setting (protocol 34).
    #[serde(default)]
    pub set_in: Option<String>,
    /// Why no scope of the editor may hold it, as the core's reason code.
    pub refusal: Option<String>,
    /// Later layers that win over the edited scope's value; on the tabs of
    /// all profiles and of the profile, also `acct:<n>` for each account
    /// of the profile whose own value does (protocol 65).
    pub overridden_by: Vec<String>,
    /// Layers that made the value safer or clamped it.
    pub limited_by: Vec<String>,
    /// The policy layer that pins the value, when one does.
    pub managed_by: Option<String>,
    /// Other file sections that set it: `acct:<n>` for another account of
    /// the profile, and `elsewhere`, once, for all accounts outside it
    /// (protocol 65).
    pub also_set_in: Vec<String>,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether it is listed under "Experimental", its module's maturity
    /// being `Experimental` (protocol 19).
    #[serde(default)]
    pub experimental: bool,
    /// Whether a change takes effect at the account's next start
    /// (protocol 19).
    #[serde(default)]
    pub next_start: bool,
    /// Whether its module's gate is closed for the edited account
    /// (protocol 19).
    #[serde(default)]
    pub inactive_here: bool,
}

/// One marker of the navigator's account rail. It carries no colour: an
/// account's colour is its identity colour or neutral, never a palette place
/// (protocol 33, D140).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RailSnapshot {
    /// `acct:<n>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Its label, or a length marker.
    pub label: String,
    /// Its marker tag, or a length marker; none when no tag is set.
    pub tag: Option<String>,
    /// Whether it is the browsed account.
    pub selected: bool,
    /// The number on its avatar: its unread messages that notify.
    #[serde(default)]
    pub count: u64,
    /// Whether anything in its rooms is unread: a dot where there is no number.
    #[serde(default)]
    pub unread: bool,
}

/// One space tab of the navigator.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct TabSnapshot {
    /// `tab:outside` for the pinned tab of rooms outside any space,
    /// `tab:direct` for the one of direct messages (protocol 36), or
    /// `space:<k>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The space's name, or a length marker; the pinned tab's title.
    pub name: String,
    /// Whether it is the chosen tab.
    pub selected: bool,
    /// Whether it is ticked, for an act on several (D1010, protocol 77).
    #[serde(default)]
    pub marked: bool,
    /// Whether anything unread in its rooms shows a mark (protocol 63,
    /// D501).
    #[serde(default)]
    pub unread: bool,
    /// The number it shows: the mentions and keywords in its rooms
    /// (protocol 63, D501).
    #[serde(default)]
    pub mentions: u64,
}

/// One room entry of the navigator's tree.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct EntrySnapshot {
    /// `room:<k>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `acct:<n>`.
    pub account: String,
    /// The room's name, or a length marker.
    pub name: String,
    /// How many subspaces it stands under (protocol 24).
    #[serde(default)]
    pub depth: usize,
    /// Whether it is a space (protocol 24).
    #[serde(default)]
    pub space: bool,
    /// Whether it is an unfolded space (protocol 24).
    #[serde(default)]
    pub open: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether it is ticked, for an act on several (D1010, protocol 77).
    #[serde(default)]
    pub marked: bool,
    /// Whether it shows a mark: something unread that the room's level does
    /// not hide, or that a folded subspace hides (D501).
    #[serde(default)]
    pub unread: bool,
    /// The number it shows, which since protocol 63 is that of its
    /// mentions (D501).
    #[serde(default)]
    pub count: u64,
    /// The unread mentions and keywords.
    #[serde(default)]
    pub mentions: u64,
    /// Whether the room is muted for a while (protocol 42, D340).
    #[serde(default)]
    pub muted: bool,
    /// How much the room notifies, as `notifications.messages.level` names it; none
    /// for a space, and before the account has said (protocol 63, D500).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<String>,
    /// The icon it shows for that: `all`, `mentions` or `quiet` where the
    /// level is set for the room, `silent` where nothing notifies (protocol
    /// 79, D507).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sign: Option<String>,
    /// The account's membership where it is not joined: `invited`, or
    /// `asked` for its request to join (protocol 39).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub membership: Option<String>,
    /// The line under the name while the rows are `preview`, or a length
    /// marker: the room's latest message (protocol 36), and before it its
    /// sender, where the line names them (D452).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub latest: Option<String>,
}

/// One timeline row.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RowSnapshot {
    /// `msg:<k>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `user:<k>`, for event rows.
    pub from: Option<String>,
    /// When it was sent, in milliseconds since the Unix epoch, as the
    /// event says (its sender's server sets it); none for a row without
    /// an event.
    #[serde(default)]
    pub time: Option<u64>,
    /// Whether the panel's account sent it.
    pub own: bool,
    /// `remote`, `sending`, `sent` or `failed`.
    pub state: String,
    /// Why a `failed` row was not sent: `unverified_device`,
    /// `identity_changed`, `insecure_devices`, `signed_out` or `other`.
    #[serde(default)]
    pub failure: Option<String>,
    /// The message text, or a length marker; for a row a feature
    /// module's renderer draws, its label, and for one the generic
    /// fallback draws, what it shows, either as a length marker
    /// (protocol 22); none for any other row.
    pub text: Option<String>,
    /// Whether the account could not decrypt it and nothing shows it.
    pub undecryptable: bool,
    /// Whether the room's pinned events hold it (pins module).
    #[serde(default)]
    pub pinned: bool,
    /// How the key pool stands for it (D46).
    pub pool: Option<PoolRowSnapshot>,
    /// Its place in a thread, in a room's main timeline; none in a
    /// thread panel.
    #[serde(default)]
    pub thread: Option<RowThreadSnapshot>,
    /// What its panel draws of its HTML body, in a timeline, thread or
    /// event panel.
    #[serde(default)]
    pub rich: Option<RichSnapshot>,
    /// How many people have read up to it, as its panel draws them at
    /// `kyubi.panel.<view>.<p>.row.<k>.readers` (D185, protocol 38); 0 in
    /// an event panel, which draws none.
    #[serde(default)]
    pub readers: usize,
}

/// What a timeline row draws of its HTML body (ui-and-keyboard.md, Rich
/// text), once the body is parsed.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RichSnapshot {
    /// Whether the sanitizer cut the body short, so the row ends with the
    /// "Message shortened" control
    /// (`kyubi.panel.timeline.<p>.row.<k>.shortened`).
    pub shortened: bool,
    /// `masked` or `revealed` for a body with a spoiler
    /// (`timeline::ToggleSpoilers`); none without one.
    pub spoilers: Option<String>,
    /// `open` or `closed` for each of the body's `details` blocks, in
    /// document order (`timeline::ToggleDetails`, D139); its summary line
    /// is `kyubi.panel.timeline.<p>.row.<k>.details.<n>`.
    #[serde(default)]
    pub details: Vec<String>,
    /// How each drawing in the body's text is shown, in document order (D932,
    /// protocol 84): `loading`, `shown`, `code` where the reader asked for
    /// it, `held` until `timeline::ToggleDrawing` asks for it, `failed`, or
    /// `masked` in a masked spoiler. One in a closed `details` is left out.
    /// It is `kyubi.panel.<view>.<p>.row.<k>.drawing.<n>`, and the control
    /// under it `….drawing.<n>.code`.
    #[serde(default)]
    pub drawings: Vec<String>,
    /// What the quote over a reply shows of the message it answers (D691):
    /// `loading`, `own`, `pooled`, `undecryptable`, `deleted`, `ignored`,
    /// `refused`, or `failed` until `timeline::LoadReplied` asks again; none
    /// for a row that is no reply.
    #[serde(default)]
    pub quote: Option<String>,
    /// What stands for an image message's image (D190): `loading`,
    /// `shown`, `held` until `timeline::ShowImage` asks for it, `too_large`,
    /// `failed`, or `updated` where kyubi has to be started again first
    /// (protocol 83); none for any other row. It is
    /// `kyubi.panel.timeline.<p>.row.<k>.image` (protocol 37).
    #[serde(default)]
    pub image: Option<String>,
    /// What an image that may move does (D750, protocol 84): `plays`,
    /// `holds` its frame, `ended` after its last round, or `still`; none for
    /// any other row. Its button is `….image.play` or `….image.pause`.
    #[serde(default)]
    pub motion: Option<String>,
    /// Where the save of the message's file is (D300, protocol 40): `here`
    /// while there is none, `fetching`, `asking` while the save dialog is
    /// open, or `writing`; none for a row without a file.
    #[serde(default)]
    pub file: Option<String>,
    /// What the card of a file that claims to be text shows of it (D570,
    /// protocol 61): `loading`, `shown`, `not_loaded`, `held`, `too_large`,
    /// `not_text` or `failed`; none for any other row.
    #[serde(default)]
    pub text: Option<String>,
    /// What the message's file gives away (D580, protocol 64); none for a
    /// row without a file that was sent.
    #[serde(default)]
    pub metadata: Option<MetadataSnapshot>,
}

/// What the window shows of what a message's file gives away, by kind and
/// never by what it says (D580 to D582, protocol 64).
#[derive(Clone, Serialize, Deserialize, schemars::JsonSchema)]
pub struct MetadataSnapshot {
    /// `closed` while nothing of it is shown; or else `looking`,
    /// `not_looked`, `waits` for one of the account's own that is to be
    /// downloaded, `not_here`, `not_read` for a type kyubi does not read,
    /// `nothing` or `found`.
    pub state: String,
    /// Whether the details are open: `…row.<k>.metadata`.
    pub open: bool,
    /// Whether the account's own file is warned of: `…row.<k>.exposed`
    /// while the details are closed.
    pub warned: bool,
    /// Whether the head has a moderator's note: `…row.<k>.exposes`.
    pub marked: bool,
    /// Whether the details ask to start a direct chat with the sender.
    pub asks_chat: bool,
    /// The kinds the window names, such as `place` or `camera`.
    pub kinds: Vec<String>,
}

/// A main-timeline row's place in a thread (features-and-mscs.md, Threads).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RowThreadSnapshot {
    /// `thread:<k>`, the key the thread list and the thread panel use.
    pub thread: String,
    /// `root` for the row that roots the thread; `reply` for a thread reply
    /// shown inline, whose link is `kyubi.panel.timeline.<p>.row.<k>.thread`.
    pub role: String,
    /// A root's reply count.
    pub replies: Option<u32>,
    /// A root's latest reply's sender, or a length marker, once known.
    pub latest_sender: Option<String>,
    /// A root's latest reply's text, or a length marker, once known.
    pub latest_text: Option<String>,
    /// A root's mark, `none`, `quiet`, `unread` or `mention` (TH-5), once
    /// its facts are read: where the threads module is active.
    pub mark: Option<String>,
    /// What the root's thread adds to its room's count, with the mark.
    pub count: Option<u64>,
    /// The root's thread's unread mentions, with the mark.
    pub mentions: Option<u64>,
}

/// A row's place in the key pool (D46).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PoolRowSnapshot {
    /// `shown`, with the shared-key badge, or `hidden` by the account's
    /// trust setting.
    pub state: String,
    /// `acct:<n>`: the account whose keys decrypted it, when it is in the
    /// window.
    pub by: Option<String>,
    /// That account's label, or a length marker.
    pub by_label: String,
    /// The badge's or the notice's text, or a length marker.
    pub text: String,
}

/// A timeline's shown pinned-events list.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PinnedSnapshot {
    /// The pinned events, in the SDK's order.
    pub entries: Vec<PinnedEntrySnapshot>,
    /// `pin:<k>`: the selected entry.
    pub selected: Option<String>,
}

/// One pinned event.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PinnedEntrySnapshot {
    /// `pin:<k>`: the entry.
    pub reference: String,
    /// `user:<k>`: its sender.
    pub from: Option<String>,
    /// Its text, or a length marker.
    pub text: String,
}

/// A timeline's open poll dialog (polls module), without its text.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PollDraftSnapshot {
    /// How many characters the question holds.
    pub question_chars: usize,
    /// How many answers were added.
    pub answers: usize,
    /// Whether results stay hidden until the poll ends.
    pub undisclosed: bool,
    /// How many answers one user may select.
    pub max_selections: u64,
}

/// A timeline's open invite dialog. The user ID typed is an identifier and
/// is given by length only, whatever the redaction.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct InviteDialogSnapshot {
    /// How many characters the user-ID field holds.
    pub user_chars: usize,
    /// The names of the people suggested, or length markers, without a user
    /// ID (protocol 64).
    pub people: Vec<String>,
    /// The place of the selected one, from 1 (protocol 64).
    pub selected: Option<usize>,
    /// Whether its invite is out, waiting for the account's answer.
    pub sending: bool,
    /// How many characters the reason has (protocol 63).
    pub reason_chars: usize,
}

/// An invite that failed and waits for the user's choice: retry with the
/// room's history, or invite without it (Q70). It names no user.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct FailedInviteSnapshot {
    /// `invite:<k>`: the key `invite::RetryWithHistory` and
    /// `SendWithoutHistory` take as `{"invite": k}`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Whether a choice for it is out, waiting for the account's answer.
    pub sending: bool,
}

/// The open attachment review dialog of a timeline or a thread, without the
/// file's name or the caption.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct AttachmentReviewSnapshot {
    /// `preparing`, `ready` or `failed`; of a file that is forwarded as it
    /// is, `same`, or `fetching` while it is fetched for a new copy (D1372).
    pub stage: String,
    /// What the processing step did: `stripped`, `re_encoded`, `as_is`,
    /// `ask` or `refused`.
    pub done: Option<String>,
    /// The kinds of thing found, in order.
    pub findings: Vec<String>,
    /// Whether the parse of what would be uploaded succeeded.
    pub parse_ok: bool,
    /// Whether the user confirmed every finding.
    pub confirmed: bool,
    /// How the file is named: `neutral`, `random`, `hash` or `original`
    /// (D583, protocol 65).
    pub naming: String,
    /// Whether original quality is asked for.
    pub original_quality: bool,
    /// Whether a send waits for the actor's answer.
    pub sending: bool,
    /// The name the item is sent under, while it is the neutral one.
    pub name: Option<String>,
    /// The MIME type the upload declares.
    pub mime_type: Option<String>,
    /// The size of what would be uploaded, in bytes.
    pub len: Option<u64>,
    /// The width the upload declares, of a picture.
    pub width: Option<u32>,
    /// The height the upload declares, of a picture.
    pub height: Option<u32>,
    /// Whether the picture to upload has more than one frame.
    pub animated: bool,
    /// Whether the dialog shows a picture of what would be uploaded.
    pub pictured: bool,
    /// How many characters the caption holds.
    pub caption_chars: usize,
    /// Whether it goes as the answer to the message the composer replies to
    /// (protocol 85).
    #[serde(default)]
    pub replies: bool,
}

/// A timeline's or the navigator's open report dialog. The reason is the
/// user's text and is given by length only, whatever the redaction.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ReportSnapshot {
    /// `room`, `event` or `user`.
    pub subject: String,
    /// `msg:<k>`: the reported row, for an event or its sender.
    pub row: Option<String>,
    /// How many characters the reason holds.
    pub reason_chars: usize,
}

/// One message a search found (protocol 43): no user ID and no event ID.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct FoundSnapshot {
    /// `found:<n>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// `acct:<n>` of each account that found it.
    pub accounts: Vec<String>,
    /// `acct:<n>`: the one it opens as.
    pub opens_as: String,
    /// `room:<k>`.
    pub room: String,
    /// The sender's display name, or a length marker; none when they set
    /// none.
    pub sender: Option<String>,
    /// When it was sent, in milliseconds since the epoch.
    pub time: u64,
    /// What it has besides text: `image`, `video`, `audio`, `file`, `poll`
    /// or `sticker`.
    pub has: Option<String>,
    /// The part of its text shown, or a length marker.
    pub text: String,
}

/// One member of a members view, named by the app's interned key: no user
/// ID.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct MemberSnapshot {
    /// `user:<k>`.
    #[serde(rename = "ref")]
    pub reference: String,
    /// The display name they set, or a length marker; none when they set
    /// none.
    pub name: Option<String>,
    /// Whether the member is the panel's account.
    pub own: bool,
    /// `joined`, `invited`, `left` or `banned`.
    pub membership: String,
    /// The member's power level; none for a creator, whose power is above
    /// every number.
    pub power: Option<i64>,
    /// `creator`, `administrator`, `moderator` or `user`.
    pub role: String,
    /// Whether it is marked for an act on several (D473, protocol 46).
    #[serde(default)]
    pub marked: bool,
}

/// The question before a message is deleted (protocol 48).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct DeletionSnapshot {
    /// `msg:<k>`: the message. Empty where the message that was not sent is
    /// asked about, which may be in no row.
    pub row: String,
    /// Whether it was not sent yet, and is only taken back.
    pub unsent: bool,
    /// The dialog's text, which names the account, or a length marker.
    pub text: String,
    /// How long the reason typed so far is, where one can be given
    /// (protocol 48).
    #[serde(default)]
    pub reason_chars: Option<usize>,
}

/// The open emoji picker (protocol 51).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct EmojiPickerSnapshot {
    /// What it picks for: `composer` or `reaction`.
    pub of: String,
    /// What it lists: `emoji` or `stickers` (protocol 61).
    pub shows: String,
    /// How many characters the filter holds.
    pub query_chars: usize,
    /// How many emoji or stickers it lists.
    pub listed: usize,
    /// The selected emoji's category while the filter is empty, or the pack
    /// of the selected picture.
    pub category: Option<String>,
    /// The selected emoji, or `:name:` of the selected picture.
    pub selected: Option<String>,
}

/// The mode of a composer with Vim's keys (protocol 64).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct VimSnapshot {
    /// `insert`, `normal`, `visual`, `visual_line` or `replace`.
    pub mode: String,
    /// The keys pressed of a command that is not complete.
    pub pending: String,
}

/// The slash command a composer holds (protocol 60).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct CommandSnapshot {
    /// How the command is written.
    pub usage: String,
    /// The piece of the usage line the caret stands in, if any.
    pub here: Option<String>,
    /// What is wrong with it so far, if anything, or a length marker: it
    /// can repeat a word that was typed (protocol 61).
    pub problem: Option<String>,
}

/// The question before rooms are joined or left (protocol 60).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RoomsSnapshot {
    /// `join`, `leave`, `name` or `topic`.
    pub act: String,
    /// `checking`, `asked`, `acting` or `finished`.
    pub stage: String,
    /// Whether it only shows what would happen.
    pub dry_run: bool,
    /// How each room fares: `listed`, `warned`, `sent`, `done` or `failed`.
    pub rooms: Vec<String>,
    /// The places, from 1, of the rooms the user left out (protocol 77).
    #[serde(default)]
    pub left_out: Vec<usize>,
    /// The place, from 1, of the room the keys are on, while rooms can be
    /// left out (protocol 77).
    #[serde(default)]
    pub selected: Option<usize>,
    /// How many characters the reason has; none where none can be given
    /// (protocol 63).
    pub reason_chars: Option<usize>,
}

/// The composer's open completion menu (protocol 51).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct CompletionSnapshot {
    /// `people`, `rooms`, `emoji`, `commands`, `flags` or `values`.
    pub kind: String,
    /// The entries' labels, or length markers. None holds a user ID.
    pub entries: Vec<String>,
    /// The selected entry's place, from 1.
    pub selected: usize,
}

/// What holds back the sends of a panel's room, a request the homeserver
/// did not take (protocol 48). It may be of a message the panel does not
/// show.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct UnsentSnapshot {
    /// `message`, `edit`, `deletion`, `reaction`, `vote` or `unknown`.
    pub what: String,
    /// Why it was not sent, as a row names it.
    pub failure: String,
    /// Whether the account sends it again by itself.
    pub retried: bool,
}

/// What a panel's room says of its members' changed identities (D870,
/// protocol 84).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct IdentitySnapshot {
    /// `reset`, `broken` or `lapsed`.
    pub change: String,
    /// How many people it is about.
    pub people: usize,
    /// Whether nothing encrypted is sent into the room meanwhile.
    pub holds: bool,
    /// How many of them `timeline::BlockIdentity` covers (protocol 95).
    pub blockable: usize,
    /// The question before they are blocked, while it waits, or a length
    /// marker (protocol 95).
    pub asks: Option<String>,
}

/// The confirmation `writing.composer.confirm_send` asks for before a send.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct SendAsSnapshot {
    /// `message`, `reply` or `react`.
    pub send: String,
    /// `acct:<n>`: the account the send goes out as.
    pub account: String,
    /// The dialog's text, which names that account, or a length marker.
    pub text: String,
}

/// The question about a long message, which was not sent (protocol 64).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct LongMessageSnapshot {
    /// What it asks, with the message's length.
    pub text: String,
    /// What the message would lose as a file.
    pub note: Option<String>,
    /// Whether it can go as a message too.
    pub message: bool,
    /// Whose settings can remember the answer: `profile`, `account` or
    /// `room`; none where no place would do.
    pub remember_in: Option<String>,
    /// Whether they will.
    pub remember: bool,
}

/// A device in a person view (protocol 51).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PersonDeviceSnapshot {
    /// `device:<k>`: `k` is what `person::BlockDevice` takes (protocol 65).
    #[serde(rename = "ref")]
    pub reference: String,
    /// The name its owner gave it, or a length marker.
    pub name: Option<String>,
    /// Who vouches for it: `verified`, `signed`, `own_unverified`,
    /// `owner_changed`, `not_signed` or `blocked` (protocol 91).
    pub trust: String,
    /// Whether it can read what the account sends: `reads`, `on_request`,
    /// or why not, as `not_signed`, `not_verified`, `blocked`,
    /// `identity_changed`, `no_own_identity`, `own_unverified` or
    /// `owner_changed`.
    pub reads: String,
    /// Whether it is the device kyubi runs as.
    pub this: bool,
    /// What its button does, `block` or `unblock`; none for a device of the
    /// user's own (protocol 65).
    pub button: Option<String>,
    /// `acct:<n>`: the accounts of the profile that block it (protocol 65).
    pub blocked_by: Vec<String>,
    /// Those that are blocking it or lifting its block (protocol 65).
    pub blocking: Vec<String>,
    /// Those that could not (protocol 65).
    pub block_failed: Vec<BlockFailedSnapshot>,
}

/// An account that could not block a device, or not lift its block (protocol
/// 65).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct BlockFailedSnapshot {
    /// `acct:<n>`.
    pub account: String,
    /// `offline`, `request_failed`, `not_listed`, `store`, `stopped` or
    /// `no_turn`.
    pub why: String,
}

/// A person view's question about a device (protocol 65), or about all of
/// them (protocol 95).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct BlockAskSnapshot {
    /// `device:<k>`; none where it is about all devices of the person.
    pub device: Option<String>,
    /// `block` or `unblock`.
    pub act: String,
    /// `acct:<n>`: the accounts it could be done for, the view's own among
    /// them; `person::BlockForAll` covers them where there are several.
    pub all: Vec<String>,
    /// The others for which the reverse could be done, which
    /// `person::BlockForOthers` does.
    pub others: Vec<String>,
    /// The question's text, or a length marker.
    pub text: String,
}

/// A room or a space in a person view, which the person and accounts of the
/// profile are in (protocol 51; the accounts and the role since 64).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PersonRoomSnapshot {
    /// `shared:<k>`: `k` is what `person::OpenRoom` takes, and no account's
    /// key for the room.
    #[serde(rename = "ref")]
    pub reference: String,
    /// Its name, or a length marker.
    pub name: String,
    /// `acct:<n>`: the account it opens as.
    pub account: String,
    /// The accounts in it.
    pub accounts: Vec<String>,
    /// The person's name in it where that is another, or a length marker.
    pub nick: Option<String>,
    /// The person's role in it, as a member's.
    pub role: Option<String>,
    /// Their power level; none for a creator, or where it is not known.
    pub power: Option<i64>,
}

/// A members view's question before a new direct chat (protocol 23): the
/// member it asks about, by key, never by user ID.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ChatAskSnapshot {
    /// `user:<k>`: the member.
    pub member: String,
    /// The question's text, or a length marker.
    pub text: String,
}

/// A link's question in a timeline panel (protocol 18). It names what is
/// asked, never the link.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct LinkAskSnapshot {
    /// `browser` (which one opens it), `program` (whether the system's
    /// program for mail or files does), `copy` (no program gets it), `join`
    /// (a room the account has not joined) or `chat` (a user it has no
    /// direct room with).
    pub ask: String,
    /// The question's text, or a length marker.
    pub text: String,
    /// What the panel at a link shows, for `browser` and `program`
    /// (protocol 73, D900).
    #[serde(default)]
    pub browser: Option<LinkBrowserSnapshot>,
}

/// The panel at a link (protocol 73, D900).
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[schemars(inline)]
pub struct LinkBrowserSnapshot {
    /// What the link leaves behind: `nothing`, `proxy` or `tor`.
    pub leaves: String,
    /// Whether the address passes for another site's.
    pub doubtful: bool,
    /// The browsers it offers, by name and in order. `link::OpenWith`
    /// counts them from 1.
    pub offers: Vec<String>,
    /// The place of the marked one among them, from 1.
    pub marked: Option<usize>,
    /// Whether "Don't ask again" is ticked; none where it is not offered.
    pub remember: Option<bool>,
    /// Where that holds: `this room`, `this account` or `this profile`.
    pub scope: String,
    /// Whether it says that the link was copied, since Tor Browser runs and
    /// may not take it.
    pub copied: bool,
}

/// The confirmation before acting on a row the key pool decrypted.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct ConfirmSnapshot {
    /// `reply`, `quote` or `react`.
    pub action: String,
    /// `msg:<k>`: the row.
    pub row: String,
    /// `acct:<n>`: the account whose keys decrypted it.
    pub by: Option<String>,
    /// The dialog's text, or a length marker.
    pub text: String,
}

/// One region of the workspace.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct RegionSnapshot {
    /// `centre`, `left`, `right` or `bottom`.
    pub region: String,
    /// `shown`, `hidden` or `auto_hide`; always `shown` for the centre.
    pub visibility: String,
    /// The dock's size in text units, or 0 for the centre.
    pub size: u32,
    /// The region's tree, or none for an empty dock.
    pub tree: Option<NodeSnapshot>,
}

/// One node of a layout tree.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum NodeSnapshot {
    /// A split with its children and their weights.
    Split {
        /// The node's ID, as `index.generation`.
        id: String,
        /// `horizontal` (side by side) or `vertical` (stacked).
        axis: String,
        /// Weights in basis points, summing to 10 000.
        weights: Vec<u32>,
        /// The children, in order.
        children: Vec<NodeSnapshot>,
    },
    /// A tab group with its panels.
    TabGroup {
        /// The node's ID, as `index.generation`.
        id: String,
        /// The panels, in tab order.
        panels: Vec<PanelSnapshot>,
        /// The index of the active panel.
        active: usize,
        /// Whether the group is collapsed to a strip.
        collapsed: bool,
    },
}

/// One panel.
#[derive(Serialize, Deserialize, schemars::JsonSchema)]
pub struct PanelSnapshot {
    /// The panel's `PanelId`.
    pub id: u64,
    /// The view kind, such as `start`, `room_list` or `log`.
    pub view: String,
    /// The panel's accessible label: the view's title, or a length marker
    /// when it names an account, a room or a person (protocol 61).
    pub label: String,
    /// Whether the panel is a preview, which the next preview replaces
    /// unless it is kept.
    #[serde(default)]
    pub preview: bool,
    /// Whether its tab says that something is unread there, by a dot or a
    /// number (protocol 64).
    #[serde(default)]
    pub unread: bool,
    /// The number on its tab: the unread messages that mention the user or
    /// hold a keyword (protocol 64).
    #[serde(default)]
    pub mentions: u64,
    /// The panel's view model, for the views that have one.
    pub model: Option<PanelModel>,
}
