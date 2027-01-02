// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Workspace` entity: it owns the core's [`Layout`], reconciles GPUI
//! elements from it after every edit, and turns each action into exactly one
//! `kyubi-core::layout` edit ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#reconcile-into-gpui-entities)).
//! It decides nothing about the layout itself (D8, D15, D17): where a panel
//! goes, which group takes focus and what is drawn are the core's answers.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable as _, IntoElement, ParentElement, Pixels,
    Render, Role, SharedString, Styled, Subscription, WeakEntity, Window, div, prelude::*,
    relative, rems,
};
use gpui_base::input::{self, InputAccessibility, Paste, TextareaState};
use kyubi_core::appearance::{LastInput, ThemeMode, ZoomStep};
use kyubi_core::attachment::NameMode;
use kyubi_core::capture::CaptureRead;
use kyubi_core::completion::MenuStep;
use kyubi_core::composer::{
    ComposerState, EnterKey, EnterStep, EscapeStep, enter_step, escape_step,
};
use kyubi_core::connect_when::Cause;
use kyubi_core::key_pool::EnabledRead;
use kyubi_core::layout::{
    AcctRef, Axis, CentreAnswer, Closing, ContextKey, Dest, Direction, Drawn, EditError, Layout,
    NodeId, NodeView, OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole, Region, Side,
    SidebarAnswer, SidebarEdit, Visibility,
};
use kyubi_core::log_select;
use kyubi_core::long_message::Choice;
use kyubi_core::navigator::Step;
use kyubi_core::renderer::UnsupportedEvents;
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::sealed_settings::EditWish;
use kyubi_core::timeline_list::{Move, PageMove};
use kyubi_core::window_chrome::{self, Group, Stands};
use kyubi_feature_api::host::HostRequest;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountState, Command, Tab};
use kyubi_matrix::account::manager::PasswordLogin;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowPool, SendState, UserKey};
use kyubi_matrix::storage::exits::ExitSource;
use kyubi_settings::groups::NavigatorStyle;
use kyubi_settings::theme::Token;

use self::context_menu::HasMenu as _;
use self::context_menu::actions::Subject;
use self::pointing::Shows as _;
use crate::a11y::Pressable as _;
use crate::accounts::navigator as nav_actions;
use crate::accounts::{
    self, AccountModel, AccountsGlobal, Marker, Reader, Told, composer, pooled_row,
};
use crate::actions::{self, RegionArg};
use crate::capture::{self, Capture, FirstHiddenShown};
use crate::emoji::faces::EmojiFaces as _;
use crate::features::FeatureState;
use crate::heard::HeardNotes;
use crate::module_rows;
use crate::os_contrast::{self, SystemContrast};
use crate::os_window;
use crate::palette::{Listing, Palette, Recent};
use crate::scroll::scrolled;
use crate::sealed_files::SealedRead;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{self, EditorAction, EditorState};
use crate::snapshot::{
    AccountSnap, ConfirmSnap, ModelSnap, NodeSnap, PanelSnap, PoolSnap, RailSnap, RegionSnap,
    RowSnap, SendAsSnap, TabSnap, WorkspaceSnap,
};
use crate::theme::brought::AssetsLooked;
use crate::theme::live::ThemesRead;
use crate::theme::shape::{self, Depth as _, InCorner as _};
use crate::theme::{
    FRAME, OUTLINE, Place, RADIUS_PANEL, RADIUS_SMALL, Tokens, Wanted, scaled, spaced,
};
use crate::views::ViewKind;
use crate::which_key::WhichKey;
use chrome::TAB_BAR;
use dividers::shares;
use timeline_list::RowMove;

mod account_manager;
mod account_page;
#[cfg(test)]
mod account_page_tests;
mod acting;
mod acting_view;
mod add_account;
mod add_account_view;
mod delete_command;
mod deleting;
mod deleting_view;
mod own_member;
mod whois;
pub use add_account::AddSnap;
#[cfg(test)]
mod add_account_tests;
pub use account_manager::{ManagerSnap, RenameSnap};
mod announcer;
mod answered;
mod arrived;
mod attachment_review;
mod avatars;
#[cfg(test)]
mod badge_tests;
mod badges;
#[cfg(test)]
mod beside_tests;
mod bot_commands;
mod bot_marks;
mod broadcast;
mod broadcast_tree;
mod broadcast_view;
mod button_form;
mod buttons;
mod change_lines;
mod change_words;
mod changes;
mod chrome;
mod cleaning;
mod command_line;
mod command_table;
pub use command_line::CommandSnap;
pub(crate) use command_table::names as own_command_names;
mod commands;
mod completion;
mod composer_marks;
mod connection_form;
mod context_menu;
#[cfg(test)]
mod context_menu_tests;
pub(crate) mod create_join;
#[cfg(test)]
mod create_join_tests;
mod custom_emoji;
pub use attachment_review::ReviewSnap;
mod deed_dialog;
mod device_blocks;
mod device_mark;
mod devices_sheet;
mod dividers;
mod draft_text;
mod drafts;
mod drag;
#[cfg(test)]
mod drag_tests;
#[cfg(test)]
mod drift_tests;
#[cfg(test)]
mod edge_tests;
mod edges;
mod emoji_large;
mod emoji_picker;
mod emoji_search;
mod escape;
mod exits;
mod exits_sheet;
#[cfg(test)]
mod exits_tests;
#[cfg(test)]
mod extents_tests;
mod file_facts;
mod focused;
mod focused_row;
pub(crate) mod forward;
#[cfg(test)]
mod golden_tests;
#[cfg(test)]
mod guard_tests;
mod head_line;
mod header_fit;
mod held_keys;
#[cfg(test)]
mod hint_tests;
mod hints;
mod history;
#[cfg(test)]
mod home_tests;
mod homes;
pub(crate) mod id_draw;
mod id_words;
mod identity;
mod identity_notice;
#[cfg(test)]
mod identity_reset_tests;
mod inbox;
mod inbox_requests;
mod inbox_view;
mod into_composer;
mod invite_people;
mod invited;
mod invites;
pub use inbox::{InboxRowSnap, InboxSnap};
pub use invites::{FailedInviteSnap, InviteSnap};
mod knocking;
mod knocking_view;
mod membership;
pub use acting::ActingSnap;
pub use acting::actions as acting_actions;
pub use deleting::actions as deleting_actions;
pub use deleting::{DeletedSnap, DeletingSnap};
pub use knocking::KnockSnap;
pub use knocking::actions as knocking_actions;
pub use membership::actions as membership_actions;
pub use membership::{CommonSnap, InvitationSnap, LeavingSnap};
pub(crate) use people::plain_name as plain_room_name;
pub use put_out::PutOutSnap;
pub use requests::RequestsSnap;
#[cfg(test)]
mod invite_tests;
mod key_lookup;
pub(crate) mod key_tip;
pub(crate) use key_tip::plain_tip;
mod freeze_reports;
#[cfg(test)]
mod freeze_reports_tests;
#[cfg(test)]
mod kept_tasks_tests;
mod keys_mark;
pub(crate) mod labels;
mod landing;
mod latest_tip;
mod layout_list;
#[cfg(test)]
mod layout_swap_tests;
pub(crate) mod layouts;
#[cfg(test)]
mod layouts_tests;
mod link_address;
mod link_browsers;
mod link_opener;
mod link_panel;
mod link_tips;
mod log_tip;
mod log_view;
mod long_message;
mod manage;
mod manage_picture;
mod manage_view;
mod media;
mod media_viewer;
mod members;
#[cfg(test)]
mod membership_tests;
mod membership_view;
mod menu_window;
mod message_edit;
mod message_tasks;
mod message_ticks;
mod messages_at;
mod motions;
#[cfg(test)]
mod mouse_alone_tests;
#[cfg(test)]
mod mouse_tests;
mod nav_keys;
/// One resize keystroke moves 5 % of the parent (ui-and-keyboard.md,
/// Weights and integer geometry).
mod nav_style;
mod nav_tab;
mod nav_ticks;
mod navigator;
mod navigator_view;
mod new_tab;
mod nontext;
mod notifier;
mod player_page;
mod sounds;
pub use notifier::end_if_over as end_dnd_if_over;
mod one_place;
#[cfg(test)]
mod one_place_tests;
#[cfg(test)]
mod open_by_mouse_tests;
mod other_bans;
mod outages;
mod outside;
mod own_asks;
#[cfg(test)]
mod own_asks_tests;
mod page_turns;
#[cfg(test)]
mod palette_tests;
mod paste_check;
mod pasted;
mod pausing;
#[cfg(test)]
mod pausing_tests;
pub use pausing::start_mode;
mod drawings;
mod network_map;
mod people;
mod people_lines;
mod person;
pub use network_map::actions as network_map_actions;
pub use network_map::{NetworkMapSnap, SelectedNodeSnap};
mod own_words;
mod pinned_tabs;
#[cfg(test)]
mod pinned_tabs_tests;
mod pins;
mod pointed;
mod pointing;
mod poll_dialog;
#[cfg(test)]
mod poll_dialog_tests;
#[cfg(test)]
mod preset_tests;
mod previews;
mod privacy;
mod privacy_settings;
mod privacy_view;
mod privacy_words;
#[cfg(test)]
mod profile_work_tests;
pub use broadcast::{BroadcastFlowSnap, BroadcastRowSnap, BroadcastRunSnap, BroadcastSnap};
pub use privacy::actions as privacy_actions;
pub use privacy::{PrivacyAccountSnap, PrivacyFindingSnap, PrivacySnap};
pub use theme_editor::actions as theme_editor_actions;
pub use theme_editor::{ThemeEditorSnap, ThemeRowSnap};
pub use theme_fonts::ThemeFontsSnap;
mod questions;
mod quotes;
mod rails;
pub use poll_dialog::PollDraftSnap;
mod look_rooms;
mod own_deleted;
mod put_out;
mod read_only;
mod read_rooms;
mod read_together;
mod reason_field;
pub use reason_field::actions as reason_actions;
mod receipts;
mod removal;
pub use removal::RemovalSnap;
pub(crate) use removal::keys_at_stake;
mod people_commands;
mod quick_reactions;
mod quiet;
mod reading;
#[cfg(test)]
mod removal_tests;
mod reply_bell;
pub(crate) use reply_bell::NOTIFY_ON_REPLY;
mod send_key;
pub(crate) use send_key::SEND_KEY;
mod reporting;
mod requests;
mod require_tor;
mod reroute;
mod resend_state;
mod rich_paste;
mod rich_rows;
mod room_commands;
pub use room_commands::RoomsSnap;
pub use room_commands::actions as room_commands_actions;
pub use tasks::actions as tasks_actions;
pub use tasks::{TaskSnap, TasksSnap};
mod room_info;
mod room_picker;
mod room_preview;
mod room_settings;
#[cfg(test)]
mod room_settings_tests;
mod room_sidebar;
pub(crate) mod row_actions;
mod row_notes;
mod row_readers;
mod runs;
mod saved_layouts;
mod search;
mod search_history;
mod select;
#[cfg(test)]
mod select_tests;
mod send_as;
mod sender_facts;
mod sender_line;
mod server_page;
mod session;
mod session_file;
mod several;
#[cfg(test)]
mod several_tests;
mod several_view;
#[cfg(test)]
mod shape_tests;
pub(crate) use session_file::{LastShown, Windows};
#[cfg(test)]
mod saved_layout_name_tests;
#[cfg(test)]
mod saved_layouts_tests;
#[cfg(test)]
mod security_tests;
mod session_plan;
#[cfg(test)]
mod session_tests;
mod settings;
#[cfg(test)]
mod settings_tabs_tests;
mod several_messages;
mod share_ahead;
mod share_ahead_view;
mod share_history;
mod share_history_view;
mod shared_rooms;
#[cfg(test)]
mod sidebar_tests;
mod sight;
mod slash;
mod slide;
mod slider;
mod source;
mod source_redacted;
mod space_browser;
mod space_edit;
mod space_rows;
#[cfg(test)]
pub(crate) mod stage_tests;
mod staged;
#[cfg(test)]
mod timeline_turns_tests;
pub(crate) use staged::Seat;
mod spelling;
mod start;
mod status;
pub(crate) mod status_bar;
mod stickers;
mod sums;
pub(crate) mod switcher;
mod tab_focus;
#[cfg(test)]
mod tab_focus_tests;
mod tab_row;
#[cfg(test)]
mod tab_row_tests;
mod tab_style;
#[cfg(test)]
mod taskbar_tests;
mod tasks;
mod tasks_view;
mod text_dialog;
mod text_edits;
#[cfg(test)]
mod text_edits_tests;
mod text_line;
mod text_page;
mod text_select;
mod texts;
mod theme_editor;
#[cfg(test)]
mod theme_editor_tests;
mod theme_editor_view;
#[cfg(test)]
mod theme_files_tests;
mod theme_fonts;
#[cfg(test)]
mod theme_fonts_tests;
#[cfg(test)]
mod theme_picture_tests;
mod thread_paging;
mod thread_reactions;
mod thread_rows;
mod threads;
mod threads_view;
pub(crate) mod tick;
mod timeline_list;
mod timeline_view;
mod to_bot;
mod topic;
mod tor_circuit;
#[cfg(test)]
mod tor_circuit_tests;
mod trust_mark;
mod typed_in;
mod typing;
mod unread;
mod upgrade;
mod verification;
#[cfg(test)]
mod window_tests;
#[cfg(test)]
mod wishes_tests;
pub use verification::{FlowSnap, ResetSnap, VerificationSnap};
#[cfg(test)]
mod contract_tests;
#[cfg(test)]
mod live_files_tests;
mod unsent;
mod user_files;
#[cfg(test)]
mod user_files_tests;
#[cfg(test)]
mod verification_tests;
mod view_place;
#[cfg(test)]
mod view_tests;
mod vim;
mod visits;
#[cfg(test)]
mod walk_tests;
mod wheel;
mod who_reacted;
mod whole_time;
mod window_buttons;
pub(crate) mod window_geometry;
mod window_place;
mod zoom;
#[cfg(test)]
mod zoom_tests;

pub use account_manager::manager_actions as account_manager_actions;
pub use account_manager::rename_actions as device_rename_actions;
pub use account_page::actions as account_actions;
pub use add_account::actions as add_account_actions;
pub use attachment_review::actions as attachment_review_actions;
pub use broadcast::actions as broadcast_actions;
pub use button_form::actions as button_form_actions;
pub use buttons::actions as buttons_actions;
pub use changes::actions as change_actions;
pub use connection_form::{ConnectionSnap, actions as account_connection_actions};
pub use context_menu::actions as context_menu_actions;
pub use create_join::actions as create_join_actions;
pub use create_join::{CreateJoinSnap, Page as CreateJoinPage};
pub use deed_dialog::{DeedSnap, actions as account_deed_actions};
pub use devices_sheet::{DeviceSnap, DevicesSnap, actions as account_devices_actions};
pub use drawings::actions as drawing_actions;
pub use emoji_picker::actions as emoji_picker_actions;
pub use exits::exit_settings;
pub use exits_sheet::{ExitListSnap, ExitsSnap, actions as vpn_exits_actions};
pub use file_facts::actions as file_facts_actions;
pub use focused::actions as event_panel_actions;
pub use forward::actions as forward_actions;
pub use freeze_reports::actions as freeze_report_actions;
pub use hints::actions as hint_actions;
pub use identity_notice::actions as identity_actions;
pub use invites::actions as invite_actions;
pub use key_lookup::actions as key_lookup_actions;
pub(crate) use link_browsers::{Arranged, LinkBrowsers, browser_icon};
pub(crate) use link_opener::UNKNOWN_LINK;
pub use link_opener::actions as link_actions;
pub(crate) use link_panel::settings as link_settings;
pub use log_view::actions as log_actions;
pub use manage::actions as manage_actions;
pub use media::SaveFolder;
pub use media::actions as media_actions;
pub use media_viewer::actions as media_viewer_actions;
pub use members::actions as members_actions;
pub use message_edit::actions as message_edit_actions;
pub use message_ticks::actions as message_ticks_actions;
pub(crate) use motions::Scene;
pub use motions::actions as motion_actions;
use navigator::OpenRoom;
pub use own_words::actions as dictionary_actions;
use page_turns::AskedBy;
pub(crate) use people::plain_name;
pub use person::actions as person_actions;
pub use pins::actions as pins_actions;
pub use player_page::Plays;
pub use poll_dialog::actions as poll_dialog_actions;
pub use previews::actions as preview_actions;
pub use quiet::actions as quiet_actions;
pub use quotes::actions as quote_actions;
pub use removal::removal_actions as account_removal_actions;
pub use reporting::actions as report_dialog_actions;
pub use rich_rows::actions as rich_text_actions;
pub use room_info::actions as room_info_actions;
pub use room_preview::actions as room_preview_actions;
pub use room_settings::actions as room_settings_actions;
use row_actions::{Act, TimelineUi};
pub use search::actions as search_actions;
pub use settings::actions as account_settings_actions;
pub use several::actions as several_actions;
pub use share_ahead::AheadSnap;
pub use share_ahead::actions as share_ahead_actions;
pub use share_history::actions as share_history_actions;
pub use share_history::{LackingKeysSnap, OfferedHistorySnap, SharingSnap};
pub use source::actions as source_actions;
use space_browser::BrowserUi;
pub use space_browser::actions as space_browser_actions;
pub use status::ActionAnswer;
use status::{Serial, StatusLine};
pub use text_dialog::actions as message_text_actions;
pub use threads::actions as thread_select_actions;
pub use topic::actions as topic_actions;
pub use tor_circuit::CircuitSnap;
pub use unsent::actions as unsent_actions;
pub use upgrade::{actions as upgrade_actions, ways as upgrade_ways};
pub use user_files::actions as user_files_actions;
pub use verification::actions as verification_actions;
pub use vim::actions as vim_actions;
pub use who_reacted::actions as reactions_actions;

const RESIZE_STEP: u32 = 500;

/// The room round a navigator that floats where the other panels have no
/// gaps (D1223), before the scale of the interface.
const FLOATING: f32 = 8.;

/// The button that empties a filter field.
const CLEAR_FILTER: &str = "Clear the filter";

/// The first context key interned for a timeline or an account's settings
/// editor; keys below it are the single-context views' ([`ViewKind::key`]).
const FIRST_INTERNED_CONTEXT: u64 = 1000;

/// The notice of a window that opens on settings that could not all be read
/// (D147).
const UNREAD_SETTINGS: &str =
    "Some settings could not be read, so the safest are in use: see `kyubi config check`.";

/// The setting that hides the window from screen capture (D42).
const CAPTURE_SETTING: &str = "privacy.screen_capture.exclude";

/// What a screen-capture call put in the notice of the status line.
struct CaptureSaid {
    /// The line it stands in.
    line: Serial,
    /// What failed, in the line's words.
    failed: String,
    /// Whether the line ends with the first-hidden notice.
    first: bool,
    /// The notice it was put beside.
    beside: Option<StatusLine>,
}

/// What the status line says of an edit the navigator's sidebar does not
/// take (D94).
const SIDEBAR_REFUSED: &str =
    "Refused: the left dock is the navigator's, which is not split, moved or shared";

/// Where a list's selection goes on one step: the core's decision (NV-1 to
/// NV-5). The shell converts between `usize` and the core's `u32`; a list
/// longer than `u32::MAX` items is taken as that long.
pub(crate) fn move_in(current: Option<usize>, len: usize, step: Step) -> Option<usize> {
    let len = u32::try_from(len).unwrap_or(u32::MAX);
    let current = current.map(|c| u32::try_from(c).unwrap_or(u32::MAX));
    kyubi_core::navigator::move_selection(current, len, step).and_then(|i| usize::try_from(i).ok())
}

/// What a panel shows.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum PanelKind {
    /// A single-context view.
    View(ViewKind),
    /// The timeline of (account, room): the account's index in
    /// `Workspace::accounts` and the room's key.
    Timeline(usize, RoomKey),
    /// A settings editor.
    Settings(SettingsOf),
    /// A space browser, by its context key in `Workspace::browsers`.
    SpaceBrowser(u64),
    /// A thread panel of (account, room, thread), hosted for the threads
    /// module (`threads`).
    Thread(usize, RoomKey, kyubi_matrix::account::threads::ThreadKey),
    /// A room's thread list, hosted for the threads module.
    ThreadList(usize, RoomKey),
    /// An event panel of (account, room): an event the timeline had not
    /// loaded, with its context (D68), by its context key, which is also
    /// the actor's number for it (`focused.rs`).
    Event(usize, RoomKey, u64),
    /// The members view of (account, room) (`members.rs`).
    Members(usize, RoomKey),
    /// The Manage view of (account, room) (`manage.rs`).
    Manage(usize, RoomKey),
    /// The page that sets several rooms of an account together, by its
    /// context key (`several.rs`).
    Several(usize, u64),
    /// A search of an account's messages, in one room or in every room
    /// (`search.rs`, D360).
    Search(usize, Option<RoomKey>),
    /// What the room of (account, room) is (`room_info.rs`, D362).
    RoomInfo(usize, RoomKey),
    /// Who somebody in a room is, through an account (`person.rs`, D440).
    Person(usize, kyubi_matrix::account::person::PersonIn),
    /// The verification panel of an account, by its index in
    /// `Workspace::accounts` (`verification.rs`).
    Verification(usize),
    /// The source panel of a row of (account, room), by its context
    /// key (`source.rs`).
    Source(usize, RoomKey, u64),
    /// A panel of a saved layout kept as it was written, by its context
    /// key (`session.rs`, D110).
    Kept(u64),
}

/// What a settings editor is for.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum SettingsOf {
    /// The window: its profile, all profiles and each account of the
    /// profile, whichever tab is shown (D660).
    Window,
    /// A room or a space of an account.
    Room(usize, RoomKey),
}

impl SettingsOf {
    /// The account a room's is seen through; the window's is of none.
    fn account(self) -> Option<usize> {
        match self {
            Self::Window => None,
            Self::Room(account, _) => Some(account),
        }
    }
}

/// What the navigator browses (D38): an account of the rail, by its index
/// in `Workspace::accounts`, one of its space tabs, and the selected room
/// of that tab's tree.
#[derive(Clone, Copy, Debug)]
struct NavState {
    account: usize,
    tab: Tab,
    selection: usize,
}

/// One window's workspace.
pub struct Workspace {
    layout: Layout,
    /// A focus handle per live panel, keyed by `PanelId`, so GPUI focus can
    /// follow the core's focus.
    focus_handles: HashMap<u64, FocusHandle>,
    /// The focused panel, as of the last frame, where GPUI's focus is on the
    /// panel itself and not on something drawn in it (its composer, a
    /// dialog's input): the panel whose list holds the keys, which alone
    /// draws its selection.
    list_keys: Option<u64>,
    /// How many frames `render` has drawn (`frames`).
    frames: u64,
    /// What the links that were looked at name (D713).
    link_tips: link_tips::LinkTips,
    /// How far each text of a row's head is moved down to share one
    /// baseline, measured in `render` (D125).
    head_baseline: head_line::HeadBaseline,
    /// How wide the margin with the avatars and the times is, measured
    /// with it.
    sender_margin: head_line::SenderMargin,
    /// The resolved theme mode (AP-1).
    mode: ThemeMode,
    tokens: Tokens,
    /// Which elements take identity colours (`appearance.identity_colours`,
    /// D116), as of the last read.
    identity_colours: kyubi_settings::groups::IdentityColours,
    /// What was wrong with the themes the settings name when the colours were
    /// last applied, so that it is said once.
    theme_faults: Vec<crate::theme::library::Fault>,
    /// `interface.panels.focus_mark` (D117), as of the last read.
    focus_mark: kyubi_settings::groups::FocusMark,
    /// What is asked of the window's own buttons (D1223).
    controls: window_buttons::Asked,
    /// Whether the window bar says Kyubi's name
    /// (`appearance.window.show_app_name`).
    app_named: bool,
    /// Whether a lone room's header is to stand in the window bar
    /// (`appearance.window.header_merge`).
    merges_header: bool,
    /// The panel whose header is in the window bar in this frame.
    merged: Option<PanelId>,
    /// The colour of counts without a mention (`appearance.colours.unread_counts`,
    /// D1146).
    unread_counts: kyubi_settings::groups::UnreadCounts,
    /// How wide pages in panels get (`interface.panels.page_width`, D1260).
    page_width: crate::theme::PageWidth,
    /// The longest a picture in a message is drawn on either side, in design
    /// pixels (`messages.media.picture_size`, D1207).
    picture_size: f32,
    /// Whether a count with a mention among it says so by more than its
    /// colour (D1220).
    without_colour: bool,
    /// That of a direct chat's (`appearance.colours.direct_counts`, D1245).
    direct_counts: kyubi_settings::groups::DirectCounts,
    /// The picture behind the window, where there is one (D1004).
    behind: crate::theme::behind::BehindWindow,
    /// The fonts of a theme that the settings name (D1006).
    brought_fonts: Vec<crate::theme::fonts::Brought>,
    /// `appearance.size.zoom` (D170), as of the last read.
    zoom: kyubi_settings::groups::Zoom,
    /// What everything is drawn at, in percent: the zoom and the system's
    /// text size together (D1220).
    drawn_size: u32,
    /// What the last action said, refused or not, shown in the status line.
    status: Option<StatusLine>,
    /// Whether the mouse button that is down was pressed at the window's edge
    /// ([`edges`]).
    edge_press: std::rc::Rc<std::cell::Cell<bool>>,
    /// A notice that is not a refusal (the screen-capture notice, D42),
    /// shown in the status line while no refusal is, until its time is over
    /// or the next successful edit. The automation endpoint never reports it
    /// as a refusal.
    notice: Option<StatusLine>,
    /// What the last screen-capture call put in [`Self::notice`].
    capture_said: Option<CaptureSaid>,
    /// Whether the copy and the paste being made are of plain text (D1330,
    /// D1331).
    plain_copy: bool,
    plain_paste: bool,
    /// The time the message on screen has left (D420).
    message_clock: status_bar::MessageClock,
    /// `appearance.status_bar` (D420), as of the last read.
    status_bar: kyubi_settings::groups::StatusBar,
    /// How many edits have succeeded; snapshots report it.
    revision: u64,
    palette: Option<Entity<Palette>>,
    /// The commands run from it lately, in memory only (D334).
    recent: Recent,
    /// What had the focus when the palette opened, which has it again once
    /// the palette closes.
    palette_back: Option<FocusHandle>,
    /// The open context menu (D161).
    menu: Option<Entity<context_menu::ContextMenu>>,
    /// Timed mutes, and why something notified (`quiet.rs`).
    quiet: quiet::QuietUi,
    /// The panel at a link, and what is known of the links before it
    /// (D900).
    links: link_panel::LinkUi,
    which_key: Entity<WhichKey>,
    /// Every account, in the order they were added; a panel's account is
    /// its index here plus one, as an `AcctRef`.
    accounts: Vec<AccountModel>,
    /// The interned timeline contexts: context key to (account, room).
    timeline_contexts: HashMap<u64, (usize, RoomKey)>,
    /// The interned account settings contexts: context key to account.
    settings_contexts: HashMap<u64, SettingsOf>,
    /// The next context key to intern; timelines and settings editors share
    /// the key space.
    next_context: u64,
    /// The pictures that move (`motions.rs`).
    motions: std::rc::Rc<motions::Motions>,
    /// Each settings editor panel's state, by `PanelId`.
    editors: HashMap<u64, EditorState>,
    /// The areas folded in their lists of sections (D1192).
    settings_folds: settings_editor::Folds,
    /// What the navigator browses.
    nav: NavState,
    /// Its folds, its filter field and its scroll (`navigator.rs`).
    navigator: navigator::NavUi,
    /// The avatars' images (`avatars.rs`).
    avatars: avatars::AvatarsUi,
    /// The previews of images in messages (`previews.rs`).
    previews: previews::PreviewsUi,
    /// The first lines of text files in messages (`texts.rs`).
    texts: texts::TextsUi,
    /// When the messages came in (`arrived.rs`).
    arrived: arrived::Arrived,
    /// What the files of messages give away (`file_facts.rs`).
    file_facts: file_facts::FileFactsUi,
    /// The image packs of the rooms (`custom_emoji.rs`).
    packs: custom_emoji::PacksUi,
    /// The commands of the rooms' bots (`bot_commands.rs`).
    bots: bot_commands::BotsUi,
    /// The buttons under bots' messages (`buttons.rs`, `button_form.rs`).
    buttons: buttons::ButtonsUi,
    /// The files being saved (`media.rs`).
    media: media::MediaUi,
    /// A message being forwarded (`forward.rs`).
    forwards: forward::ForwardUi,
    /// The open media viewer (`media_viewer.rs`).
    viewer: Option<Entity<media_viewer::MediaViewer>>,
    /// The window's size in text units in this frame (`window_units`).
    window_units: (u32, u32),
    /// How thick a collapsed group's strip is in this frame, in pixels.
    strip: f32,
    /// The size `scaled` lengths are multiples of, as the window has it.
    rem: Pixels,
    /// How many pixels lie between two panels as of the last frame: the
    /// theme's gap, or a line.
    seam: f32,
    /// Where the panels are drawn in this frame, for their shadows.
    cards: shape::Cards,
    /// Each timeline panel's composer, by `PanelId`.
    composers: HashMap<u64, Entity<TextareaState>>,
    /// What each composer's Markdown colours were made from
    /// (`composer_marks.rs`).
    composer_marks: composer_marks::ComposerMarks,
    /// Each room's and thread's draft (`drafts.rs`).
    drafts: drafts::DraftsUi,
    /// The accounts and sends that do not get through (`outages.rs`).
    outages: outages::Outages,
    /// The composers' completion menu (D410).
    completion: completion::CompletionUi,
    /// `/calculate` and `/convert`.
    sums: sums::Sums,
    vim: vim::VimUi,
    /// The question before rooms are joined or left, and what `/msg`
    /// carries to a chat (`room_commands.rs`).
    room_commands: room_commands::RoomCommandsUi,
    /// The commands about people whose list is still made
    /// (`people_commands.rs`).
    people_commands: people_commands::PeopleCommandsUi,
    /// Each timeline panel's selection, reply target and pending
    /// confirmation, by `PanelId`.
    timeline_ui: HashMap<u64, TimelineUi>,
    /// How many messages, replies and the like were sent from panels
    /// (`send_as.rs`).
    sends: u64,
    /// Each timeline panel's list and each shown timeline's paging watch
    /// (`timeline_list.rs`).
    lists: timeline_list::TimelineLists,
    /// When the accounts' requests for older rows go (D332).
    page_turns: page_turns::PageTurns,
    /// The messages that replies answer, and the turns they wait for.
    quotes: quotes::QuotesUi,
    /// The thread panels and thread lists (`threads`).
    threads: threads::ThreadsUi,
    /// The members or threads at the side of the timeline panels.
    sidebars: room_sidebar::Sidebars,
    /// What had the keys before the shown tab was gone to (D964).
    came_with: Option<tab_focus::CameWith>,
    /// Logins in flight, for the idle signal.
    pending_logins: usize,
    /// The accounts the status line said were disconnected or not started
    /// because of `network.tor.required`.
    tor_told: HashSet<kyubi_matrix::storage::AcctId>,
    /// Recoveries in flight (`account_manager::Recover`), for the idle
    /// signal.
    pending_recoveries: usize,
    /// Answers to a changed identity that an account has not yet taken
    /// (`identity_notice.rs`).
    settling_identities: usize,
    /// How each account's last recovery went, by its index: `recovering`,
    /// `recovered` or `failed`, for the snapshot.
    recoveries: HashMap<usize, &'static str>,
    /// Bumped by every change to account data, for the idle signal.
    data_revision: u64,
    /// The shortcuts of this frame's bound elements (`select.rs`).
    frame_keys: select::FrameKeys,
    /// What has the keyboard focus, and whether a key put it there.
    focus_came: (Option<gpui::WeakFocusHandle>, LastInput),
    /// The feature modules' gate state for each account.
    features: FeatureState,
    /// The new-tab panels' context keys and filters (`new_tab.rs`).
    new_tabs: new_tab::NewTabs,
    /// Each space browser's state, by its context key (`space_browser.rs`).
    browsers: HashMap<u64, BrowserUi>,
    /// What is kept of each space browser that closed, by its context key
    /// (`history.rs`).
    closed_browsers: HashMap<u64, space_browser::ClosedBrowser>,
    /// The drag that is on (`drag.rs`).
    drag: drag::DragUi,
    /// The rails being arranged (D940, D941).
    rails: rails::RailsUi,
    /// The key that is down (`held_keys.rs`).
    held_keys: std::rc::Rc<std::cell::RefCell<held_keys::HeldKeys>>,
    /// The messages' text the window's selection takes in
    /// (`text_select.rs`).
    picked: text_select::Picked,
    /// The text that ends the row drawn last (`row_notes.rs`).
    text_end: row_notes::TextEnd,
    /// The emoji picker, while it is open (D411).
    emoji_picker: Option<emoji_picker::OpenPicker>,
    /// The emoji picked since the window opened, the last first.
    recent_emoji: Vec<&'static emojis::Emoji>,
    /// The skin tone of the emoji picked and completed, by its place in
    /// `emoji_table::TONES`. Like the recent ones it is in memory only.
    emoji_tone: usize,
    /// The room picker of `spaces::AddChild`, while it is open
    /// (`room_picker.rs`).
    room_picker: Option<Entity<room_picker::RoomPicker>>,
    /// The reports of freezes and crashes, while they are shown
    /// (`freeze_reports.rs`).
    freeze_reports: Option<Entity<freeze_reports::FreezeReports>>,
    /// The list of layouts, while it is open (`layout_list.rs`).
    layout_list: Option<Entity<layout_list::LayoutList>>,
    /// What had the focus when the list of layouts opened.
    layout_list_back: Option<FocusHandle>,
    /// Each account's joined rooms, for the space browser's marks
    /// (`space_edit.rs`).
    joined: space_edit::JoinedSets,
    /// The pinned-events lists of timeline panels (`pins.rs`).
    pins: pins::PinsUi,
    /// Each timeline and thread panel's open edit and deletion.
    edits: message_edit::EditsUi,
    /// Which runs of changes of the room are open (`changes.rs`, D1030).
    changes: changes::ChangesUi,
    /// The event panels (`focused.rs`, D68).
    focused: focused::FocusedUi,
    /// The preview of a room that waits for the homeserver's word
    /// (`room_preview.rs`, D730).
    preview_asked: Option<room_preview::Asked>,
    /// The members views (`members.rs`).
    members: members::MembersUi,
    /// The one row an act takes alone, whatever is ticked, by panel and key:
    /// only while a menu about it is filled or its entry runs (`tick.rs`).
    alone: Option<(u64, u64)>,
    /// The Manage views (`manage.rs`).
    manage: manage::ManageUi,
    /// The pages that set several rooms together (`several.rs`).
    several: several::SeveralUi,
    /// The search views (`search.rs`).
    search: search::SearchUi,
    /// The room info views (`room_info.rs`).
    room_info: room_info::RoomInfoUi,
    /// The topics' open cards and revealed spoilers (D950).
    topics: topic::TopicsUi,
    /// The person views (`person.rs`).
    person: person::PersonUi,
    /// The acts on people's devices (D444).
    blocks: device_blocks::DeviceBlocks,
    /// What the person views take from the profile's other accounts.
    through: shared_rooms::ThroughUi,
    /// The source panels (`source.rs`).
    source: source::SourceUi,
    /// The log panels (`log_view.rs`, D108).
    log: log_view::LogUi,
    /// The verification panels and each account's verifications
    /// (`verification.rs`).
    verification: verification::VerificationUi,
    /// Hint mode (`hints.rs`).
    hints: hints::HintUi,
    /// Key badges (`badges.rs`).
    badges: badges::BadgeUi,
    /// The wheel (`wheel.rs`).
    wheel: wheel::Wheel,
    /// The jump to a message that is being shown (`slide.rs`).
    slides: slide::Slides,
    /// The live-region announcer (`announcer.rs`).
    announcer: announcer::AnnouncerUi,
    /// The report dialogs of timeline panels (`reporting.rs`).
    reports: reporting::ReportsUi,
    /// The invite dialogs of timeline panels and the failed invites
    /// (`invites.rs`).
    invites: invites::InvitesUi,
    /// Invitations, and rooms being joined or left (`membership.rs`).
    membership: membership::MembershipUi,
    put_out: put_out::PutOutUi,
    /// What the accounts have read, for those that start later (D1249).
    read_by_others: read_together::ReadByOthers,
    own_deleted: own_deleted::OwnDeletedUi,
    /// The question before people are removed, banned or given another
    /// role (`acting.rs`).
    acting: acting::ActingUi,
    /// The question before several messages are deleted (`deleting.rs`).
    deleting: deleting::DeletingUi,
    /// The question before a request to join, and what became of the
    /// accounts' own requests (`knocking.rs`).
    knocking: knocking::KnockUi,
    /// The question before older messages are shared, and what others offer
    /// (`share_history.rs`).
    share_history: share_history::ShareHistoryUi,
    /// Which room the user went to.
    visits: visits::Visits,
    /// The requests to join that the accounts may answer (`requests.rs`).
    requests: requests::RequestsUi,
    /// The poll dialogs of timeline panels (`poll_dialog.rs`).
    poll_dialogs: poll_dialog::PollDialogs,
    /// The message being sent to several rooms (`broadcast.rs`).
    broadcasts: broadcast::Broadcasts,
    /// The message texts open for selecting by key (`text_dialog.rs`).
    text_dialogs: text_dialog::TextDialogs,
    /// The user's own words, open to be changed (`own_words.rs`).
    own_words_dialogs: own_words::OwnWordsDialogs,
    /// Spell checking in the composers (`spelling.rs`).
    spelling: spelling::Spelling,
    /// The attachment review dialogs of timeline panels
    /// (`attachment_review.rs`).
    review_dialogs: attachment_review::ReviewDialogs,
    /// The account manager panels' selections and rename dialogs
    /// (`account_manager.rs`).
    manager: account_manager::ManagerUi,
    /// The account manager panels' forms for a new account
    /// (`add_account.rs`).
    adding: add_account::AddForms,
    /// How kyubi's own Tor is said to do, for a view test.
    #[cfg(test)]
    tor_for_tests: Option<kyubi_matrix::account::tor_service::TorStatus>,
    /// The account manager panels' removal dialogs and the removal run
    /// (`removal.rs`).
    removal: removal::RemovalUi,
    /// The accounts whose connection is being changed (`reroute.rs`).
    reroutes: reroute::Reroutes,
    /// The accounts that rest, or may (`pausing.rs`).
    rests: pausing::Rests,
    /// The settings of tabs, as they are drawn (`one_place.rs`,
    /// `tab_row.rs`).
    tabs: kyubi_settings::groups::Tabs,
    /// What is open over an account's page in the account manager
    /// (`account_page.rs`).
    account_page: account_page::PageUi,
    /// The lists of VPN exits, and what is open of them (D1390).
    exits: exits::ExitsUi,
    /// Automatic read receipts and typing notices (`receipts.rs`).
    receipts: receipts::ReceiptsUi,
    /// The question before a paste as another account (`paste_check.rs`).
    pastes: paste_check::PasteUi,
    /// Each timeline panel's reader (`reading.rs`).
    readers: reading::ReadersUi,
    /// The desktop notifications this window posted (`notifier.rs`).
    notifier: notifier::Notifier,
    /// The inbox (`inbox.rs`, D430).
    inbox: inbox::InboxUi,
    landing: landing::LandingUi,
    /// The privacy dashboard (`privacy.rs`, D590).
    privacy: privacy::PrivacyUi,
    /// The background tasks of the window's profile (`tasks.rs`).
    tasks: tasks::TasksUi,
    /// The theme editor (`theme_editor.rs`, D889).
    theme_editor: theme_editor::ThemeEditorUi,
    /// The 2D profile network map (`network_map.rs`, D1070).
    network_map: network_map::NetworkMapUi,
    /// The window, which a notification's tag names.
    window: gpui::WindowId,
    /// Saving and restoring the layout (`session.rs`, D110).
    session: session::SessionUi,
    /// The accounts whose room settings the window said could not be read
    /// (`room_settings.rs`, D146).
    lost_rooms: std::collections::BTreeSet<String>,
    /// The same of accounts' own settings (D620).
    lost_accounts: std::collections::BTreeMap<String, kyubi_settings::accounts::Lost>,
    /// The plain settings the window has said were left on the disk.
    left_plain: kyubi_settings::accounts::LeftPlain,
    /// The stage that holds this workspace among the other profiles'
    /// (D240); none in a test of one alone.
    stage: Option<WeakEntity<crate::stage::Stage>>,
    /// Its profile's number, which a notification's tag names.
    profile_number: u32,
    /// Whether it is what the window shows while no profile is active.
    resting: bool,
    /// Whether it is the workspace the window shows.
    shown: bool,
    /// Whether the profile switcher is open over it.
    covered: bool,
    /// When the window was last touched.
    touched: crate::at_rest::LastTouch,
    /// The sealed settings this workspace opened as text (D622).
    edited_texts: Vec<crate::text_edit::Whose>,
    /// What was last heard of sealed settings that changed elsewhere.
    sealed_seen: SealedRead,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    /// The `classic` layout preset, loaded by the core (`layouts.rs`): the
    /// navigator in the left dock and the start panel in the centre.
    pub fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let mut this = Self::seated(Seat::alone(), window, cx);
        // It saves its layout when the window is closed by its frame or the
        // system: it is gone before kyubi quits then. The stage sees to the
        // workspaces it holds.
        let closing = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _saved = closing.update(cx, |this, cx| {
                this.see_window(window, cx);
                this.save_at_close(cx);
            });
            true
        });
        this.come_forward(window, cx);
        this.apply_capture(window, cx);
        this
    }

    /// A workspace in its `seat`, behind whatever the window shows until it
    /// comes forward.
    pub(crate) fn seated(seat: Seat, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let mut session = session::SessionUi::default();
        session.profile = seat.profile;
        session.windows = seat.windows;
        // A restored layout takes the profile its file names, through the
        // core's checked loader (`session.rs`). TODO (TODO.md, "The
        // owner's answers to Q145 and Q195 in the core and the shell"): the
        // edits here do not ask about the profile yet (LT-48).
        let own = session.profile.clone();
        let profile = session.profile_ref(
            own.as_deref()
                .unwrap_or(kyubi_core::settings::DEFAULT_PROFILE),
        );
        // The preset is well formed (`layouts_tests`); should it ever not
        // load, the window starts with the start panel alone and says so.
        let (layout, status) = match layouts::classic(profile) {
            Ok(layout) => (layout, None),
            Err(err) => (
                Layout::single(ViewKind::Start.key(), profile),
                Some(StatusLine::failed(format!(
                    "The classic layout did not load: {err:?}"
                ))),
            ),
        };
        let motions = motions::Motions::new(cx);
        let this = cx.weak_entity();
        let light = Tokens::for_look(ThemeMode::Light);
        let which_key = cx.new(|cx| WhichKey::new(light, this, window, cx));
        let appearance = cx.observe_window_appearance(window, |this: &mut Self, window, cx| {
            os_contrast::refresh(cx);
            os_window::refresh(cx);
            this.apply_appearance(window, cx);
        });
        let activation = cx.observe_window_activation(window, |this: &mut Self, window, cx| {
            os_contrast::refresh(cx);
            os_window::refresh(cx);
            if !window.is_window_active() {
                this.hide_addresses(cx);
                this.leave_room();
            }
            this.window_activity(window, cx);
            this.circuits_window(cx);
            this.see_focused_put_out(window, cx);
        });
        // What had the keys is gone, such as a panel that a press still
        // reached as its account was removed (B626).
        // GPUI says so while it draws, when nothing can ask for the frame
        // that shows where the keys are now.
        cx.on_focus_lost(window, |_: &mut Self, window, cx| {
            cx.defer_in(window, |this, window, cx| {
                // Something may hold the handle for a moment longer.
                if window.focused(cx).is_none_or(|at| !at.is_rendered(window)) {
                    this.sync_focus(window, cx);
                }
            });
        })
        .detach();
        // What had the keys is gone, such as a panel that a press still
        // reached as its account was removed (B626).
        // GPUI says so while it draws, when nothing can ask for the frame
        // that shows where the keys are now.
        cx.on_focus_lost(window, |_: &mut Self, window, cx| {
            cx.defer_in(window, |this, window, cx| {
                if window.focused(cx).is_none() {
                    this.sync_focus(window, cx);
                }
            });
        })
        .detach();
        let contrast = cx.observe_global_in::<SystemContrast>(window, Self::apply_appearance);
        let looks = cx.observe_global_in::<os_window::Asked>(window, Self::apply_appearance);
        let fonts = cx.observe_global_in::<AssetsLooked>(window, Self::apply_appearance);
        // The desktop says anew where a window's buttons stand.
        let buttons = cx.observe_button_layout_changed(window, |_, _, cx| cx.notify());
        let dnd_end = notifier::observe_dnd_end(cx);
        let tor = require_tor::observe(cx);
        let held_keys = std::rc::Rc::default();
        let keystrokes = held_keys::listen(&held_keys, window, cx);
        let id = window.window_handle().window_id();
        let counted = cx.observe_keystrokes(move |this: &mut Self, event, window, cx| {
            if window.window_handle().window_id() == id {
                this.visits.act(true);
                this.count_ends(event, window, cx);
            }
        });
        // The layout is saved when kyubi quits, as at every edit (D110).
        let quit = cx.on_app_quit(|this: &mut Self, cx| this.save_at_quit(cx));
        // The window's size, place and state are saved as the layout is
        // (D121): a move, a resize, a maximize or a restore schedules a
        // save, which reads them once they have settled.
        let moved = cx.observe_window_bounds(window, |this: &mut Self, _, cx| {
            this.window_bounds_changed(cx);
        });
        let settings = cx.observe_global::<SettingsGlobal>(|this: &mut Self, cx| {
            if !this.editors.is_empty() {
                // A program may have been added by its path.
                this.look_for_browsers(false, cx);
            }
            this.say_lost(cx);
            this.report_rooms(cx);
            this.own_settings_changed(cx);
            this.privacy_settings_changed(cx);
            this.look_at_uses(cx);
            this.tabs_changed(cx);
            this.spelling_settings_changed();
            this.task_limits_changed(cx);
        });
        let keymap = cx.observe_global::<crate::keymap::user::UserKeymap>(Self::keymap_read);
        let files = cx.observe_global_in::<crate::live_files::FilesRead>(window, Self::files_read);
        let themes = cx.observe_global_in::<ThemesRead>(window, Self::themes_read);
        let sealed = cx.observe_global_in::<SealedRead>(window, Self::sealed_read);
        let gone = cx.on_release(Self::end_texts);
        let mut this = Self {
            layout,
            focus_handles: HashMap::new(),
            list_keys: None,
            frames: 0,
            link_tips: link_tips::LinkTips::default(),
            head_baseline: head_line::HeadBaseline::default(),
            sender_margin: head_line::SenderMargin::default(),
            mode: ThemeMode::Light,
            tokens: Tokens::for_look(ThemeMode::Light),
            identity_colours: kyubi_settings::groups::IdentityColours::default(),
            theme_faults: Vec::new(),
            focus_mark: kyubi_settings::groups::FocusMark::default(),
            controls: window_buttons::Asked::default(),
            app_named: true,
            merges_header: false,
            merged: None,
            unread_counts: kyubi_settings::groups::UnreadCounts::default(),
            page_width: crate::theme::PageWidth::default(),
            picture_size: previews::MOST,
            without_colour: false,
            direct_counts: kyubi_settings::groups::DirectCounts::default(),
            behind: crate::theme::behind::BehindWindow::default(),
            brought_fonts: Vec::new(),
            zoom: kyubi_settings::groups::Zoom::default(),
            drawn_size: 100,
            status,
            notice: None,
            capture_said: None,
            plain_copy: false,
            plain_paste: false,
            edge_press: std::rc::Rc::default(),
            message_clock: status_bar::MessageClock::default(),
            status_bar: kyubi_settings::groups::StatusBar::default(),
            revision: 0,
            palette: None,
            recent: Recent::default(),
            palette_back: None,
            menu: None,
            quiet: quiet::QuietUi::default(),
            links: link_panel::LinkUi::default(),
            which_key,
            accounts: Vec::new(),
            timeline_contexts: HashMap::new(),
            settings_contexts: HashMap::new(),
            next_context: FIRST_INTERNED_CONTEXT,
            editors: HashMap::new(),
            settings_folds: settings_editor::Folds::default(),
            nav: NavState {
                account: 0,
                tab: Tab::Outside,
                selection: 0,
            },
            navigator: navigator::NavUi::default(),
            avatars: avatars::AvatarsUi::new(cx),
            previews: previews::PreviewsUi::new(std::rc::Rc::clone(&motions), cx),
            motions,
            texts: texts::TextsUi::new(cx),
            arrived: arrived::Arrived::default(),
            file_facts: file_facts::FileFactsUi::new(cx),
            packs: custom_emoji::PacksUi::new(cx),
            bots: bot_commands::BotsUi::default(),
            buttons: buttons::ButtonsUi::default(),
            media: media::MediaUi::default(),
            forwards: forward::ForwardUi::default(),
            viewer: None,
            window_units: window_units(window),
            strip: 0.,
            rem: gpui::px(16.),
            seam: 1.,
            cards: shape::Cards::default(),
            composers: HashMap::new(),
            composer_marks: composer_marks::ComposerMarks::default(),
            drafts: drafts::DraftsUi::default(),
            outages: outages::Outages::default(),
            completion: completion::CompletionUi::default(),
            sums: sums::Sums::default(),
            vim: vim::VimUi::default(),
            room_commands: room_commands::RoomCommandsUi::default(),
            people_commands: people_commands::PeopleCommandsUi::default(),
            timeline_ui: HashMap::new(),
            sends: 0,
            lists: timeline_list::TimelineLists::default(),
            page_turns: page_turns::PageTurns::new(cx.background_executor().now()),
            quotes: quotes::QuotesUi::default(),
            threads: threads::ThreadsUi::default(),
            sidebars: room_sidebar::Sidebars::default(),
            came_with: None,
            pending_logins: 0,
            tor_told: HashSet::new(),
            pending_recoveries: 0,
            settling_identities: 0,
            recoveries: HashMap::new(),
            data_revision: 0,
            frame_keys: select::FrameKeys::default(),
            focus_came: (None, LastInput::Pointer),
            features: FeatureState::default(),
            new_tabs: new_tab::NewTabs::default(),
            browsers: HashMap::new(),
            closed_browsers: HashMap::new(),
            drag: drag::DragUi::default(),
            rails: rails::RailsUi::default(),
            held_keys,
            picked: text_select::Picked::default(),
            text_end: row_notes::TextEnd::default(),
            emoji_picker: None,
            recent_emoji: Vec::new(),
            emoji_tone: 0,
            room_picker: None,
            freeze_reports: None,
            layout_list: None,
            layout_list_back: None,
            joined: space_edit::JoinedSets::default(),
            pins: pins::PinsUi::default(),
            edits: message_edit::EditsUi::default(),
            changes: changes::ChangesUi::default(),
            focused: focused::FocusedUi::default(),
            preview_asked: None,
            members: members::MembersUi::default(),
            alone: None,
            manage: manage::ManageUi::default(),
            several: several::SeveralUi::default(),
            search: search::SearchUi::default(),
            room_info: room_info::RoomInfoUi::default(),
            topics: topic::TopicsUi::default(),
            person: person::PersonUi::default(),
            blocks: device_blocks::DeviceBlocks::default(),
            through: shared_rooms::ThroughUi::default(),
            source: source::SourceUi::default(),
            log: log_view::LogUi::default(),
            verification: verification::VerificationUi::default(),
            hints: hints::HintUi::default(),
            badges: badges::BadgeUi::default(),
            wheel: wheel::Wheel::default(),
            slides: slide::Slides::default(),
            announcer: announcer::AnnouncerUi::default(),
            reports: reporting::ReportsUi::default(),
            invites: invites::InvitesUi::default(),
            membership: membership::MembershipUi::default(),
            put_out: put_out::PutOutUi::default(),
            read_by_others: read_together::ReadByOthers::default(),
            own_deleted: own_deleted::OwnDeletedUi::default(),
            acting: acting::ActingUi::default(),
            deleting: deleting::DeletingUi::default(),
            knocking: knocking::KnockUi::default(),
            share_history: share_history::ShareHistoryUi::default(),
            visits: visits::Visits::default(),
            requests: requests::RequestsUi::default(),
            poll_dialogs: poll_dialog::PollDialogs::default(),
            broadcasts: broadcast::Broadcasts::default(),
            text_dialogs: text_dialog::TextDialogs::default(),
            own_words_dialogs: own_words::OwnWordsDialogs::default(),
            spelling: spelling::Spelling::default(),
            review_dialogs: attachment_review::ReviewDialogs::default(),
            manager: account_manager::ManagerUi::default(),
            adding: add_account::AddForms::default(),
            #[cfg(test)]
            tor_for_tests: None,
            removal: removal::RemovalUi::default(),
            reroutes: reroute::Reroutes::default(),
            rests: pausing::Rests::default(),
            tabs: kyubi_settings::groups::Tabs::default(),
            account_page: account_page::PageUi::default(),
            exits: exits::ExitsUi::default(),
            pastes: paste_check::PasteUi::default(),
            receipts: receipts::ReceiptsUi::default(),
            readers: reading::ReadersUi::default(),
            notifier: notifier::Notifier::default(),
            inbox: inbox::InboxUi::default(),
            landing: landing::LandingUi::default(),
            privacy: privacy::PrivacyUi::new(cx),
            tasks: tasks::TasksUi::new(cx.background_executor().now()),
            theme_editor: theme_editor::ThemeEditorUi::default(),
            network_map: network_map::NetworkMapUi::default(),
            window: window.window_handle().window_id(),
            session,
            lost_rooms: std::collections::BTreeSet::new(),
            lost_accounts: std::collections::BTreeMap::new(),
            left_plain: kyubi_settings::accounts::LeftPlain::default(),
            stage: seat.stage,
            profile_number: seat.number,
            resting: seat.resting,
            shown: false,
            covered: false,
            touched: seat.touched,
            edited_texts: Vec::new(),
            sealed_seen: cx.try_global::<SealedRead>().copied().unwrap_or_default(),
            _subscriptions: vec![
                appearance, activation, contrast, looks, fonts, buttons, dnd_end, tor, keystrokes,
                counted, quit, moved, settings, keymap, files, themes, sealed, gone,
            ],
        };
        this.listen_for_badges(window, cx);
        this.say_unread_settings(cx);
        this.say_lost(cx);
        this.tabs_changed(cx);
        this.task_limits_changed(cx);
        this.say_keymap_problems(cx);
        this
    }

    /// The window's profile (D37), whose settings the window reads: the
    /// default until the window switches to another (D118).
    pub(super) fn window_profile(&self) -> &str {
        self.session
            .profile
            .as_deref()
            .unwrap_or(kyubi_core::settings::DEFAULT_PROFILE)
    }

    /// Says so when a settings file, or a part of one, could not be read:
    /// its safest values are in force until it is repaired (D147), which may
    /// keep accounts from connecting. No file is named, since an account's
    /// is only known by its `acct-id`; the settings editor's rows say more.
    fn say_unread_settings(&mut self, cx: &Context<'_, Self>) {
        let lost = cx.try_global::<SettingsGlobal>().is_some_and(|settings| {
            settings
                .0
                .unread_files()
                .any(|id| !matches!(id, kyubi_settings::store::FileId::Rooms(_)))
        });
        if lost {
            // What the screen-capture setting has to say joins it
            // (`apply_capture`).
            self.notice = Some(StatusLine::failed(UNREAD_SETTINGS));
        }
    }

    /// What reading `privacy.screen_capture.exclude` for the window's profile
    /// gives. A value that only stands in for one that could not be read is a
    /// failed read (D147).
    fn capture_read(&self, cx: &gpui::App) -> CaptureRead {
        let read = cx.try_global::<SettingsGlobal>().map(|settings| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: self.window_profile(),
                })
                .and_then(|stack| {
                    let group = stack.group::<kyubi_settings::groups::ScreenCapture>()?;
                    let lost = stack.inspect(CAPTURE_SETTING)?.stands_in();
                    Ok((group.exclude, lost))
                })
        });
        match read {
            Some(Ok((exclude, false))) => CaptureRead::Value(exclude),
            Some(Ok((_, true)) | Err(_)) => CaptureRead::Failed,
            None => CaptureRead::Absent {
                default: kyubi_settings::groups::ScreenCapture::default().exclude,
            },
        }
    }

    /// Whether the window is hidden from pictures of the screen (D42).
    fn hides_from_capture(&self, cx: &gpui::App) -> bool {
        kyubi_core::capture::capture_exclusion(self.capture_read(cx))
    }

    /// The experiments that are on for the window's profile.
    fn labs(&self, cx: &gpui::App) -> kyubi_settings::groups::Labs {
        cx.try_global::<SettingsGlobal>()
            .and_then(|settings| {
                let window = kyubi_settings::store::Context::Window {
                    profile: self.window_profile(),
                };
                settings.0.stack(&window).ok()?.group().ok()
            })
            .unwrap_or_default()
    }

    /// Applies `privacy.screen_capture.exclude` for the window's profile
    /// (D42): the core decides from what the read gave (SC-1 to SC-3: a
    /// failed read keeps the window hidden), `capture::apply` carries it
    /// out, and the status line says what the core answers (SC-5 to SC-7).
    /// The window's capture is that of the workspace it shows, so one behind
    /// another changes nothing (D240).
    pub(crate) fn apply_capture(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        if !self.shown {
            return;
        }
        let read = self.capture_read(cx);
        let hide = kyubi_core::capture::capture_exclusion(read);
        let call = match capture::apply(window, hide) {
            Ok(Capture::Excluded) => capture::CaptureCall::Excluded,
            Ok(Capture::Shown) => capture::CaptureCall::Shown,
            Ok(Capture::Unsupported) => capture::CaptureCall::Unsupported,
            // GPUI's test window has no Win32 handle, so on Windows every
            // window of a view test would open with a failure.
            Err(capture::CaptureError::NoHandle) if cfg!(test) => capture::CaptureCall::Unsupported,
            Err(_) => capture::CaptureCall::Failed { hide },
        };
        self.say_capture(read, call, cx);
    }

    /// The workspace leaves the window. Its status line goes with it, so a
    /// first-hidden notice that still stands there is owed to the next one
    /// (B471): the notice speaks of the window.
    fn hand_back_first_hidden(&mut self, cx: &mut Context<'_, Self>) {
        let Some(said) = self.capture_said.take_if(|said| said.first) else {
            return;
        };
        let line = self.notice.as_ref();
        if line.is_some_and(|line| line.serial().is(said.line)) {
            self.notice = said.beside;
            cx.set_global(FirstHiddenShown(false));
        }
    }

    /// Says in the status line what the core answers for `read` and `call`,
    /// in place of what it answered before: what failed in front of the
    /// notice that stands, and the first-hidden notice, which is long, behind
    /// it, since the line is cut at the window's width.
    fn say_capture(
        &mut self,
        read: CaptureRead,
        call: capture::CaptureCall,
        cx: &mut Context<'_, Self>,
    ) {
        let shown = cx.default_global::<FirstHiddenShown>();
        let said = kyubi_core::capture::capture_notices(read, call, shown.0);
        shown.0 = said.first_hidden_shown;
        let first = said.window == Some(capture::WindowNotice::FirstHidden);
        let failed = capture::failures(said).join(". ");
        let before = self.capture_said.take();
        // The notice of the last call, if it is still in the line.
        let stands = before.filter(|before| {
            let line = self.notice.as_ref();
            line.is_some_and(|line| line.serial().is(before.line))
        });
        if failed.is_empty() && !first {
            if let Some(before) = stands {
                // Nothing takes back the first-hidden notice but what takes
                // any notice, while the window is hidden.
                if before.first && call == capture::CaptureCall::Excluded {
                    self.capture_said = Some(before);
                } else {
                    self.notice = before.beside;
                }
            }
            cx.notify();
            return;
        }
        if let Some(before) = stands {
            if !first && before.failed == failed {
                self.capture_said = Some(before);
                return;
            }
            self.notice = before.beside;
        }
        let beside = self.notice.take();
        let mut line = failed.clone();
        if let Some(beside) = &beside {
            if !line.is_empty() {
                line.push_str(". ");
            }
            line.push_str(beside);
        }
        if first {
            if !line.is_empty() {
                line.push(' ');
            }
            line.push_str(capture::NOTICE);
        }
        let line = if failed.is_empty() {
            beside.as_ref().map_or_else(
                || StatusLine::from(line.clone()),
                |beside| beside.with_text(line.clone()),
            )
        } else {
            StatusLine::failed(line)
        };
        self.capture_said = Some(CaptureSaid {
            line: line.serial(),
            failed,
            first,
            beside,
        });
        self.notice = Some(line);
        cx.notify();
    }

    /// Asks the core which theme to use (`Look::wanted`) and applies it.
    /// Without a settings store, or where the setting cannot be
    /// read, the window follows the system, the setting's default. Reads
    /// the identity colours' switches, the focused panel's border and the
    /// status bar's parts too (D116, D117, D420), each its default where it
    /// cannot be read. All of them are the window's profile's (D145). The
    /// components' theme, the emoji face and the icons' thickness are one per
    /// process, so of two windows the last one to apply its own wins
    /// ([Q424](../../../docs/open-questions.md)).
    ///
    /// A workspace behind another takes them when it comes forward (D240).
    fn apply_appearance(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.shown {
            return;
        }
        let (wanted, mut shape_faults) = {
            let draft = &self.theme_editor.draft;
            Wanted::with_theme(self.window_profile(), draft, cx)
        };
        self.identity_colours = wanted.identity_colours.clone();
        let stack = cx.try_global::<SettingsGlobal>().and_then(|settings| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: self.window_profile(),
                })
                .ok()
        });
        let stack = stack.as_ref();
        self.status_bar = stack
            .and_then(|stack| stack.group().ok())
            .unwrap_or_default();
        let media: kyubi_settings::groups::MessageMedia = stack
            .and_then(|stack| stack.group().ok())
            .unwrap_or_default();
        let pictures = f32::from(u16::try_from(media.picture_size.get()).unwrap_or(u16::MAX));
        let resized = (self.picture_size - pictures).abs() > f32::EPSILON;
        self.picture_size = pictures;
        self.focus_mark = wanted.panels.focus_mark;
        let top = &wanted.window;
        self.controls = (top.controls_style, top.controls_placement);
        self.app_named = top.show_app_name;
        self.merges_header = top.header_merge == kyubi_settings::groups::HeaderMerge::Unified;
        crate::ask_frame(top.frame, window);
        window_buttons::settle_lights(self.controls, window);
        self.unread_counts = wanted.appearance.unread_counts;
        if self.direct_counts != wanted.appearance.direct_counts {
            self.direct_counts = wanted.appearance.direct_counts;
            self.inbox.rooms_changed();
        }
        self.page_width = crate::theme::PageWidth(wanted.panels.page_width.get());
        crate::emoji::set_style(wanted.icons.emoji);
        crate::assets::set_icon_stroke(wanted.icons.stroke);
        self.zoom = wanted.size.zoom;
        self.without_colour = wanted.tells_without_colour(cx);
        wanted.tell_gpui(cx);
        let size = wanted.drawn_size(cx);
        let fonts = wanted.draw_fonts(cx);
        let mut missing = fonts.faults;
        self.brought_fonts = fonts.brought;
        crate::theme::brought::start(fonts.work, cx);
        let look = crate::theme::Look::wanted(&wanted.appearance, window, cx);
        let reshaped = wanted.draw_shape() || fonts.changed;
        let ground = wanted.colour(look, Token::Background, cx);
        let less = os_window::now(cx).transparency;
        let may_show = wanted.transparency(less, false).picture
            && (!look.high_contrast || wanted.window.in_high_contrast);
        let picture = may_show.then_some((&wanted.window, ground.into()));
        self.behind
            .ask(picture, Self::behind, Self::apply_appearance, window, cx);
        let (look, tokens, mut faults) =
            wanted.colours(self.theme_editor.moving, self.behind.shades(), window, cx);
        faults.append(&mut shape_faults);
        faults.append(&mut missing);
        faults.extend(self.behind.why_not().map(|why| {
            crate::theme::library::Fault(format!("The picture behind the window: {why}"))
        }));
        let faults = crate::theme::library::each_once(faults);
        self.mode = look.mode;
        // Windows forgets the dark or light form when the system's changes.
        if tokens.made.is_through() || self.tokens.made.is_through() {
            tokens.made.draw(window, look.mode == ThemeMode::Dark);
        }
        self.tokens = tokens;
        self.previews
            .colour(drawings::palette(&self.tokens, self.mode));
        self.tell_theme_faults(faults);
        self.which_key
            .update(cx, |keys, cx| keys.draw_in(self.tokens.clone(), cx));
        self.apply_which_key_delay(cx);
        if self.drawn_size != size || reshaped || resized {
            self.drawn_size = size;
            // The lists keep each row's height, and every height changed.
            self.lists.remeasure();
            self.threads.remeasure();
            self.focused.remeasure();
            if let Some(picker) = &self.emoji_picker {
                picker.remeasure(cx);
            }
            self.search.remeasure();
            for editor in self.editors.values() {
                editor.remeasure();
            }
        }
        crate::theme::apply_to_components(&self.tokens, look.mode, size, window, cx);
        cx.notify();
    }

    /// Tells the overlay of the pending keys `controls.keyboard.which_key_delay` of
    /// the window's profile, its default where it cannot be read.
    fn apply_which_key_delay(&self, cx: &mut Context<'_, Self>) {
        let delay = cx
            .try_global::<SettingsGlobal>()
            .and_then(|settings| {
                settings
                    .0
                    .stack(&kyubi_settings::store::Context::Window {
                        profile: self.window_profile(),
                    })
                    .and_then(|stack| stack.group::<kyubi_settings::groups::Keyboard>())
                    .ok()
            })
            .unwrap_or_default()
            .which_key_delay;
        self.which_key.update(cx, |keys, _| keys.wait_for(delay));
    }

    /// The core's layout, for the automation endpoint and tests.
    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The resolved theme mode.
    pub fn theme_mode(&self) -> ThemeMode {
        self.mode
    }

    /// How many edits have succeeded.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// How many frames the workspace has drawn, which the automation
    /// endpoint reports with every answer.
    pub fn frames(&self) -> u64 {
        self.frames
    }

    /// The focus handle of a drawn panel, by its raw `PanelId`, for the
    /// automation endpoint's `do --panel`.
    pub fn panel_focus_handle(&self, panel: u64) -> Option<FocusHandle> {
        self.focus_handles.get(&panel).cloned()
    }

    /// The handles of the accounts in this window, in order: for the
    /// platform's wake reports, which every account gets (D107).
    pub fn account_handles(&self) -> Vec<Arc<dyn kyubi_matrix::account::actor::AccountHandle>> {
        self.accounts
            .iter()
            .map(|a| Arc::clone(&a.handle))
            .collect()
    }

    /// The homeservers of the accounts in this window, as they were
    /// entered, for the automation endpoint's fixture-session check. An
    /// account removed since the window opened counts too, since the log
    /// still holds its records.
    pub fn account_homeservers(&self) -> Vec<String> {
        self.accounts.iter().map(|a| a.homeserver.clone()).collect()
    }

    /// The idle signal's inputs: how many operations the UI waits on are in
    /// flight (logins here, but for one that waits for the user in the
    /// browser, and each actor's sends and timeline opens), and
    /// the data revision, which every account event bumps.
    pub fn busy_and_data_revision(&self) -> (usize, u64) {
        let busy = self.pending_logins.saturating_sub(self.adding.waiting())
            + self.pending_recoveries
            + self.spelling.busy()
            + self.verification.pending()
            + self.settling_identities
            + self.members.pending()
            + self.invites.pending()
            + self.membership.pending()
            + self.put_out.pending()
            + self.room_commands.pending()
            + self.people_commands.pending()
            + self.acting.pending()
            + self.deleting.pending()
            + self.knocking.pending()
            + self.share_history.pending()
            + self.manage.pending()
            + self.several.pending()
            + self.manager.pending
            + self.broadcast_busy()
            + self.removal.pending
            + self.reroutes.pending()
            + self.rests.pending()
            + self.account_page.waiting()
            + self.exits.pending()
            + self.accounts.iter().map(|a| a.handle.busy()).sum::<usize>();
        // Of a command that the user paused nothing is awaited.
        let busy = busy.saturating_sub(self.tasks.held());
        (busy, self.data_revision)
    }

    /// `account_manager::Recover`: has the account's actor, and no other
    /// (D11), recover its device with the key, and keeps how it went for
    /// the snapshot. Nothing of the key is kept here.
    fn recover(&mut self, recover: &accounts::Recover, cx: &mut Context<'_, Self>) {
        let index = recover.account.checked_sub(1);
        let Some((index, model)) = index.and_then(|i| Some((i, self.accounts.get(i)?))) else {
            self.status = Some("Refused: no such account".into());
            cx.notify();
            return;
        };
        let (done, answer) = kyubi_matrix::account::crypto::reply();
        let command = Command::Recover {
            key: kyubi_matrix::account::crypto::secret_key(recover.key.clone()),
            done,
        };
        if model.handle.command(command).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.recoveries.insert(index, "recovering");
        let task = self.watch_work(Some(index), tasks::watched::Own::Keys, "", cx);
        self.pending_recoveries += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.pending_recoveries = this.pending_recoveries.saturating_sub(1);
                let ended = match outcome {
                    Ok(Ok(())) => Ok(()),
                    Ok(Err(why)) => Err(why.to_string()),
                    Err(_gone) => Err("the account is not connected".to_owned()),
                };
                let word = if ended.is_ok() { "recovered" } else { "failed" };
                this.recoveries.insert(index, word);
                match &ended {
                    Ok(()) => this.notice = Some("Recovered: this device is verified".into()),
                    Err(why) => {
                        this.status = Some(StatusLine::failed(format!("Recovery failed: {why}")));
                    }
                }
                this.watched_ended(task, ended, cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// `account_manager::AddPassword`: a password login of a `direct`
    /// account of this window's profile, with no form to tell.
    fn log_in_with_password(
        &mut self,
        login: &accounts::AddPassword,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let login = PasswordLogin {
            homeserver: login.homeserver.clone(),
            user: login.user.clone(),
            password: login.password.clone(),
            profile: self.window_profile().to_owned(),
        };
        // Nobody holds the login: it goes on to its end.
        let _runs = self.log_in(login.into(), None, window, cx);
    }

    /// Lists the profile's accounts once, when the profile was activated
    /// (D134) and this workspace made for it: `listing` is the account
    /// manager's, which restores them (accounts-and-crypto.md, Restoring at
    /// startup) in the registry's `order`, so an account keeps its place on
    /// the rail and its `acct:<n>` from one start to the next while none is
    /// removed. The accounts are listed from the registry before any of
    /// their keys is read, and the window's saved layout is restored in
    /// that turn (D110), so a secret store that waits (a locked keyring)
    /// never lets the user edit a layout the restore then replaces. Each
    /// account's state and user ID follow once its keys were read; each
    /// account's actor starts after its own delay, and its handle takes
    /// commands from the start. The listing counts as a login in flight
    /// until the keys were read. `read` is the windows' saved layouts as a
    /// start read them before the window opened (D121), or as the stage
    /// holds them since.
    pub(crate) fn restore_accounts(
        &mut self,
        listing: kyubi_matrix::account::manager::Listing,
        read: kyubi_matrix::account::manager::WindowsRead,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(manager) = cx.try_global::<AccountsGlobal>().map(|g| Arc::clone(&g.0)) {
            self.watch_tor(&manager, cx);
        }
        self.take_listing(listing, Some(read), cx);
    }

    /// Lists the accounts of `listing` after those there are. With `read`,
    /// the saved layout is restored in the turn they are listed; without it,
    /// the layout stays as it is.
    pub(crate) fn take_listing(
        &mut self,
        listing: kyubi_matrix::account::manager::Listing,
        read: Option<kyubi_matrix::account::manager::WindowsRead>,
        cx: &mut Context<'_, Self>,
    ) {
        let window = self.window;
        self.pending_logins += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            // No answer is no listing, not an empty registry: nothing of
            // the saved layout is restored or saved in this run.
            let rows = listing.rows.await.ok();
            let listed = rows.is_some();
            let layout = read.map(|read| listed.then_some(read));
            let drained = this.update(cx, |this, cx| {
                this.data_revision += 1;
                cx.notify();
                rows.unwrap_or_default()
                    .into_iter()
                    .map(|row| {
                        let (acct, held) = (row.acct, row.held);
                        let (enabled, unsaved) = (row.enabled, row.unsaved);
                        let index = this.account_started(
                            AccountStart {
                                acct: row.acct,
                                user_id: None,
                                handle: Arc::new(row.handle),
                                added: row.added,
                                profile: row.profile,
                                homeserver: row.homeserver,
                                network: row.network,
                                state: row.state,
                            },
                            cx,
                        );
                        if held {
                            this.reroutes.hold(index);
                        }
                        this.rests.listed(index, enabled, unsaved);
                        (index, acct, row.events)
                    })
                    .collect::<Vec<_>>()
            });
            let Ok(drained) = drained else {
                return;
            };
            // The accounts are known: the saved layout can name them, and
            // is restored before anything else runs on this thread (D110).
            if let Some(read) = layout {
                let _restored = session::in_window(&this, window, cx, |this, window, cx| {
                    this.layout_read(read, window, cx)
                });
            }
            // The one browsed may have moved away or been removed.
            let _browsed = this.update(cx, |this, cx| {
                let gone = |i: usize| this.accounts.get(i).is_some_and(|a| a.removed);
                if gone(this.nav.account)
                    && let Some(&first) = this.live_accounts().first()
                {
                    this.browse_account(first, cx);
                }
            });
            let mut places = Vec::with_capacity(drained.len());
            for (index, acct, events) in drained {
                places.push((index, acct));
                let this = this.clone();
                cx.spawn(async move |cx| {
                    drain_events(&this, cx, index, events).await;
                })
                .detach();
            }
            // What reading the keys gave: each account's user ID, for the
            // window to draw (its state comes as its first event).
            let keys = if listed {
                listing.read.await.unwrap_or_default()
            } else {
                Vec::new()
            };
            let _read = this.update(cx, |this, cx| {
                this.pending_logins = this.pending_logins.saturating_sub(1);
                for read in keys {
                    let at = places
                        .iter()
                        .find(|(_, acct)| *acct == read.acct)
                        .map(|(index, _)| *index);
                    if let Some(model) = at.and_then(|at| this.accounts.get_mut(at)) {
                        model.user_id = read.user_id;
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Mirrors an account whose actor runs or will: registers it with the
    /// settings store under its own profile and policy (D37), lists it,
    /// reads its marker and tells the feature modules. Answers its index.
    fn account_started(&mut self, start: AccountStart, cx: &mut Context<'_, Self>) -> usize {
        if cx.has_global::<SettingsGlobal>() {
            cx.update_global::<SettingsGlobal, _>(|g, _| {
                g.0.set_account(
                    &start.acct.to_string(),
                    kyubi_settings::store::AccountInfo {
                        profile: start.profile.clone(),
                        network: start.network.kind(),
                    },
                );
            });
        }
        let policy = start.network.kind();
        self.accounts.push(AccountModel {
            removed: false,
            policy,
            acct: start.acct,
            handle: start.handle,
            order: start.added.order,
            label: start.added.label,
            user_id: start.user_id,
            profile: start.profile,
            // No tag until the store is read just below.
            marker: Marker::default(),
            navigator: kyubi_settings::groups::Navigator::default(),
            space_orders: HashMap::new(),
            levels: HashMap::new(),
            ordinary_everyone: HashSet::new(),
            muted_by_level: false,
            silenced: HashSet::new(),
            heard: HeardNotes::default(),
            homeserver: start.homeserver,
            state: start.state,
            rooms: eyeball_im::Vector::new(),
            timelines: HashMap::new(),
            typing: HashMap::new(),
            most_used: Vec::new(),
            redact_rights: HashMap::new(),
            held: HashMap::new(),
            identities: HashMap::new(),
            spaces: eyeball_im::Vector::new(),
            space_children: Vec::new(),
            told: Told::default(),
            own_profile: None,
            gone: Vec::new(),
            strip: eyeball_im::Vector::new(),
            space_moves: 0,
            outside_spaces: Vec::new(),
            tab_rooms: eyeball_im::Vector::new(),
            out: Vec::new(),
            deleted: Vec::new(),
            tab_rooms_for: None,
        });
        self.refresh_markers(cx);
        self.say_lost(cx);
        self.notifier.muted = self.notifications_off(cx);
        let index = self.accounts.len() - 1;
        if let Some(model) = self.accounts.get(index) {
            // The order each space's rooms are listed in (D450), known
            // before a space is shown.
            let _sent = model.handle.command(Command::WatchSpaceSetting {
                key: nav_style::SORT.to_owned(),
            });
            self.features
                .account_added(index, &model.handle, policy, cx);
        }
        // An open search of all accounts looks through this one too.
        self.searches_again(index, cx);
        self.network_map_account_added(index, cx);
        self.catch_up_with_others(index);
        index
    }

    /// Browses account `index` (from 0) on the rail: its pinned tab first,
    /// with the first room selected. Only that account's actor is asked.
    fn browse_account(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(model) = self.accounts.get(index).filter(|m| !m.removed) else {
            self.status = Some("Refused: no account at that place on the rail".into());
            cx.notify();
            return;
        };
        let _sent = model
            .handle
            .command(Command::BrowseTab { tab: Tab::Outside });
        self.nav = NavState {
            account: index,
            tab: Tab::Outside,
            selection: 0,
        };
        self.drop_create_join();
        self.status = None;
        self.data_revision += 1;
        // The account browsed is saved with the window (D118).
        self.open_state_changed(cx);
        self.follow_focus(cx);
        cx.notify();
    }

    /// Moves along the rail by one account, where the core says (NV-2).
    /// The rail lists the accounts that are not removed.
    fn step_account(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let live = self.live_accounts();
        let at = live.iter().position(|&i| i == self.nav.account);
        if let Some(&next) = move_in(at, live.len(), step).and_then(|place| live.get(place)) {
            self.browse_account(next, cx);
        }
    }

    /// Evaluates every account's feature-module gate again after a
    /// settings write: a flag may have changed (features-and-mscs.md, When
    /// the gate is re-evaluated).
    fn refresh_features(&mut self, cx: &mut Context<'_, Self>) {
        let accounts: Vec<_> = self
            .accounts
            .iter()
            .map(|a| (a.acct.to_string(), Arc::clone(&a.handle), a.state))
            .collect();
        self.features.settings_changed(&accounts, cx);
        for account in self.features.take_moved() {
            self.timelines_changed(account, cx);
        }
        for model in self.accounts.iter().filter(|m| !m.removed) {
            // It may be set to count no reactions now (D516). A stopped one
            // looks when it starts.
            let _stopped = model.handle.command(Command::LookAtReactionUses);
        }
        // A setting may change what the rows show
        // (`messages.timeline.unsupported_events`).
        for index in 0..self.accounts.len() {
            self.rows_shown_changed(index, cx);
        }
    }

    /// Reads each account's marker tag through the settings store, after an
    /// account starts or is removed and after every settings write. The
    /// marker has no colour of its own: it takes the account's identity
    /// colour or none (D140). A marker that cannot be read keeps its last
    /// look, and the status line says so: a failed read is never replaced
    /// by a default.
    pub(crate) fn refresh_markers(&mut self, cx: &mut Context<'_, Self>) {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return;
        };
        let mut failed = false;
        let mut list_failed = false;
        // A removed account's slot keeps its last look; the settings store
        // has forgotten it, so its context resolves nothing.
        for account in self.accounts.iter_mut().filter(|a| !a.removed) {
            let acct = account.acct.to_string();
            let read = settings
                .0
                .stack(&kyubi_settings::store::Context::Account {
                    account: &acct,
                    place: kyubi_settings::store::Place::Account,
                })
                .and_then(|stack| {
                    Ok((
                        stack.group::<kyubi_settings::groups::AccountNames>()?,
                        stack.group::<kyubi_settings::groups::Navigator>(),
                    ))
                });
            match read {
                Ok((names, list)) => {
                    account.marker = Marker::new(&names);
                    // How the navigator lists the account's rooms (D175); it
                    // keeps its last look too.
                    match list {
                        Ok(list) => account.navigator = list,
                        Err(_) => list_failed = true,
                    }
                }
                Err(_) => failed = true,
            }
        }
        self.search.asks = search_history::undecided(&self.accounts, &settings.0);
        if failed {
            self.status = Some(StatusLine::failed(
                "An account marker could not be read from the settings",
            ));
        } else if list_failed {
            self.status = Some(StatusLine::failed(
                "The navigator's order and rows could not be read from the settings",
            ));
        }
        // What reading `security.key_pool.enabled` gave for each profile with an
        // account here goes to the key pool (D46), which asks the core's
        // `pool_enabled` (KS-34); turning it off drops the pooled results
        // at once. Every profile's read goes in one call, so that the
        // accounts one change of the settings opens read their own clients
        // one at a time on one schedule (D11).
        let pool = cx
            .try_global::<AccountsGlobal>()
            .map(|g| g.0.key_pool().clone());
        if let (Some(pool), Some(settings)) = (pool, cx.try_global::<SettingsGlobal>()) {
            let mut profiles: Vec<&str> =
                self.accounts.iter().map(|a| a.profile.as_str()).collect();
            profiles.sort_unstable();
            profiles.dedup();
            let mut reads = Vec::with_capacity(profiles.len());
            for profile in profiles {
                let read = settings
                    .0
                    .stack(&kyubi_settings::store::Context::Window { profile })
                    .and_then(|stack| stack.group::<kyubi_settings::groups::KeyPool>());
                if let Ok(group) = read {
                    reads.push((profile, EnabledRead::Value(group.enabled)));
                } else {
                    reads.push((profile, EnabledRead::Failed));
                    self.status = Some(StatusLine::failed(
                        "security.key_pool.enabled could not be read from the settings",
                    ));
                }
            }
            pool.set_enabled_all(&reads);
        }
        // A setting may have held an avatar or an image back
        // (`privacy.media`).
        self.avatars.ask_again(None);
        // One says whether a link's account may ask what it names.
        self.link_tips.forget_all();
        self.previews.ask_again(None);
        self.texts.ask_again(None);
        // And whether a file is looked at, or marked, is one.
        self.file_facts.ask_again(None, None);
        self.data_revision += 1;
        cx.notify();
    }

    /// Moves to the next or previous space tab and asks the browsed
    /// account's actor for its rooms.
    fn step_tab(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let tabs = self.nav_tabs();
        let at = tabs.iter().position(|t| *t == self.nav.tab);
        let Some(tab) = move_in(at, tabs.len(), step).and_then(|i| tabs.get(i).copied()) else {
            return;
        };
        self.browse_tab(tab, cx);
    }

    /// Of the keys interned for one context, the one a panel shows, else
    /// the lowest. A restored panel keeps the key it was loaded with until
    /// its account answers (D110, `session.rs`), so a room opened while it
    /// waited has a second key; every lookup then goes to a panel that
    /// shows the room, and opening it again focuses that panel.
    fn pick_key(&self, keys: impl Iterator<Item = u64>) -> Option<u64> {
        let mut keys: Vec<u64> = keys.collect();
        keys.sort_unstable();
        keys.iter()
            .copied()
            .find(|k| self.layout.find(ContextKey::new(*k)).is_some())
            .or_else(|| keys.first().copied())
    }

    /// The context key of (account, room), interned on first use. It is
    /// also the per-process integer a navigator entry's IDs carry.
    fn timeline_context(&mut self, account: usize, room: RoomKey) -> ContextKey {
        let interned = self.pick_key(
            self.timeline_contexts
                .iter()
                .filter(|(_, v)| **v == (account, room))
                .map(|(key, _)| *key),
        );
        if let Some(key) = interned {
            return ContextKey::new(key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.timeline_contexts.insert(key, (account, room));
        ContextKey::new(key)
    }

    /// The context key of (account, room), if it was interned: what
    /// snapshots, which cannot intern, read.
    fn interned_context(&self, account: usize, room: RoomKey) -> Option<u64> {
        self.pick_key(
            self.timeline_contexts
                .iter()
                .filter(|(_, v)| **v == (account, room))
                .map(|(key, _)| *key),
        )
    }

    /// What the timeline panel of (`account`, `room`) is to the core, or
    /// none, with the reason in the status line, when the account is gone.
    fn room_facts(&mut self, account: usize, room: RoomKey) -> Option<PanelFacts> {
        let raw = u32::try_from(account + 1).ok()?;
        if self.accounts.get(account).is_none_or(|a| a.removed) {
            self.status = Some("Refused: no such account".into());
            return None;
        }
        Some(PanelFacts {
            context: self.timeline_context(account, room),
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        })
    }

    /// Opens the timeline of (`account`, `room`) from the focused panel, by
    /// the core's rules for where an open lands, and asks that account's
    /// actor, and no other, to stream it (D11, D38). Only the handler of a
    /// key press or a click calls it: its homeserver is asked at once.
    fn open_room(
        &mut self,
        account: usize,
        room: RoomKey,
        kind: OpenKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_room_by(AskedBy::Press, account, room, kind, window, cx);
    }

    /// As [`Self::open_room`], once an answer has come: the homeserver is
    /// asked in the account's turn (`page_turns.rs`).
    fn open_room_later(
        &mut self,
        account: usize,
        room: RoomKey,
        kind: OpenKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.open_room_by(AskedBy::Later, account, room, kind, window, cx);
    }

    fn open_room_by(
        &mut self,
        by: AskedBy,
        account: usize,
        room: RoomKey,
        kind: OpenKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(facts) = self.room_facts(account, room) else {
            cx.notify();
            return;
        };
        let from = self.layout.focused_panel();
        let opened = self.edited(window, cx, |l| l.open(from, facts, kind));
        if opened.is_some() {
            self.ask_timeline_by(account, room, by, cx);
        }
    }

    /// Shows the timeline of (`account`, `room`) as the navigator's preview
    /// (D99), in place of the preview before it, or brings it forward if it
    /// is open, and goes there when `go` says so. Only the navigator or
    /// another list of rooms may ask the core for a preview, so one asked
    /// for with focus elsewhere is the navigator's, which then takes the
    /// focus: the room may be drawn where the focused one was, and would
    /// have focus without being asked to.
    fn preview_room(
        &mut self,
        account: usize,
        room: RoomKey,
        go: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let focused = self.layout.focused_panel();
        let lists = self
            .layout
            .facts(focused)
            .is_some_and(|f| f.role == PanelRole::Navigation);
        // Where only asking makes a tab there is one preview, the
        // navigator's, whichever list asks (D960).
        let from = if lists && !self.tabs_only_when_asked(cx) {
            Some(focused)
        } else {
            self.layout.find(ViewKind::Navigator.key())
        };
        let (Some(from), Some(facts)) = (from, self.room_facts(account, room)) else {
            cx.notify();
            return;
        };
        // A list in the centre may be where the preview is drawn, as a room
        // may.
        let covered = self.layout.region_of(self.layout.focus()) == Some(Region::Centre);
        if from != focused && (!lists || covered) && !go {
            self.activate_panel(from.raw(), window, cx);
        }
        let opened = self.edited(window, cx, |l| {
            let panel = l.open(from, facts, OpenKind::Preview)?;
            match l.group_of(panel) {
                Some(group) if go => l.focus_group(group),
                _ => Ok(()),
            }
        });
        if opened.is_some() {
            self.ask_timeline_by(account, room, AskedBy::Press, cx);
        }
    }

    /// Focuses the focused timeline panel's composer, which a panel opened
    /// since the last frame does not have yet.
    /// With Vim's keys it goes to Insert, since this leads to writing.
    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.focus_composer_as_left(window, cx);
        let panel = self.layout.focused_panel();
        if self.composer_has_keys(panel, window, cx) {
            self.vim_writes(panel, window, cx);
        }
    }

    /// As [`Self::focus_composer`], in the mode the composer was left in.
    fn focus_composer_as_left(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        // The page of an invitation has no composer to write in, nor has a
        // room the account was put out of, so the panel takes the keys.
        let none = self.is_out_of(panel)
            || matches!(self.panel_kind(panel), PanelKind::Timeline(account, room)
                if self.not_joined_yet(account, room));
        if !none && self.refuse_read_only(panel, cx) {
            return;
        }
        if none {
            self.sync_focus(window, cx);
            return;
        }
        self.activate_sidebar(panel.raw(), false);
        if let Some(composer) = self.thread_composer(panel) {
            let handle = composer.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
            return;
        }
        if !self.composers.contains_key(&panel.raw()) {
            self.reconcile_composers(window, cx);
        }
        if let Some(composer) = self.composers.get(&panel.raw()) {
            let handle = composer.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// Gives the keys to the composer of timeline or thread panel `panel`.
    fn focus_composer_of(&self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let composer = self.panel_numbered(panel).and_then(|p| {
            let timeline = self.composers.get(&panel).cloned();
            timeline.or_else(|| self.thread_composer(p))
        });
        if let Some(composer) = composer {
            let handle = composer.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// Carries out a press of `enter` in `panel`'s composer, or of
    /// `secondary-enter` when `secondary`, as the core answers it (SL-12,
    /// SL-13): `enter` takes the completion menu's selected entry while it
    /// is open, which always has one, and else sends.
    fn enter_from(
        &mut self,
        panel: PanelId,
        secondary: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = if secondary {
            EnterKey::SecondaryEnter
        } else {
            EnterKey::Enter
        };
        match enter_step(key, self.completion.open_in(panel.raw())) {
            EnterStep::Send => self.send_from(panel, window, cx),
            EnterStep::Accept { entry } => self.accept_completion(Some(entry), window, cx),
        }
    }

    /// Carries out a press of `escape` in `panel`'s composer, as the core
    /// answers it from what is open there (SL-10): close the completion
    /// menu, cancel the edit, clear the reply target, or leave the composer.
    fn escape_from(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.cancel_from(panel, window, cx) {
            self.sync_focus(window, cx);
            self.select_from_composer(panel, RowMove::FromComposer, cx);
        }
    }

    /// As [`Self::escape_from`], but the keys stay in the composer when
    /// nothing is open there. Whether something was.
    fn cancel_from(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        // A reply that is on its way goes, so it is not said to be cancelled
        // (B1067).
        let replying = self
            .messages_at(panel)
            .is_some_and(|at| self.replies_at(at) && !self.reply_is_out(at));
        let state = ComposerState {
            completing: self.completion.open_in(panel.raw()).is_some(),
            editing: self.is_editing(panel.raw()),
            replying,
        };
        match escape_step(state) {
            EscapeStep::CancelReply => {
                self.cancel_reply(panel, cx);
            }
            EscapeStep::Leave => return false,
            EscapeStep::CancelEdit => {
                self.end_edit(panel.raw(), window, cx);
                // The bar's button cancels too, and writing goes on.
                if let Some(at) = self.messages_at(panel) {
                    self.focus_composer_at(at, window, cx);
                }
            }
            EscapeStep::CloseMenu => self.close_completion(cx),
        }
        true
    }

    /// `composer::LeaveDown` and `LeaveUp`: from the composer of `panel`,
    /// gives the keys to its messages and selects the newest, wherever they
    /// are scrolled to (D863). Unlike `escape` it takes nothing back first:
    /// a reply, an edit and the draft wait in the composer. Among a
    /// thread's messages, `step` moves the selection by one.
    fn leave_composer(
        &mut self,
        panel: PanelId,
        step: Step,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.has_a_composers_keys(panel, window, cx) {
            self.close_completion(cx);
            self.sync_focus(window, cx);
            self.select_from_composer(panel, Move::Newest.into(), cx);
            return;
        }
        let request = if step == Step::Next {
            HostRequest::SelectNextThread
        } else {
            HostRequest::SelectPrevThread
        };
        // A thread panel always answers a move of its selection.
        let _moved = self.host_request(request, panel.raw(), window, cx);
    }

    /// Moves the selection of timeline or thread panel `panel`, whose
    /// composer the keys have just left, by `step`.
    fn select_from_composer(&mut self, panel: PanelId, step: RowMove, cx: &mut Context<'_, Self>) {
        match self.panel_kind(panel) {
            PanelKind::Timeline(..) => self.move_row(step, cx),
            PanelKind::Thread(..) => self.move_thread_row(panel, step, cx),
            _ => {}
        }
    }

    /// Sends the draft of `panel`'s composer through the panel's account,
    /// then clears it. The panel's context names the account; nothing else
    /// does (D11).
    fn send_from(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.send_edit(panel.raw(), window, cx) || self.send_in_thread(panel, window, cx) {
            return;
        }
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        // The draft stays until its message is queued; a second send of it,
        // from any panel of the room, waits for that answer.
        let Some(at) = self.messages_at(panel) else {
            return;
        };
        if self.sending_at(at) {
            self.status = Some(outages::STILL_SENDING.into());
            cx.notify();
            return;
        }
        let Some(composer) = self.composers.get(&panel.raw()).cloned() else {
            return;
        };
        let body = self.draft_in(&composer, account, cx);
        if body.text.trim().is_empty() {
            return;
        }
        if let Some(why) = self.asks_elsewhere(at) {
            self.refuse(why, cx);
            return;
        }
        // Sent now, it might not answer the message it was written to.
        let reply = match self.answered_by_draft(at) {
            Ok(reply) => reply,
            Err(why) => {
                self.refuse(why, cx);
                return;
            }
        };
        // A slash command is run here and never sent; a dispatched one
        // clears the draft, a refused one keeps it (`slash.rs`).
        let body = match self.compose(account, room, &body, window, cx) {
            slash::Composed::Send(text) => text,
            slash::Composed::Command(clear) => {
                if clear {
                    composer.update(cx, |state, cx| state.set_value("", window, cx));
                    self.vim.refilled(composer.entity_id());
                }
                return;
            }
            slash::Composed::ToBot(_) if reply.is_some() => {
                self.refuse(
                    "Refused: a command to a bot answers no message. Cancel the reply first",
                    cx,
                );
                return;
            }
            slash::Composed::ToBot(order) => {
                self.send_order(at, *order, window, cx);
                return;
            }
        };
        // A reply target set by `timeline::Reply` makes this message its
        // reply, carrying the confirmation the user gave for a pooled row
        // and the row's context. The draft and its target stay until the
        // message is queued (`send_as.rs`).
        let pending = send_as::PendingSend::Text { body, reply };
        self.dispatch_send(panel.raw(), account, room, pending, false, window, cx);
    }

    /// What `panel` shows.
    fn panel_kind(&self, panel: PanelId) -> PanelKind {
        match self.layout.facts(panel) {
            Some(facts) => self.context_kind(facts.context),
            None => PanelKind::View(ViewKind::Start),
        }
    }

    /// What a panel of context `context` shows.
    fn context_kind(&self, context: ContextKey) -> PanelKind {
        let raw = context.raw();
        if let Some((account, room)) = self.timeline_contexts.get(&raw) {
            return PanelKind::Timeline(*account, *room);
        }
        if let Some(of) = self.settings_contexts.get(&raw) {
            return PanelKind::Settings(*of);
        }
        if self.session.kept.contains_key(&raw) {
            return PanelKind::Kept(raw);
        }
        if self.browsers.contains_key(&raw) {
            return PanelKind::SpaceBrowser(raw);
        }
        if let Some(kind) = self.threads.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.focused.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.members.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.manage.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.several.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.search.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.room_info.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.person.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.source.kind(raw) {
            return kind;
        }
        if let Some(kind) = self.verification.kind(raw) {
            return kind;
        }
        if self.new_tabs.is_new_tab(raw) {
            return PanelKind::View(ViewKind::NewTab);
        }
        if context == ViewKind::Settings.key() {
            return PanelKind::Settings(SettingsOf::Window);
        }
        PanelKind::View(ViewKind::from_key(context).unwrap_or(ViewKind::Start))
    }

    /// The view name of a panel, for snapshots and accessibility IDs.
    fn panel_view_name(&self, panel: PanelId) -> &'static str {
        match self.panel_kind(panel) {
            PanelKind::View(kind) => kind.name(),
            PanelKind::Timeline(..) => "timeline",
            PanelKind::Settings(_) => ViewKind::Settings.name(),
            PanelKind::SpaceBrowser(_) => "space_browser",
            PanelKind::Thread(..) => threads::THREAD_VIEW,
            PanelKind::ThreadList(..) => threads::THREAD_LIST_VIEW,
            PanelKind::Event(..) => focused::EVENT_VIEW,
            PanelKind::Members(..) => members::MEMBERS_VIEW,
            PanelKind::Manage(..) => manage::MANAGE_VIEW,
            PanelKind::Several(..) => several::SEVERAL_VIEW,
            PanelKind::Search(..) => search::SEARCH_VIEW,
            PanelKind::RoomInfo(..) => room_info::ROOM_INFO_VIEW,
            PanelKind::Person(..) => person::PERSON_VIEW,
            PanelKind::Verification(_) => verification::VERIFICATION_VIEW,
            PanelKind::Source(..) => source::SOURCE_VIEW,
            PanelKind::Kept(_) => session::KEPT_VIEW,
        }
    }

    /// The accessible label of a panel and its tab.
    fn panel_title(&self, panel: PanelId) -> String {
        self.title_for(Reader::Tree, panel)
    }

    /// A panel's title, naming its account as `reader` knows it (D96).
    fn title_for(&self, reader: Reader, panel: PanelId) -> String {
        match self.panel_kind(panel) {
            PanelKind::View(kind) => kind.title().to_owned(),
            // The tab names its account, so two panels of one room through
            // two accounts are told apart (D38).
            PanelKind::Timeline(account, room) => self.accounts.get(account).map_or_else(
                || "Timeline".to_owned(),
                |a| format!("{} - {}", a.room_name(room), a.name(reader)),
            ),
            PanelKind::SpaceBrowser(context) => self.browser_title(reader, context),
            PanelKind::Thread(account, room, _) => self.thread_title(reader, account, room),
            PanelKind::ThreadList(account, room) => self.thread_list_title(reader, account, room),
            PanelKind::Event(account, room, focus) => {
                self.focused_title(reader, account, room, focus)
            }
            PanelKind::Members(account, room) => self.members_title(reader, account, room),
            PanelKind::Manage(account, room) => self.manage_title(reader, account, room),
            PanelKind::Several(_, context) => self.several_title(reader, context),
            PanelKind::Search(..) => self.search_title(reader, panel),
            PanelKind::RoomInfo(account, room) => self.room_info_title(reader, account, room),
            PanelKind::Person(account, person) => self.person_title(reader, account, person),
            PanelKind::Verification(account) => self.verification_title(reader, account),
            PanelKind::Source(account, room, _) => self.source_title(reader, account, room),
            PanelKind::Kept(context) => self.kept_lines(context)[0].to_owned(),
            // A room's names the room and its account (D11).
            PanelKind::Settings(of) => {
                let title = ViewKind::Settings.title();
                match (of, of.account().and_then(|a| self.accounts.get(a))) {
                    (SettingsOf::Room(_, room), Some(a)) => {
                        format!("{title} - {} - {}", a.room_name(room), a.name(reader))
                    }
                    _ => title.to_owned(),
                }
            }
        }
    }

    /// Makes a composer for every timeline panel and an editor state for
    /// every settings panel that has none, and drops those of closed panels.
    fn reconcile_composers(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.absorb_drafts(cx);
        let panels = self.layout.panels();
        let live: Vec<u64> = panels.iter().map(PanelId::raw).collect();
        self.composers.retain(|raw, _| live.contains(raw));
        self.timeline_ui.retain(|raw, _| live.contains(raw));
        // A room no timeline, thread or thread-list panel shows any more is
        // dropped, as the core's `rooms_dropped` says (GT-14).
        let shown: Vec<(usize, RoomKey)> = panels
            .iter()
            .filter_map(|panel| match self.panel_kind(*panel) {
                PanelKind::Timeline(account, room)
                | PanelKind::Thread(account, room, _)
                | PanelKind::ThreadList(account, room) => Some((account, room)),
                _ => None,
            })
            .collect();
        let handles: Vec<_> = self
            .accounts
            .iter()
            .map(|a| Arc::clone(&a.handle))
            .collect();
        let closed = self
            .features
            .keep_rooms(&shown, &|index| handles.get(index).cloned(), cx);
        for account in closed {
            self.timelines_changed(account, cx);
        }
        let editors = self.editors.len();
        self.editors.retain(|raw, _| live.contains(raw));
        if self.editors.len() < editors {
            self.drop_reports(cx);
        }
        self.keep_texts(cx);
        self.keep_edits();
        self.keep_pinned(&live);
        self.keep_reports(&live);
        self.keep_invites(&live);
        self.keep_membership(&live, cx);
        self.room_commands.keep(&live);
        self.acting.keep(&live);
        self.deleting.keep(&live);
        self.knocking.keep(&live);
        self.share_history.keep(&live);
        self.file_facts.keep(&live);
        self.keep_poll_dialogs(&live, cx);
        self.keep_button_forms(&live);
        self.text_dialogs.keep(&live);
        self.own_words_dialogs.keep(&live);
        self.keep_review_dialogs(&live);
        self.keep_paste(&panels);
        self.keep_manager(&live);
        self.keep_add_forms(&live);
        self.keep_create_join(&live);
        self.keep_removal(&live);
        for panel in panels {
            match self.panel_kind(panel) {
                PanelKind::Timeline(account, room)
                    if !self.composers.contains_key(&panel.raw()) =>
                {
                    let state = self
                        .edits
                        .bring_back((account, room, None), panel)
                        .unwrap_or_else(|| cx.new(|cx| composer_marks::new_composer(window, cx)));
                    self.composers.insert(panel.raw(), state);
                }
                PanelKind::View(ViewKind::ThemeEditor) => self.make_theme_field(window, cx),
                PanelKind::Settings(of) if !self.editors.contains_key(&panel.raw()) => {
                    self.make_editor(panel.raw(), of, window, cx);
                }
                _ => {}
            }
            // The composer's input is the control a screen reader and the
            // OS tree reach: it carries the label naming room and account
            // (D38), and the panel-scoped ID. Both can change while the
            // panel lives, so they are set again on every frame.
            if let (PanelKind::Timeline(account, room), Some(state)) =
                (self.panel_kind(panel), self.composers.get(&panel.raw()))
                && let Some(model) = self.accounts.get(account)
            {
                let label = format!("Message to {} as {}", model.room_name(room), model.label);
                let id = format!("kyubi.panel.timeline.{}.composer", panel.raw());
                state.update(cx, |state, _| {
                    state.set_accessibility(
                        InputAccessibility::new(Some(Role::MultilineTextInput))
                            .with_label(Some(label.into()))
                            .with_accessibility_id(Some(id.into())),
                    );
                });
            }
        }
    }

    /// Reads again what the window takes from the settings, after a write,
    /// and has the other profiles' workspaces do the same.
    fn settings_written(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(stage) = self.stage.clone() {
            // Not now: the stage reads this workspace, which is being
            // updated.
            let this = cx.entity();
            window.defer(cx, move |_, cx| {
                let _gone = stage.update(cx, |stage, cx| stage.settings_written(&this, cx));
            });
        }
        self.read_settings_again(window, cx);
    }

    /// Reads again what the window takes from the settings.
    fn read_settings_again(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.settings_written_elsewhere(cx);
        self.apply_appearance(window, cx);
        // The window stays hidden for a switch between profiles until the
        // stage lets go of it, which asks again.
        let stage = self.stage.as_ref().and_then(WeakEntity::upgrade);
        if !stage.is_some_and(|stage| stage.read(cx).hides()) {
            self.apply_capture(window, cx);
        }
    }

    fn handle_for(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) -> FocusHandle {
        self.focus_handles
            .entry(panel.raw())
            .or_insert_with(|| cx.focus_handle())
            .clone()
    }

    /// Gives GPUI focus to the core's focused panel, and forgets the handles
    /// of panels that no longer exist.
    fn sync_focus(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let live: Vec<u64> = self.layout.panels().iter().map(PanelId::raw).collect();
        self.focus_handles.retain(|raw, _| live.contains(raw));
        // A new-tab panel that an edit made or brought back (undo, redo,
        // `ReopenClosed`, a layout) gets its filter before focus is given.
        self.reconcile_new_tabs(window, cx);
        if !self.has_the_window()
            || self.palette.is_some()
            || self.layout_list.is_some()
            || self.menu.is_some()
            || self.emoji_picker.is_some()
            || self.quiet.dialog.is_some()
            || self.freeze_reports.is_some()
            || self.focus_broadcast(window, cx)
            || self.viewer_stays(cx)
        {
            return;
        }
        // An edit moved the focus to another panel than the viewer's.
        self.viewer = None;
        let panel = self.layout.focused_panel();
        self.privacy_focused(panel, cx);
        // What `log::FilterFocusedAccount` filters by (D108).
        if let Some(account) = self.panel_account(panel) {
            self.log.account_focus = Some(account);
        }
        let review = self.review_wants_keys(panel.raw(), cx);
        let handle = match review.filter(|_| !self.paste_asking(panel)) {
            Some(caption) => caption,
            None => self.focus_target(panel, cx),
        };
        window.focus(&handle, cx);
    }

    /// After a press in `panel`. GPUI ends a press that no focusable child
    /// took by focusing the panel's own element (it `track_focus`es the
    /// handle). The press chose the panel's content, so a member sidebar
    /// is no longer active, and the keys go where the panel's rule puts
    /// them: a new-tab panel's filter, not the element, which takes no
    /// typing (B67).
    fn after_press(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(own) = self.focus_handles.get(&panel.raw()).cloned() else {
            return;
        };
        // A new tab's list has an element of its own, which a press gives
        // the keys like the panel's.
        let pressed = own.is_focused(window) || self.new_tabs.list_has_keys(panel.raw(), window);
        if self.layout.focused_panel() != panel || !pressed {
            return;
        }
        self.activate_sidebar(panel.raw(), false);
        let target = self.focus_target(panel, cx);
        if target != own {
            window.focus(&target, cx);
        }
        cx.notify();
    }

    /// Where `panel`'s keys go when it takes focus: its active sidebar, a
    /// new-tab panel's filter (D112), a settings editor's open value field,
    /// the field of the navigator's dialog (D177), the one for a deletion's
    /// reason (D251), or else the panel's own handle. The question about a
    /// paste made in one of the panel's fields takes the keys from the field:
    /// `enter` answers it, and not what the field is for (B476).
    fn focus_target(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) -> FocusHandle {
        if self.panel_kind(panel) == PanelKind::View(ViewKind::Navigator)
            && let Some(field) = self.create_focus(cx)
        {
            return field;
        }
        let sidebar = self.active_sidebar(panel.raw()).cloned();
        let field = if self.paste_asking(panel) {
            None
        } else {
            self.new_tabs
                .keys_handle(panel.raw(), cx)
                .or_else(|| {
                    self.editors
                        .get(&panel.raw())
                        .and_then(|editor| editor.field_handle(cx))
                })
                .or_else(|| self.theme_field_handle(panel, cx))
                .or_else(|| self.map_field_handle(panel, cx))
                .or_else(|| self.edits.keys_in_reason(panel.raw(), cx))
                .or_else(|| self.several_field(panel, cx))
        };
        match (sidebar, field) {
            (Some(sidebar), _) => sidebar,
            (None, Some(field)) => field,
            (None, None) => self.handle_for(panel, cx),
        }
    }

    /// Every piece of state the workspace keeps by `PanelId`, named by what
    /// it is, for the workspace walk's check that each names a live panel.
    #[cfg(test)]
    fn panel_state(&self) -> Vec<(&'static str, Vec<u64>)> {
        let mut all = vec![
            (
                "focus_handles",
                self.focus_handles.keys().copied().collect(),
            ),
            ("composers", self.composers.keys().copied().collect()),
            ("timeline_ui", self.timeline_ui.keys().copied().collect()),
            ("editors", self.editors.keys().copied().collect()),
        ];
        all.extend(self.new_tabs.panel_keys());
        all.extend(self.lists.panel_keys());
        all.extend(self.threads.panel_keys());
        all.extend(self.members.panel_keys());
        all.extend(self.sidebars.panel_keys());
        all.extend(self.search.panel_keys());
        all.extend(self.person.panel_keys());
        all.extend(self.receipts.panel_keys());
        all.extend(self.readers.panel_keys());
        all.extend(self.pins.panel_keys());
        all.extend(self.edits.panel_keys());
        all.extend(self.drafts.panel_keys());
        all.extend(self.completion.panel_keys());
        all.extend(self.reports.panel_keys());
        all.extend(self.invites.panel_keys());
        all.extend(self.membership.panel_keys());
        all.extend(self.room_commands.panel_keys());
        all.extend(self.acting.panel_keys());
        all.extend(self.deleting.panel_keys());
        all.extend(self.knocking.panel_keys());
        all.extend(self.share_history.panel_keys());
        all.extend(self.manage.panel_keys());
        all.extend(self.poll_dialogs.panel_keys());
        all.extend(self.buttons.panel_keys());
        all.extend(self.text_dialogs.panel_keys());
        all.extend(self.own_words_dialogs.panel_keys());
        all.extend(self.review_dialogs.panel_keys());
        all.extend(self.pastes.panel_keys());
        all.extend(self.manager.panel_keys());
        all.extend(self.adding.panel_keys());
        all.extend(self.removal.panel_keys());
        all.extend(self.account_page.panel_keys());
        all.extend(self.exits.panel_keys());
        all.extend(self.log.panel_keys());
        all
    }

    /// [`Self::sync_focus`] after something in `panel` ended by itself, such
    /// as a send that was answered: only where the panel still holds the
    /// focus, so that the keys stay with what the user has gone on to.
    fn sync_focus_from(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.holds_focus(panel, window, cx) {
            self.sync_focus(window, cx);
        }
    }

    /// Whether GPUI's focus is in `panel` or in something drawn in it.
    fn holds_focus(&self, panel: u64, window: &Window, cx: &gpui::App) -> bool {
        self.focus_handles
            .get(&panel)
            .is_some_and(|handle| handle.contains_focused(window, cx))
    }

    /// Whether `panel`'s composer has the keys.
    fn composer_has_keys(&self, panel: PanelId, window: &Window, cx: &gpui::App) -> bool {
        self.composers
            .get(&panel.raw())
            .is_some_and(|composer| composer.read(cx).focus_handle(cx).is_focused(window))
    }

    /// Whether the composer of `panel`, a room's or a thread's, has the keys.
    fn has_a_composers_keys(&self, panel: PanelId, window: &Window, cx: &gpui::App) -> bool {
        self.composer_has_keys(panel, window, cx)
            || self
                .thread_composer(panel)
                .is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window))
    }

    /// The focused panel, where GPUI's focus is on its own handle
    /// ([`Self::list_keys`]).
    pub(super) fn read_list_keys(&self, window: &Window) -> Option<u64> {
        let panel = self.layout.focused_panel().raw();
        self.focus_handles
            .get(&panel)
            .is_some_and(|handle| handle.is_focused(window))
            .then_some(panel)
    }

    /// Whether `panel` draws its selected row as selected: only while its
    /// list holds the keys. The selection itself is kept, so `j` and `k`
    /// go on from it and a reply still names its row. It is shown too while a
    /// reaction to it is picked.
    pub(crate) fn selection_shown(&self, panel: u64) -> bool {
        self.list_keys == Some(panel) || self.reacting_in(panel)
    }

    /// The question [`Self::row_confirming`] tells of, for the snapshot.
    fn row_confirm_snap(&self, panel: u64, model: &AccountModel) -> Option<ConfirmSnap> {
        let asked = self.timeline_ui.get(&panel)?.confirm.as_ref()?;
        let (by, by_label) = self.decrypter(Reader::Tree, asked.by);
        Some(ConfirmSnap {
            action: asked.act.name(),
            row: asked.row.0,
            by,
            text: row_actions::confirm_text(
                &asked.act,
                asked.several.len(),
                &model.label,
                &by_label,
            ),
        })
    }

    /// Whether panel `panel` asks before it acts on a message that another
    /// account's keys decrypted (KS-24).
    fn row_confirming(&self, panel: u64) -> bool {
        self.timeline_ui
            .get(&panel)
            .is_some_and(|ui| ui.confirm.is_some())
    }

    /// Whether panel `panel`, a room's or a thread's, draws a dialog over its
    /// messages.
    fn dialog_open(&self, panel: u64) -> bool {
        self.review_dialogs.dialogs.contains_key(&panel)
            || self.poll_dialogs.is_open(panel)
            || self.buttons.forms.contains_key(&panel)
            || self.text_dialogs.is_open(panel)
            || self.own_words_dialogs.is_open(panel)
            || self.reports.is_open(panel)
            || self.invites.is_open(panel)
            || self.membership.question(panel).is_some()
            || self.room_commands.asks(panel)
            || self.acting.question(panel).is_some()
            || self.deleting.question(panel).is_some()
            || self.knocking.question(panel).is_some()
            || self.share_history.question(panel).is_some()
            || self.identity_asking(panel)
    }

    /// Runs one core edit, as [`Self::edited`] does.
    fn edit<T>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Layout) -> Result<T, EditError>,
    ) {
        let _made = self.edited(window, cx, f);
    }

    /// Runs one core edit and gives what it made. On success the revision
    /// moves and focus follows the core; on refusal the layout is unchanged
    /// (LT-2), the status line names the reason and there is nothing.
    fn edited<T>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Layout) -> Result<T, EditError>,
    ) -> Option<T> {
        let leaving = self.leaving(cx);
        let was = self.focus_was();
        let nm_was_open = self.network_map_is_open();
        let made = match f(&mut self.layout) {
            Ok(made) => {
                self.status = None;
                self.notice = None;
                let closed = self.settle_views(&leaving);
                self.set_aside(&leaving, &closed, window, cx);
                self.layout_changed(cx);
                if !nm_was_open && self.network_map_is_open() {
                    self.on_network_map_opened(cx);
                } else {
                    if nm_was_open && !self.network_map_is_open() {
                        self.network_map_closed();
                    }
                    self.sync_network_pulse_watch(cx);
                }
                Some(made)
            }
            Err(err) => {
                self.status = Some(format!("Refused: {err}").into());
                None
            }
        };
        self.sync_focus(window, cx);
        if made.is_some() {
            self.focus_went(&was, cx);
        }
        cx.notify();
        made
    }

    fn focus_move(&mut self, dir: Direction, window: &mut Window, cx: &mut Context<'_, Self>) {
        // `controls.keyboard.focus_enters_docks` defaults to true; settings come later.
        let was = self.focus_was();
        let moved = self.layout.focus_move(dir, true);
        if moved.is_some() {
            self.layout_changed(cx);
            self.status = None;
        }
        self.sync_focus(window, cx);
        self.focus_went(&was, cx);
        cx.notify();
    }

    /// A split puts a new-tab panel in the new group (D105, D112), where
    /// choosing the room the focused panel shows makes a second view of it.
    fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<'_, Self>) {
        let group = self.layout.focus();
        let facts = self.new_tab_facts();
        self.sidebar_edit(SidebarEdit::Split(group), window, cx, |l| {
            l.split(group, axis, Side::After, facts)
        });
    }

    /// Runs one core edit that could end the navigator's sidebar, as the
    /// core says (D94): the edit itself, or hiding the left dock in place of
    /// closing the navigator, or nothing.
    fn sidebar_edit<T>(
        &mut self,
        ask: SidebarEdit,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Layout) -> Result<T, EditError>,
    ) {
        match self.layout.sidebar_answer(ViewKind::Navigator.key(), ask) {
            SidebarAnswer::Run => self.edit(window, cx, f),
            SidebarAnswer::HideDock => self.edit(window, cx, |l| {
                l.set_dock_visibility(Region::Left, Visibility::Hidden)
            }),
            SidebarAnswer::Refused => {
                self.status = Some(SIDEBAR_REFUSED.into());
                cx.notify();
            }
        }
    }

    /// Runs `act` on the focused group where the core says that an edit
    /// meant for the centre's groups may run on it (D160). In a dock nothing
    /// is done, and the status line names the dock and the key that hides
    /// it. Every action that closes, splits or collapses what has focus
    /// comes through here, before it asks about the navigator's sidebar:
    /// asked first, that would hide the dock.
    fn in_the_centre(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        act: impl FnOnce(&mut Self, NodeId, &mut Window, &mut Context<'_, Self>),
    ) {
        let group = self.layout.focus();
        match self.layout.centre_answer(group) {
            CentreAnswer::Run => act(self, group, window, cx),
            CentreAnswer::Dock(dock) => {
                let hides = homes::dock_keys(dock, window, cx).map_or_else(
                    || "its button in the window bar hides it".to_owned(),
                    |keys| format!("{keys} hides it"),
                );
                let refused =
                    format!("Refused: the {dock} cannot be closed, split or collapsed; {hides}");
                self.status = Some(refused.into());
                cx.notify();
            }
        }
    }

    /// The dock tab group `group` is in, or none in the centre, as the core
    /// answers it (D160).
    fn dock_of(&self, group: NodeId) -> Option<Region> {
        match self.layout.centre_answer(group) {
            CentreAnswer::Dock(dock) => Some(dock),
            CentreAnswer::Run => None,
        }
    }

    /// `panel::Close`: closes the panel numbered `raw` wherever it is, a
    /// dock's too (D160). The navigator only hides its dock (D94), and a
    /// view that belongs in another dock goes back there (D780).
    fn close_panel(&mut self, raw: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.panel_numbered(raw) else {
            self.status = Some("Refused: no panel has that number".into());
            cx.notify();
            return;
        };
        self.close_or_send_home(
            Closing::Panel(panel),
            true,
            window,
            cx,
            |this, window, cx| {
                this.sidebar_edit(SidebarEdit::Close(panel), window, cx, |l| l.close(panel));
            },
        );
    }

    /// Opens `kind` from the focused panel by the core's rules for where an
    /// open lands (LT-16, LT-19): an open context is focused, else a panel is
    /// made in the focused panel's target.
    fn open_view(&mut self, kind: ViewKind, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        self.edit(window, cx, |l| l.open(from, kind.facts(), OpenKind::Target));
    }

    /// Opens the view of `facts` as the navigator's preview and focuses it,
    /// so that it takes the place of the room last looked at and the next
    /// room takes its place (D205). A view that is open is brought forward
    /// and focused. In a window without a navigator it lands where any open
    /// from the focused panel does.
    fn open_in_preview(
        &mut self,
        facts: PanelFacts,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let focused = self.layout.focused_panel();
        let navigator = self.layout.find(ViewKind::Navigator.key());
        self.edit(window, cx, |l| {
            let Some(navigator) = navigator else {
                return l.open(focused, facts, OpenKind::Target).map(|_| ());
            };
            let panel = l.open(navigator, facts, OpenKind::Preview)?;
            l.group_of(panel).map_or(Ok(()), |g| l.focus_group(g))
        });
    }

    /// One `RESIZE_STEP` (5 % of the parent) toward `dir` (LT-41).
    fn resize_toward(&mut self, dir: Direction, window: &mut Window, cx: &mut Context<'_, Self>) {
        let g = self.layout.focus();
        self.edit(window, cx, |l| l.resize_toward(g, dir, RESIZE_STEP));
    }

    fn split_out(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        self.sidebar_edit(SidebarEdit::SplitOut(panel), window, cx, |l| {
            l.split_out(panel, axis, Side::After)
        });
    }

    /// The panel's region, as the core names it.
    fn region(arg: RegionArg) -> Region {
        match arg {
            RegionArg::Centre => Region::Centre,
            RegionArg::Left => Region::Left,
            RegionArg::Right => Region::Right,
            RegionArg::Bottom => Region::Bottom,
        }
    }

    fn dock(side: actions::Side) -> Region {
        match side {
            actions::Side::Left => Region::Left,
            actions::Side::Right => Region::Right,
            actions::Side::Bottom => Region::Bottom,
        }
    }

    fn open_palette(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_palette_with(None, Listing::Actions, window, cx);
    }

    /// Opens the palette on `listing`, with `query` already typed, if one
    /// is given.
    fn open_palette_with(
        &mut self,
        query: Option<&str>,
        listing: Listing,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(open) = self.palette.as_ref().map(|p| p.read(cx).listing()) {
            // The switcher's key closes it, and each of the two changes to
            // the other (D370).
            if open == listing && listing != Listing::Places {
                return;
            }
            self.close_palette(window, cx);
            if open == listing {
                return;
            }
        }
        self.menu = None;
        self.quiet.dialog = None;
        self.freeze_reports = None;
        self.close_layout_list(window, cx);
        self.close_viewer(window, cx);
        let workspace = cx.entity().downgrade();
        self.palette_back = window.focused(cx);
        let offer = self.palette_offer(query, listing, cx);
        let palette = cx.new(|cx| Palette::new(workspace, offer, window, cx));
        palette.update(cx, |p, cx| p.focus(window, cx));
        self.palette = Some(palette);
        cx.notify();
    }

    /// Closes the palette and gives focus back to where it was.
    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.forwards.unpick();
        let _ticks = self.end_list();
        self.palette = None;
        let back = self.palette_back.take();
        self.sync_focus(window, cx);
        self.focus_back(back, window, cx);
        cx.notify();
    }

    /// The composer or another field that an overlay was opened from has the
    /// keys again, so that what is typed next is no bare key (B310); only in
    /// the focused panel, since the focus may have moved on.
    fn focus_back(
        &mut self,
        back: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        if let (Some(back), Some(own)) = (back, self.focus_handles.get(&panel.raw()))
            && own.contains(&back, window)
        {
            window.focus(&back, cx);
        }
    }

    /// The semantic snapshot: every region, group and panel, and the focus.
    pub fn snapshot(&self, cx: &gpui::App) -> WorkspaceSnap {
        let regions = [Region::Centre, Region::Left, Region::Right, Region::Bottom]
            .into_iter()
            .map(|r| RegionSnap {
                region: region_name(r),
                visibility: match self.layout.dock_visibility(r) {
                    Visibility::Shown => "shown",
                    Visibility::Hidden => "hidden",
                    Visibility::AutoHide => "auto_hide",
                },
                size: self.layout.dock_size(r),
                tree: self
                    .layout
                    .root(r)
                    .and_then(|root| self.snap_node(root, cx)),
            })
            .collect();
        WorkspaceSnap {
            appearance: match (self.mode, self.tokens.high_contrast) {
                (ThemeMode::Light, false) => "light",
                (ThemeMode::Dark, false) => "dark",
                (ThemeMode::Light, true) => "high-contrast-light",
                (ThemeMode::Dark, true) => "high-contrast-dark",
            },
            identity_colours: identity::Element::ALL
                .into_iter()
                .filter(|e| e.on(&self.identity_colours))
                .map(identity::Element::key)
                .collect(),
            focus_mark: identity::focus_mark_name(self.focus_mark),
            regions,
            focus_group: node_name(self.layout.focus()),
            focus_panel: self.layout.focused_panel().raw(),
            broadcast: self.broadcast_snap(),
            zoomed: self.layout.zoomed().map(node_name),
            revision: self.revision,
            data_revision: self.data_revision,
            busy: self.busy_and_data_revision().0,
            accounts: self
                .accounts
                .iter()
                .enumerate()
                .map(|(i, a)| AccountSnap {
                    index: i + 1,
                    id: a.acct.to_string(),
                    label: a.label.clone(),
                    state: if a.removed {
                        "removed"
                    } else {
                        accounts::state_name(a.state)
                    },
                    rooms: a.rooms.len(),
                    recovery: self.recoveries.get(&i).copied(),
                    marks: self
                        .verification
                        .marks(i)
                        .into_iter()
                        .map(verification::CryptoMark::name)
                        .collect(),
                })
                .collect(),
            hints: [self.hints.snap(), self.badges.snap()].concat(),
            announcement: self.announcer.said(),
            viewer: self.viewer_snap(cx),
            theme_fonts: self.theme_fonts_snap(),
            acting: self.acting_snap(cx),
            deleting: self.deleting_snap(cx),
            knock: self.knock_snap(cx),
            sharing: self.sharing_snap(),
            requests: self.requests_snap(),
            notifications: {
                let (delivery, posted, withheld) = crate::notify::counts(cx);
                crate::snapshot::NotificationsSnap {
                    delivery: delivery.name(),
                    posted,
                    withheld,
                    do_not_disturb: notifier::do_not_disturb(cx),
                    icon: crate::taskbar::snap(cx),
                    quiet: self.quiet_snap(cx),
                    latest: self.notifier.latest_text(),
                }
            },
        }
    }

    /// How a row stands in the key pool, for the snapshot (D46): shown with
    /// the shared-key badge, or hidden, naming the decrypting account.
    fn pool_snap(&self, pool: RowPool) -> PoolSnap {
        match pool {
            RowPool::Shown { by, .. } => {
                let (place, label) = self.decrypter(Reader::Tree, by);
                PoolSnap {
                    state: "shown",
                    by: place,
                    text: row_actions::badge_text(&label),
                    by_label: label,
                }
            }
            RowPool::Hidden { by } => {
                let (place, label) = self.decrypter(Reader::Tree, by);
                PoolSnap {
                    state: "hidden",
                    by: place,
                    text: row_actions::hidden_text(&label),
                    by_label: label,
                }
            }
        }
    }

    /// A panel's view model for the snapshot: what it lists or shows, with
    /// keys for identities and the display text as it is (the automation
    /// endpoint redacts it).
    fn panel_model(&self, panel: PanelId, cx: &gpui::App) -> Option<ModelSnap> {
        match self.panel_kind(panel) {
            PanelKind::View(ViewKind::Navigator) => {
                let browsed = self.accounts.get(self.nav.account);
                let spaces = browsed.map_or_else(Vec::new, |m| m.strip.iter().cloned().collect());
                let marked = self.marked_rooms(self.nav.account);
                Some(ModelSnap::Navigator {
                    account: browsed.map(|_| self.nav.account + 1),
                    rail: self
                        .live_accounts()
                        .into_iter()
                        .filter_map(|i| Some((i, self.accounts.get(i)?)))
                        .map(|(i, a)| RailSnap {
                            account: i + 1,
                            label: a.label.clone(),
                            tag: a.marker.tag.clone(),
                            selected: i == self.nav.account,
                            count: self.account_count(i),
                            unread: self.has_unread(i),
                        })
                        .collect(),
                    tabs: self
                        .nav_tabs()
                        .into_iter()
                        .map(|tab| (tab, self.tab_mark(self.nav.account, &marked, tab)))
                        .map(|(tab, mark)| TabSnap {
                            marked: matches!(tab, Tab::Space(space) if self.entry_is_ticked(space)),
                            key: navigator::tab_key(tab),
                            unread: mark.unread,
                            mentions: mark.mentions,
                            space: matches!(tab, Tab::Space(_)),
                            name: navigator::pinned_title(tab).map_or_else(
                                || {
                                    spaces
                                        .iter()
                                        .find(|s| tab == Tab::Space(s.space))
                                        .map_or_else(String::new, |s| s.name.clone())
                                },
                                str::to_owned,
                            ),
                            selected: tab == self.nav.tab,
                        })
                        .collect(),
                    filter: self.nav_filter(cx),
                    sort: nav_style::sort_name(self.nav_style().sort),
                    sort_own: self.nav_order_is_own(),
                    rows: browsed.map_or("compact", |m| nav_style::rows_name(m.navigator.rows)),
                    create: self.create_snap(cx),
                    leaving: self.leaving_snap(panel.raw(), cx),
                    rooms: self.rooms_snap(panel.raw(), cx),
                    entries: self
                        .nav_rows()
                        .into_iter()
                        .enumerate()
                        .map(|(i, row)| self.nav_entry_snap(i, row))
                        .collect(),
                    report: self.report_snap(panel.raw(), cx),
                })
            }
            PanelKind::Timeline(account, room) => {
                let model = self.accounts.get(account)?;
                // A module's or the fallback's row says what the panel
                // draws of it, as the core chooses for the room.
                let modules = row_actions::modules_or_none(cx);
                let setting = self.features.unsupported_events(
                    account,
                    room,
                    LookupFor::Room,
                    &model.acct.to_string(),
                    cx,
                );
                let resolutions = self.features.resolutions(account, Some(room));
                let rows = model.timelines.get(&room).map_or_else(Vec::new, |rows| {
                    let stood = self.stood(account, room, &modules, setting, cx);
                    let (places, _) = timeline_view::drawn_positions(&stood);
                    rows.iter()
                        .enumerate()
                        .filter(|(_, r)| !matches!(r.content, RowContent::Virtual(_)))
                        .map(|(at, r)| RowSnap {
                            key: r.key.0,
                            ticked: self.message_is_ticked(panel.raw(), r.key.0),
                            sender: r.sender.map(|s| s.0),
                            own: r.own,
                            state: match r.send_state {
                                SendState::Remote => "remote",
                                SendState::Sending => "sending",
                                SendState::Sent => "sent",
                                SendState::Failed(_) => "failed",
                            },
                            failure: match r.send_state {
                                SendState::Failed(failure) => Some(failure.name()),
                                _ => None,
                            },
                            text: match &r.content {
                                RowContent::Message { body, .. } => {
                                    let text = self.shown_body(panel.raw(), r, body);
                                    Some(rich_rows::as_said(r, text))
                                }
                                // The line of a change or of its run; none
                                // for one that is folded or hidden.
                                RowContent::Change(_)
                                    if let Some(place) =
                                        stood.get(at).and_then(|stood| stood.change) =>
                                {
                                    self.lines_of((panel.raw(), account), rows, at, place)
                                        .main()
                                        .map(|line| line.label.clone())
                                }
                                RowContent::Change(_)
                                    if places.get(at).copied().flatten().is_none() =>
                                {
                                    None
                                }
                                // The renderer's label, or what the
                                // fallback shows; none for a hidden row.
                                content
                                    if content.is_dispatched()
                                        || matches!(content, RowContent::Change(_)) =>
                                {
                                    let revealed = self.spoilers_revealed(panel.raw(), r.key);
                                    let formatted =
                                        |html: &Arc<str>| self.fallback_formatted(html, revealed);
                                    modules
                                        .choose(r, resolutions, setting)
                                        .and_then(|c| module_rows::row_text(r, c, &formatted))
                                }
                                _ => None,
                            },
                            undecryptable: r.content == RowContent::Undecryptable,
                            pinned: r.pinned,
                            pool: r.pool.map(|pool| self.pool_snap(pool)),
                            thread: r.thread.as_ref().map(|thread| {
                                thread_rows::snap(thread, self.room_mentions(account, room))
                            }),
                            rich: Some({
                                let mut rich = self.rich_snap(panel.raw(), (account, room), r, cx);
                                if let Some(place) = stood.get(at).and_then(|stood| stood.change) {
                                    rich.details = self.change_snap(panel.raw(), r, place);
                                }
                                rich
                            }),
                            readers: row_readers::at_row(rows, &places, at).len(),
                            time: r.time,
                        })
                        .collect()
                });
                let ui = self.timeline_ui.get(&panel.raw());
                let draft = self
                    .composers
                    .get(&panel.raw())
                    .map_or(0, |c| c.read(cx).value().chars().count());
                Some(ModelSnap::Timeline {
                    account: account + 1,
                    account_label: model.label.clone(),
                    room: room.0,
                    room_name: model.room_name(room),
                    rows,
                    typing: self.typists(account, room).len(),
                    draft_chars: draft,
                    selected: ui.and_then(|u| u.selected).map(|k| k.0),
                    selection_shown: self.selection_shown(panel.raw())
                        || self.readers.points_out(panel.raw()),
                    reply_to: ui.and_then(|u| u.reply_to).map(|reply| reply.row.0),
                    reply_bell: self
                        .messages_at(panel)
                        .and_then(|at| reply_bell::bell_name(self.bell_at(at))),
                    pinned: self.pinned_snap(panel.raw()),
                    report: self.report_snap(panel.raw(), cx),
                    editing: self.edits.editing(panel.raw()).map(|k| k.0),
                    deletion: self.deletion_snap(panel.raw(), cx),
                    unsent: self.held_snap(panel.raw()),
                    identity: self.identity_snap(panel.raw()),
                    completion: self.completion_snap(panel.raw()).map(Box::new),
                    vim: self.vim_state(panel, cx).map(Into::into),
                    command: self.command_snap(panel, cx).map(Box::new),
                    rooms: self.rooms_snap(panel.raw(), cx).map(Box::new),
                    emoji_picker: self.emoji_picker_snap(panel.raw(), cx).map(Box::new),
                    confirm: self.row_confirm_snap(panel.raw(), model),
                    send_as: ui
                        .and_then(|u| u.send_confirm.as_ref())
                        .filter(|_| self.long_ask(panel.raw()).is_none())
                        .map(|s| SendAsSnap {
                            send: s.name(),
                            text: send_as::question(s, &model.label, Reader::Tree),
                        }),
                    long_message: self.long_ask(panel.raw()).map(long_message::LongAsk::snap),
                    read_only: self.reads_only(panel),
                    paste: self.paste_question(Reader::Tree, panel),
                    link: self.link_snap(panel.raw()),
                    poll: self.poll_draft_snap(panel.raw(), cx),
                    attachment: self.review_snap(panel.raw(), cx).map(Box::new),
                    invite: self.invite_snap(panel.raw(), cx).map(Box::new),
                    failed_invites: self.failed_invites_snap(account, room),
                    offered_history: self.offered_history_snap(account, room),
                    lacking_keys: self.lacking_keys_snap(account, room),
                    invitation: self.invitation_snap(account, room).map(Box::new),
                    put_out: self.put_out_snap(account, room),
                    leaving: self.leaving_snap(panel.raw(), cx).map(Box::new),
                    members: self
                        .sidebar_on(panel.raw(), SidebarList::Members)
                        .then(|| self.sidebar_model(panel, cx))
                        .flatten()
                        .map(Box::new),
                    threads: self
                        .sidebar_on(panel.raw(), SidebarList::Threads)
                        .then(|| self.thread_list_model(panel, account, room))
                        .flatten()
                        .map(Box::new),
                })
            }
            PanelKind::Settings(of) => self.settings_model(panel.raw(), of, cx),
            PanelKind::SpaceBrowser(context) => self.browser_model(context, cx),
            PanelKind::Thread(..) | PanelKind::ThreadList(..) => self.thread_model(panel, cx),
            PanelKind::Event(_, _, focus) => self.focused_model(panel.raw(), focus, cx),
            PanelKind::Members(..) => self.members_model(panel, cx),
            PanelKind::Manage(account, room) => self.manage_model(panel.raw(), account, room, cx),
            PanelKind::Several(_, context) => self.several_model(context),
            PanelKind::Search(..) => self.search_model(panel, cx),
            PanelKind::RoomInfo(account, room) => self.room_info_model(account, room),
            PanelKind::Person(..) => self.person_model(panel, cx),
            PanelKind::Verification(_) => {
                self.verification_model(panel).map(ModelSnap::Verification)
            }
            PanelKind::Source(_, _, context) => self.source_model(context),
            PanelKind::View(ViewKind::AccountManager) => Some(ModelSnap::AccountManager(
                self.manager_snap(panel.raw(), cx),
            )),
            PanelKind::View(ViewKind::NewTab) => self.new_tab_model(panel, cx),
            PanelKind::View(ViewKind::Features) => Some(ModelSnap::Features {
                rows: self
                    .live_accounts()
                    .into_iter()
                    .flat_map(|i| {
                        self.features.lines(i, cx).into_iter().map(move |l| {
                            crate::snapshot::FeatureRowSnap {
                                account: i + 1,
                                module: l.module,
                                active: l.resolution.map(|r| r.active),
                                reason: crate::features::diagnostics::reason_code(l.resolution),
                                services: l.services,
                            }
                        })
                    })
                    .collect(),
            }),
            PanelKind::View(ViewKind::Log) => self.log_model(panel.raw(), cx),
            PanelKind::View(ViewKind::Notifications) => {
                Some(ModelSnap::Inbox(self.inbox_snap(panel.raw(), cx)))
            }
            PanelKind::View(ViewKind::PrivacyDashboard) => {
                Some(ModelSnap::Privacy(self.privacy_snap()))
            }
            PanelKind::View(ViewKind::Tasks) => Some(ModelSnap::Tasks(self.tasks_snap())),
            PanelKind::View(ViewKind::ThemeEditor) => {
                Some(ModelSnap::ThemeEditor(self.theme_editor_snap(cx)))
            }
            PanelKind::View(ViewKind::NetworkMap) => {
                Some(ModelSnap::NetworkMap(self.network_map_snap()))
            }
            PanelKind::View(_) | PanelKind::Kept(_) => None,
        }
    }

    fn snap_node(&self, id: NodeId, cx: &gpui::App) -> Option<NodeSnap> {
        Some(match self.layout.node(id)? {
            NodeView::Split {
                axis,
                children,
                weights,
            } => NodeSnap::Split {
                id: node_name(id),
                axis: match axis {
                    Axis::Horizontal => "horizontal",
                    Axis::Vertical => "vertical",
                },
                weights,
                children: children
                    .into_iter()
                    .filter_map(|c| self.snap_node(c, cx))
                    .collect(),
            },
            NodeView::TabGroup {
                panels,
                active,
                collapsed,
            } => NodeSnap::TabGroup {
                id: node_name(id),
                panels: panels
                    .into_iter()
                    .map(|p| (p, self.panel_marks(p)))
                    .map(|(p, marks)| PanelSnap {
                        id: p.raw(),
                        view: self.panel_view_name(p),
                        label: self.panel_title(p),
                        plain_label: matches!(
                            self.panel_kind(p),
                            PanelKind::View(_) | PanelKind::Kept(_)
                        ),
                        preview: self.gives_way(p),
                        unread: marks.unread,
                        mentions: marks.mentions,
                        model: self.panel_model(p, cx),
                    })
                    .collect(),
                active,
                collapsed,
            },
        })
    }

    /// Node `id` and what is in it, `within` a split of that axis or as the
    /// root of what is drawn.
    fn render_node(
        &mut self,
        id: NodeId,
        within: Option<Axis>,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        match self.layout.node(id) {
            Some(NodeView::Split {
                axis,
                children,
                weights,
            }) => {
                let strips = self.strips(&children, win);
                let split = div()
                    .flex()
                    .relative()
                    .size_full()
                    .id(SharedString::from(format!("split-{}", node_name(id))));
                let mut split = Self::split_drags(id, split, cx);
                split = match axis {
                    Axis::Horizontal => split.flex_row(),
                    Axis::Vertical => split.flex_col(),
                };
                let border = self.tokens.divider;
                let dividers = children.len().saturating_sub(1);
                let mut kids: Vec<AnyElement> = Vec::with_capacity(3 * children.len());
                // What the mouse drags lies over the children, so it comes
                // after them.
                let mut handles = Vec::with_capacity(dividers);
                let total = shares(&strips, &weights, children.len()).total;
                for (c, (child, w)) in children
                    .into_iter()
                    .zip(weights.iter().copied())
                    .enumerate()
                {
                    let strip = strips.get(c) == Some(&true);
                    // A divider between each child and the one before it.
                    if let Some(before) = c.checked_sub(1)
                        && let Some(&weight) = weights.get(before)
                    {
                        kids.push(self.render_divider(id, axis, before, weight));
                        // A strip has no size of its own to drag.
                        if !strip && strips.get(before) == Some(&false) {
                            let shares = shares(&strips, &weights, c);
                            handles
                                .push(self.divider_handle(id, axis, before, shares, dividers, cx));
                        }
                    }
                    // EX-1: the weight becomes a flex fraction; the integer
                    // geometry, not pixels, decides adjacency.
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "weights sum to at most 10 000, exact in f32"
                    )]
                    let share = relative(w as f32 / total as f32);
                    let cell = div().flex().overflow_hidden().border_color(border);
                    // A collapsed group is a strip as thick as a tab bar, and
                    // the others share what it leaves by their weights.
                    let cell = match (axis, strip) {
                        (Axis::Horizontal, false) => cell.h_full().w(share),
                        (Axis::Vertical, false) => cell.w_full().h(share),
                        (Axis::Horizontal, true) => cell.h_full().flex_none().w(scaled(TAB_BAR)),
                        (Axis::Vertical, true) => cell.w_full().flex_none().h(scaled(TAB_BAR)),
                    };
                    kids.push(
                        cell.child(self.render_node(child, Some(axis), win, cx))
                            .into_any_element(),
                    );
                }
                split.children(kids).children(handles).into_any_element()
            }
            Some(NodeView::TabGroup {
                panels,
                active,
                collapsed: _,
            }) => self.render_group(id, (&panels, active), within, win, cx),
            None => div().into_any_element(),
        }
    }

    /// A tab group's name to a reader: its place among the window's groups,
    /// in the layout's order, where there are several.
    fn group_label(&self, id: NodeId) -> String {
        let panels = self.layout.panels().into_iter();
        let mut groups: Vec<NodeId> = panels.filter_map(|p| self.layout.group_of(p)).collect();
        groups.dedup();
        match groups.iter().position(|group| *group == id) {
            Some(at) if groups.len() > 1 => format!("Tab group {} of {}", at + 1, groups.len()),
            _ => "Tab group".to_owned(),
        }
    }

    /// A tab group, as a card of its own where panels have gaps between them.
    fn render_group(
        &mut self,
        id: NodeId,
        shown: (&[PanelId], usize),
        within: Option<Axis>,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let group = self.render_group_itself(id, shown, within, win, cx);
        let stands = self.group_stands(id);
        // Alone on a card, it keeps a gap of its own round it (D1223).
        let floats = stands == Stands::Floating && shape::gap().is_none();
        if !self.stands_apart(id) {
            return group;
        }
        if floats {
            let t = &self.tokens;
            let through = self.shows_through(id);
            let around = if through {
                t.through(Place::Bars, t.background)
            } else {
                t.background
            };
            let edge = || div().absolute().bg(around);
            let gap = scaled(FLOATING);
            return div()
                .relative()
                .size_full()
                .p(gap)
                .child(edge().top_0().left_0().right_0().h(gap))
                .child(edge().bottom_0().left_0().right_0().h(gap))
                .child(edge().top(gap).bottom(gap).left_0().w(gap))
                .child(edge().top(gap).bottom(gap).right_0().w(gap))
                .child(
                    div()
                        .relative()
                        .size_full()
                        .overflow_hidden()
                        .child(group)
                        .child(shape::card(Some(around))),
                )
                .into_any_element();
        }
        // Beside other panels the corners are as the gaps are, and in a dock
        // over the centre bare where that shows through.
        let behind = match (self.shows_through(id), self.lies_beside(id)) {
            (true, true) => self.in_gaps(),
            (true, false) => None,
            (false, _) => Some(self.tokens.background),
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(group)
            .child(shape::card(behind))
            .when(self.lies_beside(id), |d| {
                d.child(shape::marks_card(&self.cards))
            })
            .into_any_element()
    }

    fn render_group_itself(
        &mut self,
        id: NodeId,
        (panels, active): (&[PanelId], usize),
        within: Option<Axis>,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let drawn = self.layout.draw_state(id, win.0, win.1);
        let group_name = node_name(id);
        if drawn == Drawn::Hidden {
            return div().into_any_element();
        }
        let mut group = div()
            .id(SharedString::from(format!("group-{group_name}")))
            .role(Role::Group)
            .aria_label(self.group_label(id))
            .accessibility_id(format!("kyubi.group.{group_name}"))
            .key_context("TabGroup")
            .relative()
            .child(self.group_target(id))
            .flex()
            .flex_col()
            .size_full()
            // The focused group's frame (D117) is one solid pixel in a
            // quiet colour (D141): on the group's own edge, where the
            // navigator's target beacon of the mockup stands inside it,
            // dashed, wider and in another colour.
            .border(FRAME)
            .border_color(self.group_frame(id, panels.get(active).copied()))
            .when(self.stands_apart(id), |d| d.rounded(RADIUS_PANEL))
            .debug_selector(|| format!("group-{}", node_name(id)))
            .when(self.drags_group(panels), |d| {
                d.opacity(drag::SOURCE_OPACITY)
            });
        let veil = self.veil(id);
        if drawn == Drawn::Strip {
            return group
                .children(self.render_strip(id, panels, active, within))
                .children(veil)
                .into_any_element();
        }
        group = group.child(self.render_tabs(id, panels, active, cx));
        if let Some(panel) = panels.get(active).copied() {
            let kind = self.panel_kind(panel);
            let view = self.panel_view_name(panel);
            let key_context = match kind {
                // The last thing asked answers first: every other question
                // and dialog of the panel waits behind it.
                PanelKind::Timeline(..) if self.paste_asking(panel) => "Timeline paste_asking",
                PanelKind::Thread(..) if self.paste_asking(panel) => "ThreadPanel paste_asking",
                // Before a room is left, its question alone takes keys.
                _ if self.membership.question(panel.raw()).is_some() => "LeavingRoom",
                _ if self.room_commands.asks(panel.raw()) => "RoomsQuestion",
                _ if self.acting.question(panel.raw()).is_some() => {
                    self.acting.key_context(panel.raw())
                }
                _ if self.deleting.question(panel.raw()).is_some() => "DeletingMessages",
                _ if self.knocking.question(panel.raw()).is_some() => "KnockQuestion",
                _ if self.share_history.question(panel.raw()).is_some() => "SharingHistory",
                PanelKind::Timeline(account, room) if self.request_ended(account, room) => {
                    "Invitation request_ended"
                }
                PanelKind::Timeline(account, room) if self.not_joined_yet(account, room) => {
                    "Invitation"
                }
                PanelKind::View(ViewKind::AccountManager) if self.exits_shown(panel.raw()) => {
                    "VpnExits"
                }
                PanelKind::View(ViewKind::AccountManager) if self.removing(panel.raw()) => {
                    "AccountManager removing"
                }
                PanelKind::View(ViewKind::AccountManager) if self.renaming(panel.raw()) => {
                    "AccountManager renaming"
                }
                PanelKind::View(ViewKind::AccountManager) if self.deciding(panel.raw()) => {
                    "AccountManager deciding"
                }
                PanelKind::View(ViewKind::AccountManager)
                    if self.changing_connection(panel.raw()) =>
                {
                    "AccountManager connecting"
                }
                PanelKind::View(ViewKind::AccountManager) if self.listing_devices(panel.raw()) => {
                    "AccountManager devices"
                }
                PanelKind::View(ViewKind::AccountManager) if self.login_page_shown(panel.raw()) => {
                    "AccountManager adding login_page"
                }
                PanelKind::View(ViewKind::AccountManager) if self.adding_account(panel.raw()) => {
                    "AccountManager adding"
                }
                PanelKind::View(ViewKind::Navigator) if self.creating() => {
                    "Navigation NavigatorDialog"
                }
                PanelKind::View(ViewKind::Navigator) => {
                    match (self.entries_ticked(), self.latest_card_open()) {
                        (false, false) => ViewKind::Navigator.key_context(),
                        (true, false) => "Navigation Navigator ticked",
                        (false, true) => "Navigation Navigator reactions_open",
                        (true, true) => "Navigation Navigator ticked reactions_open",
                    }
                }
                PanelKind::View(ViewKind::Log) => self.log_key_context(panel.raw()),
                PanelKind::View(ViewKind::ThemeEditor) => self.theme_key_context(),
                PanelKind::View(ViewKind::NetworkMap) => self.network_map_key_context(),
                // Its question alone takes keys.
                PanelKind::View(ViewKind::Notifications) if self.inbox.asking.is_some() => {
                    "MarkingAllRead"
                }
                PanelKind::View(ViewKind::Notifications)
                    if self.inbox.tab() == kyubi_core::inbox::Tab::Invites =>
                {
                    "Notifications Invites"
                }
                PanelKind::View(ViewKind::Notifications)
                    if self.inbox.tab() == kyubi_core::inbox::Tab::Requests =>
                {
                    "Notifications Requests"
                }
                PanelKind::View(kind) => kind.key_context(),
                PanelKind::Timeline(..) if self.edits.is_asking(panel.raw()) => "Timeline deleting",
                PanelKind::Thread(..) if self.edits.is_asking(panel.raw()) => {
                    "ThreadPanel deleting"
                }
                PanelKind::Timeline(..) if self.row_confirming(panel.raw()) => {
                    "Timeline confirming"
                }
                PanelKind::Thread(..) if self.row_confirming(panel.raw()) => {
                    "ThreadPanel confirming"
                }
                PanelKind::Timeline(..) if self.long_ask(panel.raw()).is_some() => {
                    "Timeline send_confirming long_asking"
                }
                PanelKind::Timeline(..)
                    if self
                        .timeline_ui
                        .get(&panel.raw())
                        .is_some_and(|u| u.send_confirm.is_some()) =>
                {
                    "Timeline send_confirming"
                }
                PanelKind::Timeline(..) if self.link_asking(panel.raw()) => self.link_context(
                    [
                        "Timeline link_asking",
                        "Timeline link_asking link_browsers",
                        "Timeline link_asking link_copied",
                    ],
                    panel.raw(),
                ),
                PanelKind::Timeline(..) if self.identity_asking(panel.raw()) => {
                    "Timeline dialog_open identity_blocking"
                }
                PanelKind::Timeline(..) if self.dialog_open(panel.raw()) => "Timeline dialog_open",
                PanelKind::Timeline(..) if self.topics.is_open(panel.raw()) => {
                    "Timeline topic_open"
                }
                PanelKind::Timeline(..) if self.card_open(panel.raw()) => "Timeline reactions_open",
                PanelKind::Timeline(..) if self.messages_ticked(panel.raw()) => "Timeline ticked",
                PanelKind::Timeline(..) => "Timeline",
                PanelKind::Settings(_) if self.asks_room_reset(panel.raw()) => {
                    "SettingsEditor resetting"
                }
                PanelKind::Settings(_) if self.choosing_setting(panel.raw()) => {
                    "SettingsEditor choosing"
                }
                PanelKind::Settings(of) if self.text_is_open(panel.raw(), of, cx) => {
                    "SettingsEditor text_open"
                }
                PanelKind::Settings(_) => ViewKind::Settings.key_context(),
                PanelKind::SpaceBrowser(context) => self
                    .browsers
                    .get(&context)
                    .map_or("Navigation SpaceBrowser", BrowserUi::key_context),
                PanelKind::Event(_, _, focus)
                    if self.focused.preview(focus).is_some() && !self.link_asking(panel.raw()) =>
                {
                    "EventPanel previewing"
                }
                PanelKind::Thread(..) if self.long_ask(panel.raw()).is_some() => {
                    "ThreadPanel send_confirming long_asking"
                }
                PanelKind::Thread(..) if self.thread_send_confirming(panel.raw()) => {
                    "ThreadPanel send_confirming"
                }
                PanelKind::Thread(..) if self.link_asking(panel.raw()) => self.link_context(
                    [
                        "ThreadPanel link_asking",
                        "ThreadPanel link_asking link_browsers",
                        "ThreadPanel link_asking link_copied",
                    ],
                    panel.raw(),
                ),
                PanelKind::Thread(..) if self.identity_asking(panel.raw()) => {
                    "ThreadPanel dialog_open identity_blocking"
                }
                PanelKind::Thread(..) if self.dialog_open(panel.raw()) => "ThreadPanel dialog_open",
                PanelKind::Thread(..) if self.card_open(panel.raw()) => {
                    "ThreadPanel reactions_open"
                }
                PanelKind::Thread(..) if self.messages_ticked(panel.raw()) => "ThreadPanel ticked",
                PanelKind::Thread(..) => "ThreadPanel",
                PanelKind::ThreadList(..) => "Navigation ThreadList",
                PanelKind::Event(..) if self.link_asking(panel.raw()) => self.link_context(
                    [
                        "EventPanel link_asking",
                        "EventPanel link_asking link_browsers",
                        "EventPanel link_asking link_copied",
                    ],
                    panel.raw(),
                ),
                PanelKind::Event(..) => "EventPanel",
                PanelKind::Members(..) => self.members_key_context(panel.raw()),
                PanelKind::Manage(..) if self.link_asking(panel.raw()) => self.link_context(
                    [
                        "Manage link_asking",
                        "Manage link_asking link_browsers",
                        "Manage link_asking link_copied",
                    ],
                    panel.raw(),
                ),
                PanelKind::Manage(..) if self.manage.upgrade_asks(panel.raw()) => {
                    "Manage manage_asking manage_upgrading"
                }
                PanelKind::Manage(..) if self.manage.asking(panel.raw()) => "Manage manage_asking",
                PanelKind::Manage(..) if self.manage.busy(panel.raw()) => "Manage manage_saving",
                PanelKind::Manage(..) => "Manage",
                PanelKind::Search(..) if self.search_asks_depth(panel.raw()) => {
                    "Navigation MessageSearch depth_asking"
                }
                PanelKind::Several(_, context) => self.several_context(context),
                PanelKind::Search(..) => "Navigation MessageSearch",
                PanelKind::RoomInfo(..) if self.link_asking(panel.raw()) => self.link_context(
                    [
                        "Navigation RoomInfo link_asking",
                        "Navigation RoomInfo link_asking link_browsers",
                        "Navigation RoomInfo link_asking link_copied",
                    ],
                    panel.raw(),
                ),
                PanelKind::RoomInfo(..) => "Navigation RoomInfo",
                PanelKind::Person(..) if self.person_chat_asking(panel.raw()) => {
                    "Navigation Person chat_asking"
                }
                PanelKind::Person(..) if self.person_block_asking(panel.raw()) => {
                    "Navigation Person block_asking"
                }
                PanelKind::Person(..) => "Navigation Person",
                PanelKind::Verification(account) => self.verification_key_context(account),
                PanelKind::Source(..) => source::SOURCE_CONTEXT,
                PanelKind::Kept(_) => "KeptPanel",
            };
            let handle = self.handle_for(panel, cx);
            let body = div()
                .id(SharedString::from(format!("panel-{}", panel.raw())))
                .role(Role::TabPanel)
                .aria_label(self.panel_title(panel))
                .accessibility_id(format!("kyubi.panel.{view}.{}", panel.raw()))
                .key_context(
                    gpui::KeyContext::parse(&format!("Panel view={view} {key_context}"))
                        .unwrap_or_default(),
                )
                .track_focus(&handle)
                // Where a completed hint inside the panel focuses it, as a
                // press there does (D122).
                .relative()
                .child(self.panel_area(panel))
                .flex()
                .flex_col()
                // The navigator, the inbox, the background tasks, a timeline, a
                // thread, the members, a search, a room's info, a person, the
                // settings and a space's rooms run to the panel's edges.
                .when(
                    !matches!(
                        kind,
                        PanelKind::View(
                            ViewKind::Navigator
                                | ViewKind::Notifications
                                | ViewKind::PrivacyDashboard
                                | ViewKind::Tasks
                                | ViewKind::ThemeEditor
                                | ViewKind::NetworkMap
                        ) | PanelKind::Timeline(..)
                            | PanelKind::Thread(..)
                            | PanelKind::ThreadList(..)
                            | PanelKind::Members(..)
                            | PanelKind::Manage(..)
                            | PanelKind::Several(..)
                            | PanelKind::Search(..)
                            | PanelKind::RoomInfo(..)
                            | PanelKind::Person(..)
                            | PanelKind::Settings(_)
                            | PanelKind::SpaceBrowser(_)
                    ),
                    |d| d.gap_1().p_3(),
                )
                .flex_grow(1.)
                .min_h_0()
                .min_w_0()
                .map(|d| {
                    let place = self.place_of(panel);
                    let at = self.corners_of(panel);
                    let navigator = kind == PanelKind::View(ViewKind::Navigator);
                    if navigator && !t.made.is_solid(place) {
                        // It paints its own grounds.
                        d
                    } else {
                        d.in_corner(at)
                            .bg(t.through(place, t.surface))
                            .children(t.grain(place, at))
                    }
                })
                .shows(Token::Surface)
                .text_color(t.text)
                // A press anywhere in a panel focuses it, as `ctrl-w` and a
                // direction do; what is under the pointer then acts.
                .capture_any_mouse_down(cx.listener(move |this, _, w, cx| {
                    if this.layout.focused_panel() != panel {
                        this.activate_panel(panel.raw(), w, cx);
                    }
                    cx.defer_in(w, move |this, w, cx| this.after_press(panel, w, cx));
                }))
                // Before the field that has the focus takes them.
                .capture_action(cx.listener(move |this, _: &input::Copy, w, cx| {
                    this.field_copies(panel, false, w, cx);
                }))
                .capture_action(cx.listener(move |this, _: &input::Cut, w, cx| {
                    this.field_copies(panel, true, w, cx);
                }))
                .capture_action(cx.listener(move |this, _: &Paste, w, cx| {
                    this.field_pastes(panel, w, cx);
                }))
                .on_action(cx.listener(move |this, a: &composer::Send, w, cx| {
                    this.enter_from(panel, a.secondary, w, cx);
                }))
                .on_action(cx.listener(move |this, _: &composer::Leave, w, cx| {
                    this.escape_from(panel, w, cx);
                }))
                .on_action(cx.listener(move |this, _: &composer::Cancel, w, cx| {
                    this.cancel_from(panel, w, cx);
                }))
                .on_action(cx.listener(move |this, _: &composer::Up, w, cx| {
                    this.up_from_composer(panel, w, cx);
                }))
                .on_action(cx.listener(move |this, _: &composer::LeaveDown, w, cx| {
                    this.leave_composer(panel, Step::Next, w, cx);
                }))
                .on_action(cx.listener(move |this, _: &composer::LeaveUp, w, cx| {
                    this.leave_composer(panel, Step::Prev, w, cx);
                }))
                .when(Self::has_modes(cx), |d| {
                    d.on_action(cx.listener(move |this, a: &vim_actions::Press, w, cx| {
                        this.vim_press(panel, a, w, cx);
                    }))
                })
                // What no binding took, before the field types it.
                .on_key_down(cx.listener(move |this, event, w, cx| {
                    if this.vim_key_down(panel, event, w, cx) {
                        cx.stop_propagation();
                    }
                }))
                // Before the composer's own paste, which knows only text.
                .capture_action(cx.listener(move |this, _: &Paste, w, cx| {
                    if this.has_a_composers_keys(panel, w, cx)
                        && (this.paste_attachment(panel, w, cx)
                            || this.paste_formatted(panel, w, cx))
                    {
                        cx.stop_propagation();
                    }
                }))
                .on_action(cx.listener(|this, _: &composer::NextCompletion, _, cx| {
                    this.step_completion(MenuStep::Next, cx);
                }))
                .on_action(cx.listener(|this, _: &composer::PrevCompletion, _, cx| {
                    this.step_completion(MenuStep::Previous, cx);
                }))
                .on_action(cx.listener(|this, _: &composer::PickEmoji, w, cx| {
                    this.pick_emoji(w, cx);
                }))
                .on_action(
                    cx.listener(move |this, _: &composer::ToggleReplyBell, _, cx| {
                        this.toggle_reply_bell(panel, cx);
                    }),
                )
                .on_action(cx.listener(move |this, _: &composer::GoToReplied, w, cx| {
                    this.go_to_answered(panel, w, cx);
                }))
                .on_action(cx.listener(move |this, _: &composer::CancelReply, w, cx| {
                    this.end_reply(panel, w, cx);
                }))
                .on_action(cx.listener(|this, _: &composer::PickSticker, w, cx| {
                    this.pick_sticker(w, cx);
                }))
                .on_action(cx.listener(move |this, _: &composer::TogglePoll, w, cx| {
                    this.toggle_poll(panel, w, cx);
                }))
                .on_action(
                    cx.listener(move |this, _: &composer::SuggestSpelling, w, cx| {
                        this.suggest_spelling(panel, w, cx);
                    }),
                )
                .on_action(
                    cx.listener(move |this, _: &composer::NextMisspelling, w, cx| {
                        this.step_misspelling(panel, true, w, cx);
                    }),
                )
                .on_action(
                    cx.listener(move |this, _: &composer::PreviousMisspelling, w, cx| {
                        this.step_misspelling(panel, false, w, cx);
                    }),
                )
                .on_action(
                    cx.listener(move |this, _: &composer::AddToDictionary, w, cx| {
                        this.add_to_dictionary(panel, w, cx);
                    }),
                )
                .on_action(
                    cx.listener(move |this, a: &composer::UseSuggestion, w, cx| {
                        this.use_suggestion(panel, a.place, w, cx);
                    }),
                )
                .on_action(
                    cx.listener(move |this, _: &composer::OpenDictionary, w, cx| {
                        this.open_own_words(panel, w, cx);
                    }),
                )
                .on_action(
                    cx.listener(move |this, _: &dictionary_actions::Save, w, cx| {
                        this.save_own_words(panel, w, cx);
                    }),
                )
                .on_action(
                    cx.listener(move |this, _: &dictionary_actions::Close, w, cx| {
                        this.close_own_words(panel, w, cx);
                    }),
                )
                .on_action(cx.listener(|this, _: &composer::Complete, w, cx| {
                    this.complete(w, cx);
                }))
                .on_action(cx.listener(|this, _: &composer::StartCommand, w, cx| {
                    this.start_command(w, cx);
                }))
                .on_action(cx.listener(|this, a: &composer::RunCommand, w, cx| {
                    this.run_line(&a.line, w, cx);
                }))
                .on_action(cx.listener(|this, a: &composer::Accept, w, cx| {
                    // A menu's places count from 1, the core's from 0; 0 is
                    // no place.
                    let entry = a.entry.map(|n| n.checked_sub(1).unwrap_or(usize::MAX));
                    this.accept_completion(entry, w, cx);
                }))
                .on_action(cx.listener(move |this, a: &composer::Attach, w, cx| {
                    this.attach(panel, a.path.clone(), w, cx);
                }));
            let body = Self::drop_body(id, body, cx).children(self.render_rests(panel, view));
            // The handlers of the modules active for a timeline's (account,
            // room): an inactive module's actions have none here, so they
            // drop out of the palette (features-and-mscs.md, Actions). The
            // spaces module's go on space browsers and the navigator.
            let body = match kind {
                PanelKind::Timeline(account, room)
                | PanelKind::Thread(account, room, _)
                | PanelKind::ThreadList(account, room) => {
                    self.install_room_actions(body, account, room, panel.raw(), cx)
                }
                PanelKind::View(ViewKind::Navigator) => {
                    let body = self.install_space_actions(body, kind, panel.raw(), cx);
                    self.install_navigator_reports(body, panel.raw(), cx)
                }
                PanelKind::Members(account, _) | PanelKind::Person(account, _) => {
                    self.install_member_reports(body, account, panel.raw(), cx)
                }
                _ => self.install_space_actions(body, kind, panel.raw(), cx),
            };
            let body = match kind {
                PanelKind::View(ViewKind::Navigator) => {
                    body.child(self.render_navigator(panel, cx))
                }
                PanelKind::View(ViewKind::AccountManager) => {
                    body.child(self.render_account_manager(panel, cx))
                }
                PanelKind::View(ViewKind::NewTab) => body.child(self.render_new_tab(panel, cx)),
                PanelKind::View(ViewKind::Notifications) => {
                    body.child(self.render_inbox(panel, cx))
                }
                PanelKind::View(ViewKind::PrivacyDashboard) => {
                    body.child(self.render_privacy(panel))
                }
                PanelKind::View(ViewKind::Tasks) => body
                    .child(self.render_tasks(panel, cx))
                    .children(self.render_rooms_question(panel.raw(), view)),
                PanelKind::View(ViewKind::ThemeEditor) => {
                    body.child(self.render_theme_editor(panel, cx))
                }
                PanelKind::View(ViewKind::NetworkMap) => {
                    body.child(self.render_network_map(panel, cx))
                }
                PanelKind::View(ViewKind::Features) if !self.live_accounts().is_empty() => {
                    body.child(self.render_features(panel, cx))
                }
                PanelKind::Timeline(account, room) => {
                    body.child(self.render_timeline(panel, account, room, cx))
                }
                PanelKind::Settings(of) => body.child(self.render_settings(panel, of, cx)),
                PanelKind::SpaceBrowser(context) => {
                    body.child(self.render_space_browser(panel, context, cx))
                }
                PanelKind::Thread(account, room, thread) => {
                    body.child(self.render_thread(panel, account, room, thread, cx))
                }
                PanelKind::ThreadList(account, room) => {
                    body.child(self.render_thread_list(panel, account, room, cx))
                }
                PanelKind::Event(_, _, focus) => body.child(self.render_focused(panel, focus, cx)),
                PanelKind::Members(account, room) => {
                    body.child(self.render_members(panel, account, room, cx))
                }
                PanelKind::Manage(account, room) => {
                    body.child(self.render_manage(panel, account, room, cx))
                }
                PanelKind::Search(..) => body.child(self.render_search(panel, cx)),
                PanelKind::Several(_, context) => {
                    body.child(self.render_several(panel, context, cx))
                }
                PanelKind::RoomInfo(account, room) => {
                    body.child(self.render_room_info(panel, account, room, cx))
                }
                PanelKind::Person(account, person) => {
                    body.child(self.render_person(panel, account, person, cx))
                }
                PanelKind::Verification(account) => {
                    body.child(self.render_verification(panel, account, cx))
                }
                PanelKind::Source(_, _, context) => {
                    body.child(self.render_source_panel(panel.raw(), context))
                }
                PanelKind::View(ViewKind::Log) if cx.has_global::<crate::logs::LogRingGlobal>() => {
                    body.child(self.render_log_panel(panel.raw(), cx))
                }
                PanelKind::Kept(context) => {
                    let p = panel.raw();
                    body.children(
                        self.kept_lines(context)
                            .iter()
                            .enumerate()
                            .map(|(i, line)| {
                                div()
                                    .id(SharedString::from(format!("empty-{p}-{i}")))
                                    .role(if i == 0 {
                                        Role::Heading
                                    } else {
                                        Role::Paragraph
                                    })
                                    .aria_label(*line)
                                    .when(i == 0, gpui::Styled::text_lg)
                                    .when(i > 0, |d| d.text_color(t.text_muted).text_sm())
                                    .child(*line)
                            }),
                    )
                }
                PanelKind::View(kind) => {
                    let p = panel.raw();
                    let start = kind == ViewKind::Start;
                    if start {
                        return group
                            .child(
                                body.child(self.render_start(p, kind.empty_state()))
                                    .children(self.render_landing(id)),
                            )
                            .into_any_element();
                    }
                    body.children(kind.empty_state().iter().enumerate().map(|(i, line)| {
                        div()
                            .id(SharedString::from(format!("empty-{p}-{i}")))
                            .role(if i == 0 {
                                Role::Heading
                            } else {
                                Role::Paragraph
                            })
                            .aria_label(*line)
                            .when(i == 0, gpui::Styled::text_lg)
                            .when(i > 0, |d| d.text_color(t.text_muted).text_sm())
                            .child(*line)
                    }))
                }
            };
            // A timeline and a thread draw the question over their composer.
            let acting = match kind {
                PanelKind::Timeline(..) | PanelKind::Thread(..) => None,
                _ => self
                    .render_acting(panel.raw(), view, cx)
                    .or_else(|| self.render_deleting(panel.raw(), view, cx)),
            };
            let knock = match kind {
                PanelKind::Timeline(..) | PanelKind::Thread(..) => None,
                _ => self
                    .render_knock(panel.raw(), view)
                    .or_else(|| self.render_sharing(panel.raw(), view))
                    .or_else(|| self.render_invite(panel.raw(), view, cx)),
            };
            group = group.child(
                body.children(acting)
                    .children(knock)
                    .children(self.render_landing(id)),
            );
        }
        group.children(veil).into_any_element()
    }

    /// Account `account`'s marker (accounts-and-crypto.md, Account
    /// markers): a swatch beside `text`, so the marker never rests on colour
    /// (WCAG 2.2 SC 1.4.1). The swatch, and a strong marker's border, are in
    /// the account's identity colour where `account_marker` is on and its
    /// user ID known, and neutral otherwise; never in a colour from the
    /// account's place in the list (D140). Tabs, rail markers and
    /// entries pass the tag where one is set and the user ID otherwise
    /// ([`Self::marker_text`]); headers and the composer pass the ID.
    /// `ids` are the identifiers `text` may be, drawn in the monospace face
    /// (D123). In less room than it needs, the text is cut short.
    fn marker(&self, account: usize, text: &str, strong: bool, ids: &[&str]) -> gpui::Div {
        let t = &self.tokens;
        let colour = self.account_colour(identity::Element::AccountMarker, account);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px_1()
            .border(OUTLINE)
            .rounded(RADIUS_SMALL)
            .border_color(if strong { colour } else { t.divider })
            .text_color(if strong { t.text } else { t.text_muted })
            .child(
                div()
                    .flex_none()
                    .size_2()
                    .rounded(RADIUS_SMALL)
                    .bg(colour)
                    .debug_selector(|| format!("marker-{account}-swatch")),
            )
            .child(navigator_view::id_line(
                text.to_owned(),
                ids,
                ids.contains(&text),
            ))
    }

    /// The marks of [`Self::crypto_marks`] for an accessible label: each
    /// after a comma, or nothing.
    fn crypto_marks_label(&self, account: usize) -> String {
        self.verification
            .marks(account)
            .into_iter()
            .fold(String::new(), |mut label, m| {
                label.push_str(", ");
                label.push_str(m.text());
                label
            })
    }

    /// What a short marker says: the tag where one is set, the account's
    /// name otherwise.
    fn marker_text(reader: Reader, account: &AccountModel) -> String {
        account
            .marker
            .tag
            .clone()
            .unwrap_or_else(|| account.name(reader).to_owned())
    }

    /// The Labs view: each live account's modules, with why each is active
    /// or not and its services' last statuses.
    fn render_features(&self, panel: PanelId, cx: &gpui::App) -> AnyElement {
        let accounts: Vec<crate::features::diagnostics::AccountLines<'_>> = self
            .live_accounts()
            .into_iter()
            .filter_map(|i| {
                let model = self.accounts.get(i)?;
                Some(crate::features::diagnostics::AccountLines {
                    account: i + 1,
                    label: &model.label,
                    drawn: model.drawn_name(),
                    drawn_is_id: model.drawn_id().is_some(),
                    lines: self.features.lines(i, cx),
                })
            })
            .collect();
        crate::features::diagnostics::render(&accounts, panel.raw(), self.page_width, &self.tokens)
    }

    /// The account manager: each account with its name and state.
    fn render_account_manager(&self, panel: PanelId, cx: &gpui::App) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        if let Some(exits) = self.render_exits(p, cx) {
            return scrolled(
                format!("manager-{p}-exits-scroll"),
                div().size_full().min_h_0(),
                exits,
            )
            .past_inset()
            .into_any_element();
        }
        let selected = self.manager_selection(p);
        let live = self.live_accounts();
        // One list has the keys: the devices, once there are any.
        let sheet = self.account_page.devices.get(&p);
        let devices = self.listing_devices(p) && sheet.is_some_and(|s| s.selection().is_some());
        let list = div()
            .id(SharedString::from(format!("accounts-{p}")))
            .role(Role::List)
            .aria_label("Accounts")
            .flex()
            .flex_col()
            .children(live.iter().enumerate().filter_map(|(place, &i)| {
                let a = self.accounts.get(i)?;
                let state = match a.state {
                    AccountState::Syncing => "syncing",
                    state => status_bar::state_words(state),
                };
                let chosen = selected == Some(i);
                let marks = self.crypto_marks_label(i);
                Some(
                    div()
                        .id(SharedString::from(format!("account-{p}-{i}")))
                        .role(Role::ListItem)
                        .aria_label(format!("{}, {state}{marks}", a.label))
                        .map(|d| {
                            if devices {
                                d.aria_selected(chosen)
                            } else {
                                d.keys_on(chosen)
                            }
                        })
                        .aria_position_in_set(place + 1)
                        .aria_size_of_set(live.len())
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(10.))
                        .px(scaled(8.))
                        .py(spaced(6.))
                        .rounded(crate::theme::RADIUS_CONTROL)
                        .when(chosen, |d| d.bg(t.selection))
                        .selectable(
                            format!("kyubi.panel.account_manager.{p}.entry.{}", i + 1),
                            Some(p),
                            Box::new(account_manager::manager_actions::Select { account: i + 1 }),
                        )
                        .menu_of(Subject::Account { account: i + 1 })
                        .child(
                            self.account_face(i, 28.)
                                .debug_selector(|| format!("account-{p}-{i}-avatar")),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(div().font_weight(gpui::FontWeight::SEMIBOLD).child(
                                    id_draw::name_or_id(a.drawn_name(), a.drawn_id().is_some()),
                                ))
                                .child(
                                    div()
                                        .text_size(scaled(11.5))
                                        .text_color(t.text_muted)
                                        .child(format!("{state}{marks}")),
                                ),
                        )
                        .child(div().flex_1())
                        .children(self.render_verify_button(p, i)),
                )
            }));
        let none = live.is_empty();
        let adding = self.adding_account(p);
        let asks = self.manager_asks(p);
        let heading = div()
            .id(SharedString::from(format!("no-accounts-{p}")))
            .role(Role::Heading)
            .aria_label("No accounts")
            .text_size(scaled(16.))
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child("No accounts");
        let add = account_manager::add_button(none);
        let add = self.answers(
            p,
            &format!("kyubi.panel.account_manager.{p}"),
            vec![add],
            &[],
        );
        let body = div()
            .id(SharedString::from(format!("manager-{p}")))
            .flex()
            .flex_col()
            .gap(scaled(12.))
            .when(!none, |d| d.child(list))
            .when(none && !adding, |d| d.child(heading))
            .when(!asks, |d| d.child(add))
            .children(
                (!asks && !devices)
                    .then(|| self.render_account_page(p, cx))
                    .flatten(),
            )
            .children(devices.then(|| self.render_devices(p, cx)).flatten())
            .children(self.render_rename_dialog(p))
            .children(self.render_removal_dialog(p))
            .children(self.render_connection_form(p, cx))
            .children(self.render_deed_dialog(p, cx))
            .children(self.render_add_form(p, cx));
        scrolled(
            format!("manager-{p}-scroll"),
            div().size_full().min_h_0(),
            body,
        )
        .past_inset()
        .into_any_element()
    }

    /// The picture behind the window, for what comes of asking for it.
    const fn behind(&mut self) -> &mut crate::theme::behind::BehindWindow {
        &mut self.behind
    }

    /// Which part of the window `panel` is, for how opaque it is (D1008).
    fn place_of(&self, panel: PanelId) -> Place {
        let Some(group) = self.layout.group_of(panel) else {
            return Place::Over;
        };
        let docked = self.layout.region_of(group) != Some(Region::Centre);
        let navigator = self.panel_kind(panel) == PanelKind::View(ViewKind::Navigator);
        if !self.lies_beside(group) {
            Place::Over
        } else if navigator && docked {
            Place::Navigator
        } else {
            Place::Panel
        }
    }

    /// The shade over the window while a dialog is open over it, where
    /// `appearance.shape.dialog_shade` asks for one. It takes no press: what
    /// one beside the dialog does is the dialog's to say.
    fn dialog_shade(&self) -> Option<gpui::Div> {
        let open = self.palette.is_some()
            || self.quiet.dialog.is_some()
            || self.room_picker.is_some()
            || self.layout_list.is_some();
        let shade = shape::dialog_shade().filter(|_| open)?;
        Some(
            div()
                .absolute()
                .inset_0()
                .bg(shade)
                .debug_selector(|| "dialog-shade".to_owned()),
        )
    }

    /// The ground in the gaps between panels, or `None` where nothing is
    /// painted there or one ground lies under everything.
    fn in_gaps(&self) -> Option<gpui::Hsla> {
        let made = self.tokens.made;
        if !made.is_through() || shape::gap().is_none() {
            return None;
        }
        self.tokens.in_gaps()
    }

    /// How tab group `group` stands in the window where it is the navigator
    /// alone in a dock beside the centre (D1223), and as every panel where it
    /// is anything else, as the core decides it (WC-7).
    pub(super) fn group_stands(&self, group: NodeId) -> Stands {
        let style = match shape::navigator_style() {
            NavigatorStyle::Panel => Stands::Panel,
            NavigatorStyle::Embedded => Stands::Embedded,
            NavigatorStyle::Floating => Stands::Floating,
        };
        let navigator = match self.layout.node(group) {
            Some(NodeView::TabGroup { panels, .. }) => match panels[..] {
                [only] => self.panel_kind(only) == PanelKind::View(ViewKind::Navigator),
                _ => false,
            },
            _ => false,
        };
        let group = Group {
            docked: self.layout.region_of(group) != Some(Region::Centre),
            over: !self.lies_beside(group),
            navigator,
        };
        window_chrome::stands(style, group)
    }

    /// Whether there is space round tab group `group`, which then is a card.
    pub(super) fn stands_apart(&self, group: NodeId) -> bool {
        window_chrome::apart(self.group_stands(group), shape::gap().is_some())
    }

    /// Whether tab group `group` is in the centre or in a dock beside it, and
    /// not in one that lies over it.
    fn lies_beside(&self, group: NodeId) -> bool {
        let (em, lines) = self.window_units;
        let docks = self.layout.dock_extents(em, lines);
        match self.layout.region_of(group) {
            Some(Region::Left) => !docks.left.overlay,
            Some(Region::Right) => !docks.right.overlay,
            Some(Region::Bottom) => !docks.bottom.overlay,
            Some(Region::Centre) => true,
            None => false,
        }
    }

    /// Whether something shows through group `group`: what is behind the
    /// window, or the centre under a dock that lies over it (D1133). Each
    /// panel in it then paints its own ground, and nothing lies under them.
    fn shows_through(&self, group: NodeId) -> bool {
        self.shows_through_dock(!self.lies_beside(group))
    }

    /// The same for a dock that lies `over` the centre, or beside it.
    fn shows_through_dock(&self, over: bool) -> bool {
        let made = self.tokens.made;
        if over {
            !made.is_solid(Place::Over)
        } else {
            made.is_through()
        }
    }

    /// `ground`, the background or the surface, as the tabs of group `group`,
    /// which shows `active`, and the line in their place have it.
    fn ground_in(&self, group: NodeId, active: Option<PanelId>, ground: gpui::Hsla) -> gpui::Hsla {
        let place = match active {
            Some(panel) => self.place_of(panel),
            None if self.lies_beside(group) => Place::Panel,
            None => Place::Over,
        };
        self.tokens.through(place, ground)
    }

    /// Dock `r` as the core draws it in a window of `win` text units
    /// (LT-23): beside the centre, over its edge, or not at all.
    fn render_dock(&mut self, r: Region, win: (u32, u32), cx: &mut Context<'_, Self>) -> DrawnDock {
        let extents = self.layout.dock_extents(win.0, win.1);
        let extent = match r {
            Region::Left => extents.left,
            Region::Right => extents.right,
            Region::Bottom => extents.bottom,
            Region::Centre => return DrawnDock::default(),
        };
        let size = extent.size;
        let Some(root) = self.layout.root(r).filter(|_| size > 0) else {
            return DrawnDock::default();
        };
        let tree = self.render_node(root, None, win, cx);
        let dock = div()
            .id(SharedString::from(format!("region-{}", region_name(r))))
            .debug_selector(|| format!("region-{}", region_name(r)))
            .role(Role::Group)
            .aria_label(match r {
                Region::Left => "Left dock",
                Region::Right => "Right dock",
                _ => "Bottom dock",
            })
            .accessibility_id(format!("kyubi.dock.{}", region_name(r)))
            .flex()
            .flex_shrink_0()
            .when(!self.shows_through_dock(extent.overlay), |d| {
                let gaps = shape::gap().is_some() && !extent.overlay;
                d.bg(if gaps {
                    self.tokens.background
                } else {
                    self.tokens.surface
                })
            });
        // EX-1: text units become rems.
        #[expect(
            clippy::cast_precision_loss,
            reason = "dock sizes are at most 120 text units, exact in f32"
        )]
        let dock = match r {
            Region::Bottom => dock.w_full().h(rems(size as f32 * dividers::LINE_REMS)),
            _ => dock.h_full().w(rems(size as f32)),
        };
        // An auto-hide dock, or one the window has no room for, lies over
        // the centre while it has the focus, and what is under it takes no
        // press.
        let dock = if extent.overlay {
            let over = dock
                .absolute()
                .occlude()
                .floats()
                .max_w_full()
                .max_h_full()
                .border_color(self.tokens.divider)
                .child(crate::paint::overlay_mark());
            match r {
                Region::Left => over.top_0().left_0().border_r(OUTLINE),
                Region::Right => over.top_0().right_0().border_l(OUTLINE),
                _ => over.bottom_0().left_0().border_t(OUTLINE),
            }
        } else {
            dock.relative()
        };
        let dock = Self::dock_drags(r, dock, cx);
        let edge = self.dock_handle(r);
        let drawn = Some(dock.child(tree).child(edge).into_any_element());
        if extent.overlay {
            DrawnDock {
                over: drawn,
                ..DrawnDock::default()
            }
        } else {
            DrawnDock {
                beside: drawn,
                ..DrawnDock::default()
            }
        }
    }
}

/// How a dock is drawn in one frame: at most one of the two.
#[derive(Default)]
struct DrawnDock {
    /// Beside the centre, taking room from it.
    beside: Option<AnyElement>,
    /// Over the edge of the centre.
    over: Option<AnyElement>,
}

/// What a timeline panel's list draws its rows by, counted once a frame.
struct DrawnRows<'a> {
    /// The frozen modules, whose renderers draw the rows the core timeline
    /// does not.
    modules: &'a Modules,
    /// The resolved `messages.timeline.unsupported_events`.
    setting: UnsupportedEvents,
    /// Each row's place among the rows drawn, and how many are drawn.
    positions: &'a (Vec<Option<usize>>, usize),
    /// What draws each row, and how its change stands in its run (D1030).
    stood: &'a [changes::Stood],
    /// How each row stands among its sender's messages (D264).
    runs: &'a [runs::Run],
}

/// `index.generation`, the form snapshots use for a node.
pub fn node_name(id: NodeId) -> String {
    format!("{}.{}", id.index(), id.generation())
}

/// The region's name in snapshots and IDs.
pub fn region_name(r: Region) -> &'static str {
    match r {
        Region::Centre => "centre",
        Region::Left => "left",
        Region::Right => "right",
        Region::Bottom => "bottom",
    }
}

/// The window's size in whole text units, as `draw_state` takes it (EX-1).
fn window_units(window: &Window) -> (u32, u32) {
    let size = window.viewport_size();
    let rem: Pixels = window.rem_size();
    let rem = f32::from(rem).max(1.0);
    let em = (f32::from(size.width) / rem).floor().clamp(0.0, 100_000.0);
    let lines = (f32::from(size.height) / (rem * dividers::LINE_REMS))
        .floor()
        .clamp(0.0, 100_000.0);
    // Clamped above, so the casts cannot truncate a meaningful value.
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "clamped to 0..=100000 just above"
    )]
    (em as u32, lines as u32)
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.motions.begin();
        if self.resting {
            return self.render_resting(window, cx);
        }
        self.frames = self.frames.wrapping_add(1);
        rich_rows::forget_gone();
        self.previews.forget_gone();
        self.head_baseline = head_line::HeadBaseline::measure(cx.text_system());
        self.sender_margin = head_line::SenderMargin::measure(cx.text_system());
        self.window_units = window_units(window);
        self.theme_editor.window = window.viewport_size();
        self.begin_pointing();
        self.cards.borrow_mut().clear();
        self.rem = window.rem_size();
        self.strip = f32::from(scaled(TAB_BAR).to_pixels(self.rem));
        self.seam = shape::gap()
            .map_or(OUTLINE.thick(), |gap| scaled(gap).to_pixels(self.rem))
            .into();
        self.settle_drag(cx);
        self.settle_rail_drag(cx);
        self.reconcile_viewer(window, cx);
        self.reconcile_link_panel();
        self.reconcile_sound();
        self.reconcile_navigator(window, cx);
        self.reconcile_circuits(cx);
        self.follow_open_room(None, cx);
        self.reconcile_composers(window, cx);
        self.reconcile_identity_asks(window, cx);
        self.reconcile_new_tabs(window, cx);
        self.reconcile_lists(cx);
        let live: Vec<u64> = self.layout.panels().iter().map(PanelId::raw).collect();
        self.sidebars.keep(&live);
        self.reconcile_threads(window, cx);
        self.mirror_drafts(window, cx);
        self.place_carried(window, cx);
        self.follow_vim(window, cx);
        self.update_completion(window, cx);
        self.keep_emoji_picker(window, cx);
        self.leave_read_only(window, cx);
        self.see_focused_put_out(window, cx);
        self.colour_composers(window, cx);
        self.reconcile_focused(cx);
        self.reconcile_members(window, cx);
        self.note_requests_seen(window);
        self.note_visit(window);
        self.reconcile_manage(window, cx);
        self.reconcile_several(cx);
        self.reconcile_search(window, cx);
        self.reconcile_room_info();
        self.reconcile_topics(cx);
        self.reconcile_people(cx);
        self.reconcile_verification(window, cx);
        self.reconcile_browsers();
        self.reconcile_source();
        self.reconcile_log(window, cx);
        self.refresh_inbox();
        self.settle_moved(cx);
        self.refresh_tasks(cx);
        self.read_inbox_invitations(cx);
        self.settle_landing(cx);
        self.update_receipts(window, cx);
        self.hints.begin_frame(window, cx);
        self.badges.begin_frame(window, cx);
        self.update_announcer(cx);
        self.read_frame_keys(window, cx);
        self.list_keys = self.read_list_keys(window);
        let win = self.window_units;
        let t = self.tokens.clone();
        shape::set_framed(self.can_frame());
        self.merged = self.merging(window);
        let left = self.render_dock(Region::Left, win, cx);
        let right = self.render_dock(Region::Right, win, cx);
        let bottom = self.render_dock(Region::Bottom, win, cx);
        // A zoomed group is drawn alone, wherever its region is, and not in its
        // share of the split it stands in (L2-6, B432).
        let zoomed = self.layout.zoomed();
        let centre_root = zoomed.or_else(|| self.layout.root(Region::Centre));
        let centre = centre_root.map(|root| self.render_node(root, None, win, cx));
        self.time_message(window, cx);
        self.tasks_drawn(cx);
        // Where nothing shows through, one ground lies under all panels and
        // in the gaps between them. Elsewhere each paints its own.
        let one_ground = !t.made.is_through();
        let in_gaps = self.in_gaps();
        let shadows =
            |under: bool| (under == one_ground).then(|| shape::shadows(&self.cards, under))?;
        let seam = |between: bool, axis: Axis| {
            let gap = shape::gap().filter(|_| between)?;
            let seam = div().flex_none().when_some(in_gaps, Styled::bg);
            Some(match axis {
                Axis::Horizontal => seam.h_full().w(scaled(gap)),
                Axis::Vertical => seam.w_full().h(scaled(gap)),
            })
        };
        Self::drag_root(div().id("workspace"), cx)
            .child(Self::visit_listener(cx.weak_entity()))
            // The digits of a count, wherever no field takes them (D563).
            .on_key_down(cx.listener(|this, event, window, cx| {
                if this.count_key_down(event, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_any_mouse_down(cx.listener(|this, _, _, _| {
                this.drop_count();
            }))
            .capture_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, _| {
                this.held_keys.borrow_mut().released(&event.keystroke);
            }))
            .on_modifiers_changed(cx.listener(
                |this, event: &gpui::ModifiersChangedEvent, window, cx| {
                    this.held_keys.borrow_mut().modifiers_changed();
                    this.modifiers_heard(event.modifiers, window, cx);
                },
            ))
            // A text field copies past `crate::clipboard`, so what is
            // withheld stops here (D156). With no focus an action misses
            // this element and reaches gpui-base's `Root`, which copies the
            // window's text selection: text made selectable needs a check
            // of its own there.
            .capture_action(cx.listener(|this, _: &input::Copy, _, cx| {
                if this.copy_withheld("Text", cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &input::Cut, _, cx| {
                if this.copy_withheld("Text", cx) {
                    cx.stop_propagation();
                }
            }))
            .role(Role::Application)
            .aria_label("Kyubi")
            .key_context("Workspace")
            .size_full()
            .flex()
            .flex_col()
            .when(!t.made.is_through(), |d| d.bg(t.background))
            .children(self.behind.picture())
            .children(self.hear_pointing(cx))
            .shows(Token::Background)
            .text_color(t.text)
            .font_family(crate::theme::fonts::interface())
            .emoji_faces()
            .text_size(scaled(crate::theme::TEXT))
            .on_action(cx.listener(|this, _: &actions::FocusLeft, w, cx| {
                this.focus_move(Direction::Left, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FocusDown, w, cx| {
                this.focus_move(Direction::Down, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FocusUp, w, cx| {
                this.focus_move(Direction::Up, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::FocusRight, w, cx| {
                this.focus_move(Direction::Right, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleDockFocus, w, cx| {
                this.edit(w, cx, Layout::toggle_dock_focus);
            }))
            .on_action(cx.listener(|this, _: &actions::SplitRight, w, cx| {
                this.in_the_centre(w, cx, |this, _, w, cx| {
                    this.split(Axis::Horizontal, w, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &actions::SplitDown, w, cx| {
                this.in_the_centre(w, cx, |this, _, w, cx| {
                    this.split(Axis::Vertical, w, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &actions::SplitOutRight, w, cx| {
                this.in_the_centre(w, cx, |this, _, w, cx| {
                    this.split_out(Axis::Horizontal, w, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &actions::SplitOutDown, w, cx| {
                this.in_the_centre(w, cx, |this, _, w, cx| {
                    this.split_out(Axis::Vertical, w, cx);
                });
            }))
            .on_action(cx.listener(|this, a: &actions::MovePanel, w, cx| {
                this.move_toward(a.direction, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::MoveGroup, w, cx| {
                this.move_group_toward(a.direction, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::panel::Drop, w, cx| {
                this.drop_onto(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &context_menu::actions::Open, w, cx| {
                this.open_menu(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::panel::KeepOpen, _, cx| {
                this.keep_open(a.panel, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::panel::TogglePin, _, cx| {
                this.toggle_pin(a.panel, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ReopenClosed, w, cx| {
                this.reopen_closed(w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::JumpBack, w, cx| {
                this.jump(true, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::JumpForward, w, cx| {
                this.jump(false, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::FocusGroup, w, cx| {
                this.focus_nth_group(a.group, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::ActivateTab, w, cx| {
                this.activate_nth_tab(a.tab, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::LastTab, w, cx| {
                this.activate_last_tab(w, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::ToggleFullScreen, w, _| {
                w.toggle_fullscreen();
            }))
            .on_action(cx.listener(|this, _: &composer::Paste, w, cx| {
                this.paste_into_composer(false, w, cx);
            }))
            .on_action(cx.listener(|this, _: &composer::PastePlain, w, cx| {
                this.paste_plain(w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SwapNext, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.swap_next(g));
            }))
            .on_action(cx.listener(|this, _: &actions::FlipAxis, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.flip_axis(g));
            }))
            .on_action(cx.listener(|this, _: &actions::RotateForward, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.rotate(g, true));
            }))
            .on_action(cx.listener(|this, _: &actions::RotateBack, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.rotate(g, false));
            }))
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| {
                this.in_the_centre(w, cx, |this, _, w, cx| {
                    let p = this.layout.focused_panel();
                    this.close_unpinned(Closing::Panel(p), w, cx);
                });
            }))
            .on_action(cx.listener(|this, a: &actions::panel::Close, w, cx| {
                this.close_panel(a.panel, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::CloseGroup, w, cx| {
                this.in_the_centre(w, cx, |this, g, w, cx| {
                    this.close_unpinned(Closing::Group(g), w, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &actions::CloseOtherTabs, w, cx| {
                this.in_the_centre(w, cx, |this, g, w, cx| {
                    this.close_unpinned(Closing::OtherTabs(g), w, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &actions::CloseOthers, w, cx| {
                this.in_the_centre(w, cx, |this, g, w, cx| {
                    this.close_unpinned(Closing::OtherGroups(g), w, cx);
                });
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleZoom, w, cx| {
                let g = this.layout.focus();
                this.sidebar_edit(SidebarEdit::Zoom(g), w, cx, |l| l.toggle_zoom(g));
            }))
            .on_action(cx.listener(|this, _: &actions::Collapse, w, cx| {
                this.in_the_centre(w, cx, |this, g, w, cx| {
                    this.sidebar_edit(SidebarEdit::Collapse(g), w, cx, |l| l.collapse(g));
                });
            }))
            .on_action(cx.listener(|this, _: &actions::Equalize, w, cx| {
                let r = this
                    .layout
                    .region_of(this.layout.focus())
                    .unwrap_or(Region::Centre);
                this.edit(w, cx, |l| l.equalize(r));
            }))
            .on_action(cx.listener(|this, a: &actions::FocusDock, w, cx| {
                let d = Self::dock(a.side);
                this.edit(w, cx, |l| l.focus_dock(d));
            }))
            .on_action(cx.listener(|this, a: &actions::ToggleDock, w, cx| {
                this.press_dock(Self::dock(a.side), w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::ToggleDockAutoHide, w, cx| {
                let d = Self::dock(a.side);
                this.edit(w, cx, |l| l.toggle_dock_auto_hide(d));
            }))
            .on_action(cx.listener(|this, _: &actions::Merge, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.merge_previous(g));
            }))
            .on_action(cx.listener(|this, _: &actions::FocusPreviousGroup, w, cx| {
                this.edit(w, cx, Layout::focus_previous);
            }))
            .on_action(cx.listener(|this, _: &actions::FocusNext, w, cx| {
                this.edit(w, cx, |l| l.focus_cycle(true));
            }))
            .on_action(cx.listener(|this, _: &actions::FocusPrev, w, cx| {
                this.edit(w, cx, |l| l.focus_cycle(false));
            }))
            .on_action(cx.listener(|this, _: &actions::NextTab, w, cx| {
                if let Some(nth) = this.count_as_place() {
                    return this.activate_nth_tab(nth, w, cx);
                }
                this.step_tab_in_view(true, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ListTabs, w, cx| {
                this.list_tabs(w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::ActivatePanel, w, cx| {
                this.changing_tab(w, cx, |this, w, cx| this.activate_panel(a.panel, w, cx));
            }))
            .on_action(cx.listener(|this, _: &actions::PrevTab, w, cx| {
                this.step_tab_in_view(false, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Restore, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.restore(g));
            }))
            .on_action(cx.listener(|this, _: &actions::Narrower, w, cx| {
                this.resize_toward(Direction::Left, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Wider, w, cx| {
                this.resize_toward(Direction::Right, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Shorter, w, cx| {
                this.resize_toward(Direction::Up, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Taller, w, cx| {
                this.resize_toward(Direction::Down, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::ResizeSplit, w, cx| {
                this.resize_split(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::ResizeDock, w, cx| {
                let (d, delta) = (Self::dock(a.side), a.delta);
                this.edit(w, cx, |l| l.resize_dock(d, delta));
            }))
            .on_action(cx.listener(|this, a: &actions::MoveToRegion, w, cx| {
                let (p, r) = (this.layout.focused_panel(), Self::region(a.region));
                this.sidebar_edit(SidebarEdit::MovePanel(p, r), w, cx, |l| {
                    l.move_panel(p, Dest::Region(r))
                });
            }))
            .on_action(cx.listener(|this, a: &actions::MoveGroupToRegion, w, cx| {
                let (g, r) = (this.layout.focus(), Self::region(a.region));
                this.sidebar_edit(SidebarEdit::MoveGroup(g, r), w, cx, |l| {
                    l.move_group(g, Dest::Region(r))
                });
            }))
            .on_action(cx.listener(|this, _: &actions::OpenNavigator, w, cx| {
                this.open_view(ViewKind::Navigator, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::NewTab, w, cx| {
                this.open_new_tab(w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenAccountManager, w, cx| {
                this.open_account_manager(w, cx);
            }))
            .on_action(cx.listener(|this, _: &add_account::actions::Add, w, cx| {
                this.add_account(w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &add_account::actions::NextField, w, cx| {
                    this.add_step(add_account::AddAct::Next, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::PrevField, w, cx| {
                    this.add_step(add_account::AddAct::Prev, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::ToggleHomeserver, w, cx| {
                    this.add_step(add_account::AddAct::ToggleHomeserver, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::NextConnection, w, cx| {
                    this.add_step(add_account::AddAct::NextConnection, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::Submit, w, cx| {
                    this.add_step(add_account::AddAct::Submit, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::SubmitBrowser, w, cx| {
                    this.add_step(add_account::AddAct::SubmitBrowser, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::UseOAuth, w, cx| {
                    this.add_step(add_account::AddAct::UseOAuth, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::OpenPage, w, cx| {
                    this.add_step(add_account::AddAct::OpenPage, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::CopyPage, w, cx| {
                    this.add_step(add_account::AddAct::CopyPage, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::Answer, w, cx| {
                    this.add_step(add_account::AddAct::Answer, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::Cancel, w, cx| {
                    this.add_step(add_account::AddAct::Cancel, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &add_account::actions::UseConnection, w, cx| {
                    this.add_step(add_account::AddAct::Connect(a.connection), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &add_account::actions::Restart, _, cx| {
                    this.restart_tor(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &create_join::actions::OpenCreateJoin, w, cx| {
                    this.open_create_join(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &create_join::actions::NextPage, w, cx| {
                    this.create_step(create_join::CreateAct::Move(Step::Next), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &create_join::actions::PrevPage, w, cx| {
                    this.create_step(create_join::CreateAct::Move(Step::Prev), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &create_join::actions::ShowPage, w, cx| {
                    this.create_step(create_join::CreateAct::Show(a.page), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &create_join::actions::ToggleEncryption, w, cx| {
                    this.create_step(create_join::CreateAct::ToggleEncryption, w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &create_join::actions::ToggleStateEncryption, w, cx| {
                    this.create_step(create_join::CreateAct::ToggleStateEncryption, w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &create_join::actions::Submit, w, cx| {
                    this.create_step(create_join::CreateAct::Submit, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &create_join::actions::Cancel, w, cx| {
                    this.create_step(create_join::CreateAct::Cancel, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &actions::OpenSettings, w, cx| {
                this.open_settings(w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::FinishText, _, cx| {
                this.end_text(EditWish::Done, cx);
            }))
            .on_action(
                cx.listener(|this, _: &settings_editor::DiscardText, _, cx| {
                    this.end_text(EditWish::GiveUp, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &settings_editor::OpenFile, _, cx| {
                this.open_settings_file(cx);
            }))
            .on_action(
                cx.listener(|this, _: &user_files::actions::OpenFile, _, cx| {
                    this.open_keymap_file(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &user_files::actions::Reload, _, cx| this.reload_keymap(cx)),
            )
            .on_action(
                cx.listener(|this, a: &settings::actions::OpenSettings, w, cx| {
                    this.open_account_settings(a.account, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &settings_editor::SelectNext, w, cx| {
                this.editor_action(EditorAction::Step(Step::Next), w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::SelectPrev, w, cx| {
                this.editor_action(EditorAction::Step(Step::Prev), w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &settings_editor::SelectFirst, w, cx| {
                    this.editor_action(EditorAction::Step(Step::First), w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &settings_editor::SelectLast, w, cx| {
                this.editor_action(EditorAction::Step(Step::Last), w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &settings_editor::NextSection, w, cx| {
                    this.editor_action(EditorAction::Section(Step::Next), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &settings_editor::PrevSection, w, cx| {
                    this.editor_action(EditorAction::Section(Step::Prev), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &room_settings::actions::OpenSettings, w, cx| {
                    let _opened = this.open_room_settings(a.space, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &room_settings::actions::ResetSettings, w, cx| {
                    this.ask_room_reset(a.space, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &room_settings::actions::ConfirmReset, w, cx| {
                    this.answer_room_reset(true, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &room_settings::actions::CancelReset, w, cx| {
                    this.answer_room_reset(false, w, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &settings_editor::Select, w, cx| {
                let action = EditorAction::Select(a.key.clone());
                this.editor_action(action, w, cx);
            }))
            .on_action(
                cx.listener(|this, a: &settings_editor::SelectSection, w, cx| {
                    let action = EditorAction::SelectSection(a.section.clone());
                    this.editor_action(action, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &settings_editor::FoldArea, w, cx| {
                this.editor_action(EditorAction::FoldArea, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::FoldAreas, w, cx| {
                this.editor_action(EditorAction::FoldAreas, w, cx);
            }))
            .on_action(cx.listener(|this, a: &settings_editor::ToggleArea, w, cx| {
                this.editor_action(EditorAction::ToggleArea(a.area.clone()), w, cx);
            }))
            .on_action(cx.listener(|this, a: &settings_editor::Set, w, cx| {
                let action = EditorAction::Set {
                    key: a.key.clone(),
                    value: a.value.clone(),
                };
                this.editor_action(action, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::NextTarget, w, cx| {
                this.step_scope(Step::Next, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::PrevTarget, w, cx| {
                this.step_scope(Step::Prev, w, cx);
            }))
            .on_action(cx.listener(|this, a: &settings_editor::SetTarget, w, cx| {
                this.set_scope(a, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::Edit, w, cx| {
                this.editor_action(EditorAction::Edit, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::Apply, w, cx| {
                this.editor_action(EditorAction::Apply, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::Cancel, w, cx| {
                this.editor_action(EditorAction::Cancel, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::Reset, w, cx| {
                this.editor_action(EditorAction::Reset, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::CopyLink, _, cx| {
                this.copy_setting_link(cx);
            }))
            .on_action(
                cx.listener(|this, _: &settings_editor::FocusSearch, w, cx| {
                    this.editor_action(EditorAction::FocusSearch, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &settings_editor::LeaveSearch, w, cx| {
                    this.editor_action(EditorAction::LeaveSearch, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &settings_editor::ClearSearch, w, cx| {
                    this.editor_action(EditorAction::ClearSearch, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &nav_actions::Preview, w, cx| {
                this.open_selected_room(OpenRoom::Peek, w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::ShowLatest, _, cx| {
                this.show_latest(cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::Expand, w, cx| {
                this.expand_entry(w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::Collapse, _, cx| {
                this.collapse_entry(cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::ToggleFold, _, cx| {
                this.toggle_fold(cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::RevealFocused, w, cx| {
                this.show_navigator(w, cx);
                this.reveal_focused(w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::FocusFilter, w, cx| {
                this.focus_nav_filter(w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::ClearFilter, w, cx| {
                this.leave_nav_filter(true, w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::LeaveFilter, w, cx| {
                this.leave_nav_filter(false, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &actions::DiscardUnreadRoomSettings, _, cx| {
                    this.discard_lost_rooms(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::DiscardUnreadAccountSettings, _, cx| {
                    this.discard_lost_own(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &actions::OpenLog, w, cx| {
                this.open_log(w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleLog, w, cx| {
                this.toggle_view(ViewKind::Log, w, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::OpenReports, w, cx| {
                this.toggle_freeze_reports(w, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::FocusFilter, w, cx| {
                this.focus_log_filter(w, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::ClearFilter, w, cx| {
                this.leave_log_filter(true, w, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::LeaveFilter, w, cx| {
                this.leave_log_filter(false, w, cx);
            }))
            .on_action(cx.listener(|this, a: &log_actions::SetLevel, w, cx| {
                this.set_log_level(a.level, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &log_actions::FilterFocusedAccount, w, cx| {
                    this.filter_log_account(w, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &log_actions::SortBy, _, cx| {
                this.sort_log(log_view::Press::Column(a.column), cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::SortNextColumn, _, cx| {
                this.sort_log(log_view::Press::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::ReverseSort, _, cx| {
                this.sort_log(log_view::Press::Reverse, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::SelectAll, _, cx| {
                this.select_log_by_key(log_select::Act::All, cx);
            }))
            .on_action(cx.listener(|this, a: &log_actions::SelectTo, _, cx| {
                this.select_log_to(a.seq, a.beside, cx);
            }))
            .on_action(cx.listener(|this, a: &log_actions::MarkRecord, _, cx| {
                this.mark_log(a.seq, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::Mark, _, cx| {
                this.select_log_by_key(log_select::Act::Mark, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::ClearMarks, _, cx| {
                this.select_log_by_key(log_select::Act::Clear, cx);
            }))
            .on_action(cx.listener(|this, a: &log_actions::SelectField, _, cx| {
                this.select_log_field(a.field, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::ToggleFollow, _, cx| {
                this.toggle_log_follow(cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::CopySelected, _, cx| {
                this.copy_log(false, cx);
            }))
            .on_action(
                cx.listener(|this, _: &log_actions::CopySelectedRedacted, _, cx| {
                    this.copy_log(true, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &log_actions::SelectRange, _, cx| {
                this.select_log_by_key(log_select::Act::Range, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::ToggleDetail, _, cx| {
                this.toggle_log_detail(cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::SelectNext, _, cx| {
                this.step_log(Some(true), cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::SelectPrev, _, cx| {
                this.step_log(Some(false), cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::SelectFirst, _, cx| {
                this.step_log(None, cx);
            }))
            .on_action(cx.listener(|this, a: &log_actions::Select, _, cx| {
                this.select_log(a.seq, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::NextField, _, cx| {
                this.step_log_field(true, cx);
            }))
            .on_action(cx.listener(|this, _: &log_actions::PrevField, _, cx| {
                this.step_log_field(false, cx);
            }))
            .on_action(
                cx.listener(|this, _: &log_actions::EditSessionFilter, w, cx| {
                    this.edit_session_filter(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &log_actions::ApplySessionFilter, w, cx| {
                    this.apply_session_filter(a.directives.clone(), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &log_actions::CancelSessionFilter, w, cx| {
                    this.cancel_session_filter(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &log_actions::ResetSessionFilter, _, cx| {
                    this.reset_session_filter(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &crate::features::actions::Open, w, cx| {
                    this.open_in_preview(ViewKind::Features.facts(), w, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &actions::OpenLayout, w, cx| {
                this.open_layout(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::SaveLayout, w, cx| {
                this.save_layout_as(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::RenameLayout, w, cx| {
                this.rename_layout(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &actions::DeleteLayout, w, cx| {
                this.delete_layout(a, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ResetLayout, w, cx| {
                this.apply_preset(layouts::Preset::Classic, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &actions::palette::Open, w, cx| this.open_palette(w, cx)),
            )
            .on_action(cx.listener(|this, _: &actions::switcher::Open, w, cx| {
                let query = this.nav_sought_in_vain(cx);
                this.open_palette_with(query.as_deref(), Listing::Places, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Quit, _, cx| {
                // The stage stops each profile at its own moment (D240).
                if this.stage.is_some() {
                    cx.propagate();
                } else {
                    cx.quit();
                }
            }))
            .on_action(cx.listener(|this, _: &actions::Escape, w, cx| this.press_escape(w, cx)))
            .on_action(cx.listener(|this, _: &actions::ZoomIn, w, cx| {
                this.zoom_by(ZoomStep::In, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ZoomOut, w, cx| {
                this.zoom_by(ZoomStep::Out, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ResetZoom, w, cx| {
                this.zoom_by(ZoomStep::Reset, w, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::AddPassword, w, cx| {
                this.log_in_with_password(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::Recover, _, cx| {
                this.recover(a, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::SelectNext, _, cx| {
                this.move_room_selection(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::SelectPrev, _, cx| {
                this.move_room_selection(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::NextAccount, w, cx| {
                this.show_navigator(w, cx);
                this.step_account(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::PrevAccount, w, cx| {
                this.show_navigator(w, cx);
                this.step_account(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::BrowseAccount, w, cx| {
                this.show_navigator(w, cx);
                let index = a.account.checked_sub(1).unwrap_or(usize::MAX);
                this.browse_account(index, cx);
                this.turned_to(index, Cause::Chosen, cx);
            }))
            .on_action(
                cx.listener(|this, a: &nav_actions::BrowseNthAccount, w, cx| {
                    this.show_navigator(w, cx);
                    this.browse_nth_account(a.place, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &nav_actions::MoveAccount, _, cx| {
                this.move_account(a, cx);
            }))
            .on_action(
                cx.listener(|this, _: &nav_actions::MoveAccountLeft, w, cx| {
                    this.show_navigator(w, cx);
                    this.step_browsed_account(Step::Prev, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &nav_actions::MoveAccountRight, w, cx| {
                    this.show_navigator(w, cx);
                    this.step_browsed_account(Step::Next, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &nav_actions::ToggleAccountRail, w, cx| {
                    this.show_navigator(w, cx);
                    this.toggle_account_rail(cx);
                }),
            )
            .on_action(cx.listener(|this, a: &nav_actions::MoveSpace, _, cx| {
                this.move_space(a, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::MoveSpaceUp, w, cx| {
                this.show_navigator(w, cx);
                this.step_space(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::MoveSpaceDown, w, cx| {
                this.show_navigator(w, cx);
                this.step_space(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::PinSpace, _, cx| {
                this.pin_space(a, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::UnpinSpace, _, cx| {
                this.unpin_space(a, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::NextTab, w, cx| {
                this.show_navigator(w, cx);
                this.step_tab(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::PrevTab, w, cx| {
                this.show_navigator(w, cx);
                this.step_tab(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::ShowTab, _, cx| {
                this.show_tab(&a.tab, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::ShowNthTab, w, cx| {
                this.show_navigator(w, cx);
                this.show_nth_tab(a.tab, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::OpenNthRoom, w, cx| {
                this.open_nth_room(a.room, w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::OpenNextRoom, w, cx| {
                this.open_room_beside(Step::Next, w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::OpenPrevRoom, w, cx| {
                this.open_room_beside(Step::Prev, w, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::ShowNthSpace, w, cx| {
                this.show_navigator(w, cx);
                this.show_nth_space(a.space, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::ShowLastSpace, w, cx| {
                this.show_navigator(w, cx);
                this.show_last_space(cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::NextSort, w, cx| {
                this.show_navigator(w, cx);
                this.next_nav_sort(cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::UseUsualOrder, w, cx| {
                this.show_navigator(w, cx);
                this.use_usual_order(cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::SetSort, w, cx| {
                this.show_navigator(w, cx);
                this.set_nav_sort(a.sort, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::ToggleRows, w, cx| {
                this.show_navigator(w, cx);
                this.toggle_nav_rows(cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::ToggleFollow, w, cx| {
                this.show_navigator(w, cx);
                this.toggle_follow(cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::SetRows, w, cx| {
                this.show_navigator(w, cx);
                this.set_nav_row_style(a.rows, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::ShowDirect, w, cx| {
                this.show_navigator(w, cx);
                this.show_direct(cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::ShowOutside, w, cx| {
                this.show_navigator(w, cx);
                this.show_outside(cx);
            }))
            .on_action(
                cx.listener(|this, a: &actions::appearance::SetMode, w, cx| {
                    this.set_theme_mode(a.mode, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &actions::appearance::SetContrast, w, cx| {
                    this.set_contrast(a.contrast, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &actions::appearance::SelectTheme, w, cx| {
                    this.select_theme(&a.theme, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::appearance::UseKyubiTheme, w, cx| {
                    this.use_kyubi_theme(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::appearance::RemoveOwnColours, w, cx| {
                    this.remove_own_colours(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::appearance::OpenThemesFolder, _, cx| {
                    this.open_themes_folder(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::appearance::ReloadThemes, w, cx| {
                    this.reload_themes(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::appearance::UseThemeFonts, w, cx| {
                    this.answer_theme_fonts(true, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &actions::appearance::KeepOwnFonts, w, cx| {
                    this.answer_theme_fonts(false, w, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &status_bar::actions::Toggle, w, cx| {
                this.toggle_status_part(a.part, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &status_bar::actions::Dismiss, _, cx| {
                    this.dismiss_message(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &nav_actions::FindRoom, w, cx| {
                this.find_room(w, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::Select, _, cx| {
                let _listed = this.select_entry(a.entry, a.under, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::Open, w, cx| {
                this.open_selected_room(OpenRoom::Read, w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::Write, w, cx| {
                this.open_selected_room(OpenRoom::Write, w, cx);
            }))
            .on_action(cx.listener(|this, a: &nav_actions::OpenMessages, w, cx| {
                this.open_space_messages(a.space, w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::OpenTab, w, cx| {
                this.open_selected_room(OpenRoom::Keep(OpenKind::Target), w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::OpenRight, w, cx| {
                let beside = OpenKind::Beside(Axis::Horizontal, Side::After);
                this.open_selected_room(OpenRoom::Keep(beside), w, cx);
            }))
            .on_action(cx.listener(|this, _: &nav_actions::OpenBelow, w, cx| {
                let beside = OpenKind::Beside(Axis::Vertical, Side::After);
                this.open_selected_room(OpenRoom::Keep(beside), w, cx);
            }))
            .map(|root| message_ticks::on_marks(root, cx))
            .on_action(cx.listener(|this, _: &accounts::FocusComposer, w, cx| {
                this.focus_composer(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::SelectNextRow, w, cx| {
                let panel = this.layout.focused_panel();
                if !this.steps_down(panel, w, cx) {
                    this.move_row(Move::Next, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &accounts::SelectPrevRow, _, cx| {
                this.move_row(Move::Prev, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::SelectOldestRow, _, cx| {
                this.move_row(Move::Oldest, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::SelectNewestRow, _, cx| {
                this.move_row(Move::Newest, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::HalfPageDown, _, cx| {
                this.move_row(PageMove::HalfDown, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::HalfPageUp, _, cx| {
                this.move_row(PageMove::HalfUp, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::PageDown, _, cx| {
                this.move_row(PageMove::Down, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::PageUp, _, cx| {
                this.move_row(PageMove::Up, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::SelectRow, _, cx| {
                this.select_row(a.row, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::Reply, w, cx| {
                this.row_action(Act::Reply, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &message_edit::actions::EditMessage, w, cx| {
                    this.edit_selected(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &message_edit::actions::EditLast, w, cx| {
                    this.edit_last(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &message_edit::actions::DeleteMessage, w, cx| {
                    this.delete_selected(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &message_edit::actions::Confirm, w, cx| {
                    this.delete_confirm(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &message_edit::actions::Cancel, w, cx| {
                    this.delete_cancel(w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &unsent::actions::SendAgain, w, cx| {
                this.send_again(w, cx);
            }))
            .on_action(cx.listener(|this, _: &unsent::actions::GiveUp, w, cx| {
                this.give_up(w, cx);
            }))
            .on_action(cx.listener(
                |this, _: &identity_notice::actions::VerifyIdentity, w, cx| {
                    this.verify_identity(w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &identity_notice::actions::AcceptIdentity, _, cx| {
                    this.accept_identity(cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &identity_notice::actions::BlockIdentity, w, cx| {
                    this.ask_to_block_identity(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &identity_notice::actions::ConfirmBlock, w, cx| {
                    this.block_identity(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &identity_notice::actions::CancelBlock, w, cx| {
                    this.drop_identity_ask(w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &accounts::Quote, w, cx| {
                this.row_action(Act::Quote, w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::ViewSource, w, cx| {
                this.view_source(false, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &accounts::ViewRedactedSource, w, cx| {
                    this.view_source(true, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &source::actions::ToggleRedacted, _, cx| {
                    this.toggle_redacted(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &source::actions::ToggleRealText, _, cx| {
                    this.toggle_redaction(source::Choice::RealText, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &source::actions::ToggleMyAccounts, _, cx| {
                    this.toggle_redaction(source::Choice::MyAccounts, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &accounts::CopySource, _, cx| {
                this.copy_source(cx);
            }))
            .on_action(cx.listener(|this, _: &source::actions::ScrollDown, w, cx| {
                this.scroll_source(source::Scroll::Down, w, cx);
            }))
            .on_action(cx.listener(|this, _: &source::actions::ScrollUp, w, cx| {
                this.scroll_source(source::Scroll::Up, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &source::actions::ScrollToTop, w, cx| {
                    this.scroll_source(source::Scroll::Top, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &source::actions::ScrollToBottom, w, cx| {
                    this.scroll_source(source::Scroll::Bottom, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &input::Copy, w, cx| {
                this.copy_selection(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::CopyText, w, cx| {
                this.copy_text(w, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::CopyPlain, w, cx| {
                this.copy_plain(a.message, w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::SelectText, w, cx| {
                this.open_message_text(w, cx);
            }))
            .on_action(cx.listener(|this, _: &message_text_actions::Copy, w, cx| {
                this.copy_message_text(w, cx);
            }))
            .on_action(cx.listener(|this, _: &message_text_actions::Close, w, cx| {
                this.close_message_text(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::ShowRowNotes, _, cx| {
                this.show_row_notes(cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::MentionSender, w, cx| {
                this.mention_sender(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::ShowEmoji, _, cx| this.show_emoji(cx)))
            .on_action(cx.listener(|this, _: &accounts::ShowLinks, _, cx| this.show_links(cx)))
            .on_action(cx.listener(|this, _: &accounts::ShowReactions, _, cx| {
                this.show_reactions(cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::ShowReaders, _, cx| {
                this.show_readers(cx);
            }))
            .on_action(cx.listener(|this, _: &reactions_actions::Close, _, cx| {
                this.close_reactions(cx);
            }))
            .on_action(
                cx.listener(|this, _: &reactions_actions::ScrollDown, _, cx| {
                    this.scroll_reactions(true, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &reactions_actions::ScrollUp, _, cx| {
                this.scroll_reactions(false, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::PickReaction, w, cx| {
                this.pick_reaction(w, cx);
            }))
            .on_action(
                cx.listener(|this, a: &buttons::actions::PressButton, w, cx| {
                    this.press_button(a, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &button_form::actions::Next, w, cx| {
                this.button_form_step(button_form::FormStep::Next, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &button_form::actions::Previous, w, cx| {
                    this.button_form_step(button_form::FormStep::Previous, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &button_form::actions::NextChoice, w, cx| {
                    this.button_form_step(button_form::FormStep::Choice(true), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &button_form::actions::PreviousChoice, w, cx| {
                    this.button_form_step(button_form::FormStep::Choice(false), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &button_form::actions::Choose, w, cx| {
                    this.button_form_step(
                        button_form::FormStep::Choose {
                            field: a.field,
                            value: a.value,
                        },
                        w,
                        cx,
                    );
                }),
            )
            .on_action(cx.listener(|this, _: &button_form::actions::Send, w, cx| {
                this.button_form_step(button_form::FormStep::Send, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &button_form::actions::Cancel, w, cx| {
                    this.button_form_step(button_form::FormStep::Cancel, w, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &accounts::ToggleNthReaction, w, cx| {
                this.toggle_nth_reaction(a.nth, w, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::SelectThreadRoot, w, cx| {
                this.select_thread_root(a.row, w, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::React, w, cx| {
                this.react(a.key.clone(), w, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::QuickReact, w, cx| {
                this.quick_react(a.nth, w, cx);
            }))
            .on_action(cx.listener(|this, _: &pooled_row::Continue, w, cx| {
                this.confirm_continue(w, cx);
            }))
            .on_action(cx.listener(|this, _: &pooled_row::Cancel, _, cx| {
                this.confirm_cancel(cx);
            }))
            .on_action(cx.listener(|this, _: &pooled_row::OpenInDecrypter, w, cx| {
                this.confirm_open_in_decrypter(w, cx);
            }))
            .on_action(
                cx.listener(|this, a: &crate::notify::actions::Open, w, cx| {
                    this.open_notified(a.id, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &crate::notify::actions::DoNotDisturb, _, cx| {
                    this.toggle_do_not_disturb(a.minutes, cx);
                }),
            )
            .map(|root| inbox::on_actions(root, cx))
            .map(|root| privacy::on_actions(root, cx))
            .map(|root| tasks::on_actions(root, cx))
            .map(|root| theme_editor::on_actions(root, cx))
            .map(|root| network_map::on_actions(root, cx))
            .on_action(cx.listener(|this, a: &quiet::actions::Mute, w, cx| {
                this.mute(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &quiet::actions::Unmute, _, cx| {
                this.unmute(a, cx);
            }))
            .on_action(cx.listener(|this, a: &quiet::actions::Why, w, cx| {
                this.why(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &quiet::actions::Levels, w, cx| {
                this.ask_level(a.space, w, cx);
            }))
            .on_action(cx.listener(|this, a: &quiet::actions::SetLevel, _, cx| {
                this.set_level(a, cx);
            }))
            .on_action(
                cx.listener(|this, a: &quiet::actions::SetRoomMentions, _, cx| {
                    this.set_room_mentions(a, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &accounts::send_as::Confirm, w, cx| {
                this.send_confirm_continue(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::send_as::Cancel, w, cx| {
                this.send_confirm_cancel(w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &accounts::long_message::SendAsFile, w, cx| {
                    this.long_answer(Choice::File, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &accounts::long_message::SendAsMessage, w, cx| {
                    this.long_answer(Choice::Message, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &accounts::long_message::ToggleRemember, _, cx| {
                    this.long_remember(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &accounts::paste::Confirm, w, cx| {
                this.paste_confirm(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::paste::Cancel, w, cx| {
                this.paste_cancel(w, cx);
            }))
            .on_action(cx.listener(|this, _: &hints::actions::Start, w, cx| {
                this.on_hint_action(hints::HintStart::All, w, cx);
            }))
            .on_action(cx.listener(|this, _: &hints::actions::StartSplit, w, cx| {
                this.on_hint_action(hints::HintStart::Split, w, cx);
            }))
            .on_action(cx.listener(|this, _: &hints::actions::SetTarget, w, cx| {
                this.on_hint_action(hints::HintStart::Target, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &hints::actions::ToggleFilter, w, cx| {
                    this.on_hint_action(hints::HintStart::Filter, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &rich_rows::actions::OpenLink, w, cx| {
                    this.open_link(a, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &rich_rows::actions::ToggleSpoilers, _, cx| {
                    this.toggle_spoilers(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &rich_rows::actions::ToggleDetails, _, cx| {
                    this.toggle_details(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &changes::actions::ToggleFold, _, cx| {
                    this.toggle_run(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &drawings::actions::ToggleDrawing, _, cx| {
                    this.toggle_drawing(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &previews::actions::ShowImage, _, cx| {
                    this.show_image(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &file_facts::actions::ShowDetails, _, cx| {
                    this.show_file_details(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &file_facts::actions::HideWarning, _, cx| {
                    this.hide_file_warning(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &file_facts::actions::TellSender, w, cx| {
                    this.tell_sender(a, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &file_facts::actions::ShowExposed, w, cx| {
                    this.show_exposed(a, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &key_lookup::actions::LookForKey, _, cx| {
                    this.look_for_key(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &quotes::actions::LoadReplied, _, cx| {
                    this.load_replied(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &file_facts::actions::CheckOlderPhotos, _, cx| {
                    this.check_older_photos(a, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &file_facts::actions::StopCheckingPhotos, _, cx| {
                    this.stop_checking_photos(a, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &motions::actions::PlayImage, _, cx| {
                this.play_image(a, cx);
            }))
            .on_action(cx.listener(|this, _: &forward::actions::Forward, w, cx| {
                this.forward_selected(w, cx);
            }))
            .on_action(cx.listener(|this, a: &media::actions::Open, w, cx| {
                this.open_media(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &media::actions::Save, w, cx| {
                this.save_media(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &media::actions::JumpInSound, w, cx| {
                this.jump_in_sound(a, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &link_opener::actions::Confirm, w, cx| {
                    this.link_confirm(w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &link_opener::actions::Copy, w, cx| {
                this.link_copy(w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &link_opener::actions::Cancel, w, cx| {
                    this.link_cancel(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::CopyPermalink, w, cx| {
                    this.copy_permalink(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &link_opener::actions::OpenWith, w, cx| {
                    this.link_open_with(a.nth, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::NextBrowser, _, cx| {
                    this.link_mark(true, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::PrevBrowser, _, cx| {
                    this.link_mark(false, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::ToggleRemember, _, cx| {
                    this.link_toggle_remember(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::NextScope, _, cx| {
                    this.link_next_scope(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::ChooseAnother, _, cx| {
                    this.link_choose_another(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::FindBrowsers, _, cx| {
                    this.look_for_browsers(true, cx);
                }),
            )
            .on_action(
                cx.listener(|_, a: &link_opener::actions::AddBrowser, w, cx| {
                    Self::add_browser(a.path.clone(), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::AskAgain, w, cx| {
                    this.link_ask_again(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &link_opener::actions::OpenUri, w, cx| {
                    this.open_uri(&a.uri, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &pins::actions::ShowPinned, _, cx| {
                this.toggle_pinned(cx);
            }))
            .on_action(cx.listener(|this, _: &pins::actions::NextPinned, _, cx| {
                this.step_pinned(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &pins::actions::PrevPinned, _, cx| {
                this.step_pinned(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::GoToUnread, w, cx| {
                this.go_to_unread(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::ReturnToRow, _, cx| {
                this.return_to_row(cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::MarkRead, _, cx| {
                this.mark_focused_read(cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::GoToNextMention, _, cx| {
                this.go_to_next_mention(cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::GoToReplied, w, cx| {
                this.go_to_replied(a.row, w, cx);
            }))
            .on_action(cx.listener(|this, _: &pins::actions::GoToPinned, w, cx| {
                this.go_to_pinned(w, cx);
            }))
            .on_action(cx.listener(|this, a: &pins::actions::SelectPinned, _, cx| {
                let _listed = this.select_pinned(a.entry, cx);
            }))
            .on_action(cx.listener(|this, _: &search::actions::InRoom, w, cx| {
                this.open_search(search::actions::Reach::Room, w, cx);
            }))
            .on_action(cx.listener(|this, _: &search::actions::InAccount, w, cx| {
                this.open_search(search::actions::Reach::Account, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &search::actions::InAllAccounts, w, cx| {
                    this.open_search(search::actions::Reach::All, w, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &search::actions::SetScope, _, cx| {
                this.set_search_scope(a.scope, cx);
            }))
            .on_action(
                cx.listener(|this, _: &search::actions::NextAccount, _, cx| {
                    this.next_search_account(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &search::actions::SelectNext, _, cx| {
                this.step_search(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &search::actions::SelectPrev, _, cx| {
                this.step_search(Step::Prev, cx);
            }))
            .on_action(
                cx.listener(|this, _: &search::actions::SelectFirst, _, cx| {
                    this.step_search(Step::First, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &search::actions::SelectLast, _, cx| {
                this.step_search(Step::Last, cx);
            }))
            .on_action(cx.listener(|this, a: &search::actions::Select, _, cx| {
                let _listed = this.select_found(a.result, cx);
            }))
            .on_action(cx.listener(|this, a: &search::actions::Open, w, cx| {
                this.open_found((a.result, a.account), w, cx);
            }))
            .on_action(cx.listener(|this, _: &search::actions::FocusField, w, cx| {
                this.focus_search_field(w, cx);
            }))
            .on_action(cx.listener(|this, _: &search::actions::ClearField, w, cx| {
                this.leave_search_field(true, w, cx);
            }))
            .on_action(cx.listener(|this, _: &search::actions::LeaveField, w, cx| {
                this.leave_search_field(false, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &search::actions::ToggleScope, _, cx| {
                    this.toggle_search_scope(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &search::actions::LoadOlder, _, cx| {
                this.load_older_found(cx);
            }))
            .on_action(cx.listener(|this, a: &search::actions::PickDepth, _, cx| {
                this.pick_search_depth(Some(a.depth), cx);
            }))
            .on_action(cx.listener(|this, _: &search::actions::NextDepth, _, cx| {
                this.pick_search_depth(None, cx);
            }))
            .on_action(
                cx.listener(|this, _: &search::actions::StartFetching, _, cx| {
                    this.start_fetching(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &topic::actions::ShowTopic, _, cx| {
                this.show_topic(cx);
            }))
            .on_action(cx.listener(|this, _: &topic::actions::Close, _, cx| {
                this.close_topic(cx);
            }))
            .on_action(cx.listener(|this, _: &topic::actions::ScrollDown, _, cx| {
                this.scroll_topic(true, cx);
            }))
            .on_action(cx.listener(|this, _: &topic::actions::ScrollUp, _, cx| {
                this.scroll_topic(false, cx);
            }))
            .on_action(cx.listener(|this, a: &topic::actions::OpenLink, w, cx| {
                this.open_topic_link(a, w, cx);
            }))
            .on_action(
                cx.listener(|this, a: &topic::actions::ToggleSpoilers, _, cx| {
                    this.toggle_topic_spoilers(a, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &topic::actions::Edit, w, cx| {
                this.edit_topic(w, cx);
            }))
            .on_action(cx.listener(|this, _: &room_info::actions::Open, w, cx| {
                this.open_room_info(w, cx);
            }))
            .on_action(cx.listener(|this, _: &room_info::actions::GoTo, w, cx| {
                this.go_to_info(w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &room_info::actions::CopyAddress, _, cx| {
                    this.copy_room_name(true, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &room_info::actions::CopyId, _, cx| {
                this.copy_room_name(false, cx);
            }))
            .on_action(
                cx.listener(|this, _: &room_info::actions::ExportKeys, w, cx| {
                    this.export_room_keys(w, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &person::actions::Open, w, cx| {
                this.open_person((a.panel, a.user), false, w, cx);
            }))
            .on_action(cx.listener(|this, a: &person::actions::OpenRight, w, cx| {
                this.open_person((a.panel, a.user), true, w, cx);
            }))
            .on_action(cx.listener(|this, _: &person::actions::Refresh, _, cx| {
                this.refresh_person(false, cx);
            }))
            .on_action(
                cx.listener(|this, _: &person::actions::CheckDevices, _, cx| {
                    this.refresh_person(true, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &person::actions::CopyId, _, cx| {
                this.copy_person_id(cx);
            }))
            .on_action(
                cx.listener(|this, _: &person::actions::ViewPicture, w, cx| {
                    this.view_person_picture(w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &person::actions::LoadBanner, _, cx| {
                this.load_person_banner(cx);
            }))
            .on_action(
                cx.listener(|this, _: &person::actions::ToggleFields, _, cx| {
                    this.toggle_person(person::Part::Fields, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::ToggleDevices, _, cx| {
                    this.toggle_person(person::Part::Devices, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::ToggleRooms, _, cx| {
                    this.toggle_person(person::Part::Rooms, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::SelectNextRoom, _, cx| {
                    this.step_mutual(Step::Next, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::SelectPreviousRoom, _, cx| {
                    this.step_mutual(Step::Prev, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::NextAccount, _, cx| {
                    this.next_mutual_account(cx);
                }),
            )
            .on_action(cx.listener(|this, a: &person::actions::OpenRoom, w, cx| {
                this.open_mutual((a.room, a.account), w, cx);
            }))
            .on_action(cx.listener(|this, _: &person::actions::Message, w, cx| {
                this.message_person(w, cx);
            }))
            .on_action(cx.listener(|this, _: &person::actions::StartChat, w, cx| {
                this.start_person_chat(w, cx);
            }))
            .on_action(cx.listener(|this, _: &person::actions::CancelChat, _, cx| {
                this.cancel_person_chat(cx);
            }))
            .on_action(
                cx.listener(|this, _: &person::actions::SelectNextDevice, _, cx| {
                    this.step_device(Step::Next, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::SelectPreviousDevice, _, cx| {
                    this.step_device(Step::Prev, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &person::actions::BlockDevice, _, cx| {
                    this.ask_to_block(a.device, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::BlockPerson, _, cx| {
                    this.ask_to_block_all(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &person::actions::BlockHere, _, cx| {
                this.answer_block(device_blocks::BlockAnswer::Here, cx);
            }))
            .on_action(
                cx.listener(|this, _: &person::actions::BlockForAll, _, cx| {
                    this.answer_block(device_blocks::BlockAnswer::All, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::BlockForOthers, _, cx| {
                    this.answer_block(device_blocks::BlockAnswer::Others, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &person::actions::CancelBlock, _, cx| {
                    this.cancel_block(cx);
                }),
            )
            .on_action(cx.listener(|this, _: &person::actions::Verify, w, cx| {
                this.verify_person(w, cx);
            }))
            .on_action(cx.listener(|this, a: &members::actions::Select, _, cx| {
                this.select_member(a.member, cx);
            }))
            .on_action(
                cx.listener(|this, a: &space_browser::actions::Select, _, cx| {
                    let _listed = this.browser_select_entry(a.entry, a.list, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &space_browser::actions::SelectLeaveRoom, _, cx| {
                    this.browser_select_leave_room(a.room, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &threads::actions::SelectRow, _, cx| {
                this.select_thread_row(a.row, cx);
            }))
            .on_action(cx.listener(|this, a: &threads::actions::Select, _, cx| {
                this.select_thread_entry(a.thread, cx);
            }))
            .on_action(cx.listener(|this, a: &focused::actions::SelectRow, _, cx| {
                this.select_event_row(a.row, cx);
            }))
            .on_action(
                cx.listener(|this, _: &focused::actions::SelectNextRow, _, cx| {
                    this.move_event_row(Move::Next, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &focused::actions::SelectPrevRow, _, cx| {
                    this.move_event_row(Move::Prev, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &focused::actions::SelectOldestRow, _, cx| {
                    this.move_event_row(Move::Oldest, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &focused::actions::SelectNewestRow, _, cx| {
                    this.move_event_row(Move::Newest, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &focused::actions::HalfPageDown, _, cx| {
                    this.move_event_row(PageMove::HalfDown, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &focused::actions::HalfPageUp, _, cx| {
                    this.move_event_row(PageMove::HalfUp, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &focused::actions::PageDown, _, cx| {
                this.move_event_row(PageMove::Down, cx);
            }))
            .on_action(cx.listener(|this, _: &focused::actions::PageUp, _, cx| {
                this.move_event_row(PageMove::Up, cx);
            }))
            .on_action(
                cx.listener(|this, _: &members::actions::OpenRequests, w, cx| {
                    this.open_shown_requests(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::OpenMembers, w, cx| {
                    this.open_members(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::ToggleMembers, w, cx| {
                    this.toggle_sidebar(SidebarList::Members, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::FocusMembers, w, cx| {
                    this.focus_sidebar(SidebarList::Members, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::LeaveSidebar, w, cx| {
                    this.leave_sidebar(w, cx);
                }),
            )
            .map(|d| membership::on_actions(d, cx))
            .map(|d| room_preview::on_actions(d, cx))
            .map(|d| room_commands::on_actions(d, cx))
            .map(|d| reason_field::on_actions(d, cx))
            .map(|d| acting::on_actions(d, cx))
            .map(|d| deleting::on_actions(d, cx))
            .map(|d| knocking::on_actions(d, cx))
            .map(|d| share_history::on_actions(d, cx))
            .map(|d| share_ahead::on_actions(d, cx))
            .map(|d| manage::on_actions(d, cx))
            .map(|d| upgrade::on_actions(d, cx))
            .map(|d| several::on_actions(d, cx))
            .map(|d| members::on_acts(d, cx))
            .on_action(cx.listener(|this, _: &invites::actions::OpenSpace, w, cx| {
                this.open_space_invite(w, cx);
            }))
            .map(|d| nav_ticks::on_ticks(d, cx))
            .on_action(cx.listener(|this, _: &invites::actions::Open, w, cx| {
                this.open_invite(w, cx);
            }))
            .on_action(cx.listener(|this, _: &invites::actions::Send, w, cx| {
                this.send_invite(w, cx);
            }))
            .on_action(cx.listener(|this, _: &invites::actions::Cancel, w, cx| {
                this.cancel_invite(w, cx);
            }))
            .on_action(cx.listener(|this, _: &invites::actions::NextField, w, cx| {
                this.next_invite_field(w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &invites::actions::SelectNext, _, cx| {
                    this.step_invitee(MenuStep::Next, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &invites::actions::SelectPrev, _, cx| {
                    this.step_invitee(MenuStep::Previous, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &invites::actions::Take, w, cx| {
                this.take_invitee(a.user.map(UserKey), w, cx);
            }))
            .on_action(
                cx.listener(|this, action: &invites::actions::RetryWithHistory, _, cx| {
                    this.choose_for_invite(invites::Choice::Retry, action.invite, cx);
                }),
            )
            .on_action(cx.listener(
                |this, action: &invites::actions::SendWithoutHistory, _, cx| {
                    this.choose_for_invite(invites::Choice::WithoutHistory, action.invite, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &members::actions::SelectNext, _, cx| {
                    this.step_member(Step::Next, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::SelectPrev, _, cx| {
                    this.step_member(Step::Prev, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &members::actions::Refresh, _, cx| {
                this.refresh_members(cx);
            }))
            .on_action(
                cx.listener(|this, _: &members::actions::NextMembership, _, cx| {
                    this.switch_membership(true, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::PrevMembership, _, cx| {
                    this.switch_membership(false, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::FocusFilter, w, cx| {
                    this.focus_member_filter(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::ClearFilter, w, cx| {
                    this.leave_member_filter(true, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &members::actions::LeaveFilter, w, cx| {
                    this.leave_member_filter(false, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &members::actions::OpenChat, w, cx| {
                this.open_member_chat(w, cx);
            }))
            .on_action(cx.listener(|this, _: &members::actions::StartDm, w, cx| {
                this.start_member_dm(w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &members::actions::CancelStartDm, _, cx| {
                    this.cancel_member_dm(cx);
                }),
            )
            .on_action(cx.listener(|this, a: &verification::actions::Open, w, cx| {
                this.open_verification(a, w, cx);
            }))
            .on_action(
                cx.listener(|this, a: &verification::actions::Select, _, cx| {
                    this.select_flow(a.flow, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::SelectNext, _, cx| {
                    this.step_verification(Step::Next, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::SelectPrev, _, cx| {
                    this.step_verification(Step::Prev, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::Accept, _, cx| {
                    this.flow_action(kyubi_core::key_verification::FlowAction::Accept, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::StartSas, _, cx| {
                    this.flow_action(kyubi_core::key_verification::FlowAction::StartSas, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::AcceptSas, _, cx| {
                    this.flow_action(kyubi_core::key_verification::FlowAction::AcceptSas, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::Confirm, _, cx| {
                    this.flow_action(kyubi_core::key_verification::FlowAction::Confirm, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::Cancel, _, cx| {
                    this.flow_action(kyubi_core::key_verification::FlowAction::Cancel, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::VerifyDevice, _, cx| {
                    this.verify_device(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::NoteIdentity, _, cx| {
                    this.note_own_identity(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::SetUpRecovery, _, cx| {
                    this.set_up_recovery(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::CopyRecoveryKey, _, cx| {
                    this.copy_recovery_key(cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &verification::actions::DismissRecoveryKey, _, cx| {
                    this.dismiss_recovery_key(cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &verification::actions::EnterRecoveryKey, w, cx| {
                    this.enter_recovery_key(w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &verification::actions::SubmitRecoveryKey, w, cx| {
                    this.submit_recovery_key(w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &verification::actions::CancelRecoveryKey, w, cx| {
                    this.cancel_recovery_key(w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &verification::actions::ExportKeys, w, cx| {
                    this.export_keys(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::ImportKeys, w, cx| {
                    this.import_keys(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::SubmitKeyFile, w, cx| {
                    this.submit_key_file(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::CancelKeyFile, w, cx| {
                    this.cancel_key_file(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::RenewRecoveryKey, _, cx| {
                    this.ask_new_recovery_key(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::ResetIdentity, _, cx| {
                    this.ask_identity_reset(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::ConfirmQuestion, _, cx| {
                    this.confirm_question(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::CancelQuestion, _, cx| {
                    this.cancel_question(cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &verification::actions::SubmitResetPassword, w, cx| {
                    this.submit_reset_password(w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &verification::actions::OpenApproval, _, cx| {
                    this.open_approval(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::CopyApproval, _, cx| {
                    this.copy_approval(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::ResetApproved, _, cx| {
                    this.reset_move(
                        kyubi_matrix::account::identity_reset::ResetMove::Approved,
                        cx,
                    );
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::RetryReset, _, cx| {
                    this.reset_move(kyubi_matrix::account::identity_reset::ResetMove::Retry, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &verification::actions::CancelReset, _, cx| {
                    this.reset_move(kyubi_matrix::account::identity_reset::ResetMove::Cancel, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &verification::actions::RequestVerification, w, cx| {
                    this.request_member_verification(w, cx);
                },
            ))
            .on_action(cx.listener(|this, _: &reporting::actions::Send, w, cx| {
                this.send_report(w, cx);
            }))
            .on_action(cx.listener(
                |this, _: &account_manager::manager_actions::SelectNext, _, cx| {
                    this.step_manager(Step::Next, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &account_manager::manager_actions::SelectPrev, _, cx| {
                    this.step_manager(Step::Prev, cx);
                },
            ))
            .on_action(cx.listener(
                |this, a: &account_manager::manager_actions::Select, _, cx| {
                    let at = a.account.checked_sub(1).and_then(|i| u32::try_from(i).ok());
                    if let Some(at) = at {
                        this.step_manager(Step::To(at), cx);
                    }
                },
            ))
            .on_action(cx.listener(
                |this, _: &account_manager::manager_actions::RenameDevice, _, cx| {
                    this.open_rename(cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &account_manager::manager_actions::RemoveAccount, _, cx| {
                    this.open_removal(kyubi_core::storage::RemovalKind::Remove, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &account_manager::manager_actions::ForgetAccount, _, cx| {
                    this.open_removal(kyubi_core::storage::RemovalKind::ForgetLocally, cx);
                },
            ))
            .on_action(cx.listener(|this, a: &account_page::actions::Edit, w, cx| {
                let _opened = this.open_page(a.account, w, cx);
            }))
            .on_action(
                cx.listener(|this, a: &account_page::actions::Connection, w, cx| {
                    this.open_connection(a.account, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &account_page::actions::NewTorCircuit, _, cx| {
                    this.reconnect(a.account, false, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &account_page::actions::NewExit, w, cx| {
                    this.new_exit(a.account, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &exits_sheet::actions::Open, w, cx| {
                this.open_exits(w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::FetchMullvad, w, cx| {
                    this.fetch_exit_list(ExitSource::Mullvad, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::FetchIvpn, w, cx| {
                    this.fetch_exit_list(ExitSource::Ivpn, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::LoadFile, w, cx| {
                    this.choose_exit_list(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::ForgetMullvad, w, cx| {
                    this.forget_exit_list(ExitSource::Mullvad, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::ForgetIvpn, w, cx| {
                    this.forget_exit_list(ExitSource::Ivpn, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::ForgetOwn, w, cx| {
                    this.forget_exit_list(ExitSource::Own, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::PickMullvad, w, cx| {
                    this.pick_exit(ExitSource::Mullvad, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::PickIvpn, w, cx| {
                    this.pick_exit(ExitSource::Ivpn, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &exits_sheet::actions::PickOwn, w, cx| {
                    this.pick_exit(ExitSource::Own, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &exits_sheet::actions::Close, w, cx| {
                this.close_exits(w, cx);
            }))
            .on_action(
                cx.listener(|this, a: &account_page::actions::TorCircuit, w, cx| {
                    this.open_circuit(a.account, w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &account_page::actions::ToggleCircuitAddresses, _, cx| {
                    this.toggle_circuit_addresses(cx);
                },
            ))
            .on_action(
                cx.listener(|this, a: &account_page::actions::ConnectAsBefore, _, cx| {
                    this.reconnect(a.account, true, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &account_page::actions::Pause, _, cx| {
                    this.pause_meant(a.account, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &account_page::actions::Resume, _, cx| {
                    this.connect_meant(a.account, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &account_page::actions::Devices, w, cx| {
                    this.open_devices(a.account, a.device, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &account_page::actions::Remove, w, cx| {
                    this.ask_removal(a.account, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &account_page::actions::Deactivate, w, cx| {
                    this.ask_deactivation(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &connection_form::actions::UseConnection, w, cx| {
                    this.connection_step(connection_form::ConnectAct::Use(a.connection), w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &connection_form::actions::NextConnection, w, cx| {
                    this.connection_step(connection_form::ConnectAct::Next, w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &connection_form::actions::Submit, w, cx| {
                    this.connection_step(connection_form::ConnectAct::Submit, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &connection_form::actions::Cancel, w, cx| {
                    this.connection_step(connection_form::ConnectAct::Cancel, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, a: &devices_sheet::actions::Select, w, cx| {
                    let at = a.place.checked_sub(1).and_then(|i| u32::try_from(i).ok());
                    if let Some(at) = at {
                        this.devices_step(devices_sheet::DevicesAct::Move(Step::To(at)), w, cx);
                    }
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::SelectNext, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::Move(Step::Next), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::SelectPrev, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::Move(Step::Prev), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::Refresh, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::Refresh, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::ToggleAddresses, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::ToggleAddresses, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::Rename, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::Rename, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::SignOut, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::SignOut, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::SignOutOthers, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::SignOutOthers, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::ManageOnPage, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::ManageOnPage, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::OpenPage, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::OpenPage, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::CopyPage, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::CopyPage, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &devices_sheet::actions::Close, w, cx| {
                    this.devices_step(devices_sheet::DevicesAct::Close, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &deed_dialog::actions::Confirm, w, cx| {
                    this.deed_step(deed_dialog::DeedAct::Confirm, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &deed_dialog::actions::SendPassword, w, cx| {
                    this.deed_step(deed_dialog::DeedAct::SendPassword, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &deed_dialog::actions::ToggleErase, w, cx| {
                    this.deed_step(deed_dialog::DeedAct::ToggleErase, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &deed_dialog::actions::OpenPage, w, cx| {
                    this.deed_step(deed_dialog::DeedAct::OpenPage, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &deed_dialog::actions::CopyPage, w, cx| {
                    this.deed_step(deed_dialog::DeedAct::CopyPage, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &deed_dialog::actions::ForgetHere, w, cx| {
                    this.deed_step(deed_dialog::DeedAct::ForgetHere, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &deed_dialog::actions::Cancel, w, cx| {
                    this.deed_step(deed_dialog::DeedAct::Cancel, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &removal::removal_actions::Confirm, w, cx| {
                    this.removal_step(removal::RemovalAct::Confirm, w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &removal::removal_actions::ConfirmKeyLoss, w, cx| {
                    this.removal_step(removal::RemovalAct::ConfirmKeyLoss, w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &removal::removal_actions::Cancel, w, cx| {
                    this.removal_step(removal::RemovalAct::Cancel, w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &removal::removal_actions::SetUpRecoveryFirst, w, cx| {
                    this.removal_step(removal::RemovalAct::SetUpRecoveryFirst, w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &removal::removal_actions::ExportKeysFirst, w, cx| {
                    this.removal_step(removal::RemovalAct::ExportKeysFirst, w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &account_manager::rename_actions::Continue, w, cx| {
                    this.rename_step(account_manager::RenameAct::Continue, w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &account_manager::rename_actions::Generate, w, cx| {
                    this.rename_step(account_manager::RenameAct::Generate, w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &account_manager::rename_actions::Submit, w, cx| {
                    this.rename_step(account_manager::RenameAct::Submit, w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &account_manager::rename_actions::SendAnyway, w, cx| {
                    this.rename_step(account_manager::RenameAct::SendAnyway, w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &account_manager::rename_actions::RemoveName, w, cx| {
                    this.rename_step(account_manager::RenameAct::RemoveName, w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &account_manager::rename_actions::ConfirmRemoval, w, cx| {
                    this.rename_step(account_manager::RenameAct::ConfirmRemoval, w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &account_manager::rename_actions::Cancel, w, cx| {
                    this.rename_step(account_manager::RenameAct::Cancel, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &reporting::actions::Cancel, w, cx| {
                this.cancel_report(w, cx);
            }))
            .map(|root| Self::poll_dialog_root(root, cx))
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::Send, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Send, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::SendToRooms, w, cx| {
                    this.review_step(attachment_review::ReviewStep::SendToRooms, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::Cancel, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Cancel, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::NameByType, w, cx| {
                    this.review_step(
                        attachment_review::ReviewStep::Name(NameMode::Neutral),
                        w,
                        cx,
                    );
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::NameRandom, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Name(NameMode::Random), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::NameHash, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Name(NameMode::Hash), w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &attachment_review::actions::NameOriginal, w, cx| {
                    this.review_step(
                        attachment_review::ReviewStep::Name(NameMode::Original),
                        w,
                        cx,
                    );
                },
            ))
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::NextName, w, cx| {
                    this.review_step(attachment_review::ReviewStep::NextName, w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &attachment_review::actions::ToggleReplyBell, w, cx| {
                    this.review_step(attachment_review::ReviewStep::ToggleReplyBell, w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &attachment_review::actions::ToggleOriginalQuality, w, cx| {
                    this.review_step(attachment_review::ReviewStep::ToggleOriginalQuality, w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::MakeCopy, w, cx| {
                    this.review_step(attachment_review::ReviewStep::MakeCopy, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::PlayPicture, w, cx| {
                    this.review_step(attachment_review::ReviewStep::PlayPicture, w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &attachment_review::actions::ConfirmFindings, w, cx| {
                    this.review_step(attachment_review::ReviewStep::ConfirmFindings, w, cx);
                },
            ))
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::NextControl, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Move(Step::Next), w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::PrevControl, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Move(Step::Prev), w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &attachment_review::actions::PressControl, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Press, w, cx);
                },
            ))
            .on_action(cx.listener(|this, _: &broadcast::actions::Stop, _, cx| {
                this.stop_broadcast(cx);
            }))
            .on_action(
                cx.listener(|this, _: &broadcast::actions::RetryFailed, w, cx| {
                    this.retry_broadcast(w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &broadcast::actions::DismissFailed, _, cx| {
                    this.dismiss_unsent(cx);
                }),
            )
            // Before all that hears the pointer.
            .child(edges::edges(
                self.viewer.is_some(),
                std::rc::Rc::clone(&self.edge_press),
            ))
            .child(Self::side_buttons(cx))
            // Before every field, whose own handler then goes before this.
            .children(Self::types_through(cx))
            .child(self.render_window_bar(window, cx))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_grow(1.)
                    .min_h_0()
                    .relative()
                    .when(one_ground, |d| d.bg(t.background))
                    .when_some(shape::gap(), |d, gap| {
                        // In a maximized window what is at the screen's edge
                        // stays there, where the pointer finds it without
                        // aiming (D812).
                        let filled = window.is_maximized() || window.is_fullscreen();
                        let edge = || div().absolute().when_some(in_gaps, Styled::bg);
                        let gap = scaled(gap);
                        let above = edge().top_0().left_0().right_0().h(gap);
                        let below = edge().bottom_0().left_0().right_0().h(gap);
                        let beside = || edge().top(gap).bottom(gap).w(gap);
                        d.pt(gap).child(above).when(!filled, |d| {
                            d.px(gap)
                                .pb(gap)
                                .child(below)
                                .child(beside().left_0())
                                .child(beside().right_0())
                        })
                    })
                    .children(shadows(true))
                    .map(|d| {
                        let between = left.beside.is_some();
                        d.children(left.beside)
                            .children(seam(between, Axis::Horizontal))
                    })
                    .child(
                        div()
                            .relative()
                            .flex()
                            .flex_col()
                            .flex_grow(1.)
                            .min_w_0()
                            .child(
                                div()
                                    .id("region-centre")
                                    .role(Role::Main)
                                    .aria_label("Centre")
                                    .accessibility_id("kyubi.region.centre")
                                    .flex()
                                    .flex_grow(1.)
                                    .min_h_0()
                                    .children(centre),
                            )
                            .children(seam(bottom.beside.is_some(), Axis::Vertical))
                            .children(bottom.beside)
                            .children(left.over)
                            .children(right.over)
                            .children(bottom.over),
                    )
                    .children(seam(right.beside.is_some(), Axis::Horizontal))
                    .children(right.beside)
                    .children(shadows(false)),
            )
            // Heard, and drawn as nothing, also while the bar is hidden.
            .child(self.render_announcer())
            .child(self.render_tasks_said())
            .children(self.vim_spoken())
            .children(self.render_theme_fonts())
            .children(self.render_status_bar(cx))
            .child(self.render_failures())
            .child(self.which_key.clone())
            .children(self.dialog_shade())
            .children(self.palette.clone())
            .children(self.viewer.clone())
            .children(self.render_link_panel(window, cx))
            // Over the viewer, whose elements it labels too.
            .children(self.render_hints(cx))
            .children(self.render_pointing(window))
            .children(self.menu.clone())
            .children(self.quiet.dialog.clone())
            .children(self.room_picker.clone())
            .children(self.layout_list.clone())
            .children(self.freeze_reports.clone())
            .children(self.render_broadcast(window, cx))
            // Last, so that they are over all else.
            .child(self.render_badges(cx))
            .child(self.render_wheel(cx))
            .into_any_element()
    }
}

/// An account the workspace starts to mirror: a new login's or a restored
/// one's.
struct AccountStart {
    acct: kyubi_matrix::storage::AcctId,
    user_id: Option<String>,
    handle: Arc<dyn kyubi_matrix::account::actor::AccountHandle>,
    added: kyubi_matrix::storage::Added,
    profile: String,
    homeserver: String,
    network: kyubi_matrix::storage::NetworkPolicy,
    state: AccountState,
}

/// Applies an account's events to its mirror, at `index`, until the actor's
/// channel closes or the workspace is gone.
/// What the status line says when accounts were not started because
/// `network.tor.required` is on (NP-4). It names no account, so it is right
/// for one and for several.
const TOR_REQUIRED: &str =
    "Not started: network.tor.required is on, and accounts that do not use Tor may not connect";

/// What it says when an account was not started because one of its databases
/// is gone beside a copy of it, or may not be on the disk yet (Q920).
const DATABASE_SHUT: &str = "Not started: a database of the account is missing or was not safely \
     written. Its files were left as they are";

async fn drain_events(
    this: &WeakEntity<Workspace>,
    cx: &mut gpui::AsyncApp,
    index: usize,
    mut events: kyubi_matrix::account::actor::Events,
) {
    let Ok(run) = this.update(cx, |this, _| this.reroutes.run_of(index)) else {
        return;
    };
    while let Some(event) = events.recv().await {
        let applied = this.update(cx, |this, cx| {
            // What an actor still says after another has taken its place is
            // about lists that are gone (D541).
            let current = this.reroutes.run_of(index) == run;
            if current {
                this.account_event(index, event, cx);
            }
            current
        });
        if !applied.unwrap_or(false) {
            return;
        }
    }
    let _gone = this.update(cx, |this, cx| {
        if this.reroutes.run_of(index) == run {
            this.actor_gone(index, cx);
        }
    });
}

impl Workspace {
    /// Applies one event of the account at `index` to its mirror and the
    /// views that show it: the body of the account's drain, which the
    /// workspace walk calls directly.
    fn account_event(
        &mut self,
        index: usize,
        event: kyubi_matrix::account::actor::AccountEvent,
        cx: &mut Context<'_, Self>,
    ) {
        // An account that moves to another profile leaves its slot before
        // its actor has ended, and what the actor still says is about lists
        // that are gone (B194).
        if self.accounts.get(index).is_none_or(|a| a.removed) {
            return;
        }
        // It changes nothing that is drawn: no frame is asked for (D1155).
        if let kyubi_matrix::account::actor::AccountEvent::AvatarsPutOff { wants } = &event {
            self.avatars.put_off(index, wants);
            return;
        }
        let this = self;
        // The announcer hears what failed to send, read against the rows
        // held before the event, and a lost Tor connection (`announcer.rs`).
        let failed = this.failed_sends(index, &event);
        this.note_bots(index, &event);
        let state = match &event {
            kyubi_matrix::account::actor::AccountEvent::State(state) => Some(*state),
            _ => None,
        };
        // A space browser's hierarchy belongs to the browser,
        // not to the account's mirror.
        let event = match event {
            kyubi_matrix::account::actor::AccountEvent::Hierarchy { browser, update } => {
                this.apply_hierarchy(index, browser, update);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Threads(event) => {
                this.thread_event(index, event, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Avatar { avatar, image } => {
                this.avatar_loaded(index, avatar, &image);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Preview {
                preview,
                room,
                answer,
            } => {
                this.preview_answered(index, room, preview, answer, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::TextPreview { file, room, answer } => {
                this.text_answered((index, room, file), answer, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::FileFacts { file, room, answer } => {
                this.file_looked_at(index, room, file, answer, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::OlderPhotos(older) => {
                this.older_photos_counted(index, older, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::KeysSaved { saved, all } => {
                this.keys_saved(index, (saved, all), cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Waits(now) => {
                this.wait_heard(index, now, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Upload(now) => {
                this.upload_heard(index, now, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::ImagePacks { room, packs } => {
                this.packs_loaded(index, room, packs, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::BotCommands {
                room,
                commands,
                listing,
            } => {
                this.bots_loaded(index, room, commands, listing, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Quotes { room } => {
                this.drafts.quotes_changed(index, room);
                this.linked_changed(index, room, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Pins(event) => {
                this.pins.apply(index, event);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Members(event) => {
                this.members_event(index, event, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Requests(told) => {
                this.requests_told(index, told, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Answered(answered) => {
                this.request_answered(index, answered, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Moderation(event) => {
                this.manage_event(index, event, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Search(event) => {
                this.search_event(index, event, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::History(now) => {
                this.search_history_event(index, now.stands, cx);
                this.history_heard(index, now, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::RoomInfo(event) => {
                this.room_info_event(index, event, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Person(event) => {
                this.person_event(index, event, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Focused(event) => {
                this.focused.apply(index, event);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::RoomPreview(state) => {
                this.preview_event(index, state);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Notification(facts) => {
                this.notified(index, &facts, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::SpaceSettings { key, values } => {
                this.space_orders_reported(index, &key, &values, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Unread(facts) => {
                this.note_arrived(index, &facts);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Looks(event) => {
                this.inbox.looks(index, event);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::ReadUpTo { room, part, at } => {
                this.read_up_to(index, room, part, at);
                this.dismiss_read(cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::ReadThere(there) => {
                this.read_there(index, there);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Deleted(event) => {
                this.note_deleted(event);
                this.dismiss_deleted(event, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Arrived(times) => {
                this.arrived.told(index, times);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Activity(rooms) => {
                this.heard_activity(index, rooms);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::PutOut(list) => {
                this.put_out_told(index, list, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Invited(invitation) => {
                this.invited(index, &invitation, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::PutOutNotifies(facts) => {
                this.put_out_notifies(index, *facts, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::DeletedByOthers(list) => {
                this.deletions_told(index, list, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Mutes(mutes) => {
                this.mutes_told(index, mutes, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::TorRequired => {
                this.status = Some(TOR_REQUIRED.into());
                None
            }
            kyubi_matrix::account::actor::AccountEvent::SpaceOrderNotShared => {
                this.status = Some(StatusLine::failed(
                    "The homeserver did not take the order of the spaces: it stays on this \
                     computer",
                ));
                None
            }
            kyubi_matrix::account::actor::AccountEvent::DatabaseShut => {
                this.status = Some(StatusLine::failed(DATABASE_SHUT));
                None
            }
            kyubi_matrix::account::actor::AccountEvent::Identities => {
                this.identities_changed(index, cx);
                this.mark_devices(index, cx);
                None
            }
            // A failed invite waits for the user's choice in its
            // room's timelines (`invites.rs`).
            kyubi_matrix::account::actor::AccountEvent::InviteFailed { invite, room } => {
                this.invite_failed(index, invite, room, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::OfferedHistory { room, offers } => {
                this.history_offered(index, room, offers, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::LackingKeys { room, people } => {
                this.keys_lacking(index, room, people, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::SharingAhead(run) => {
                this.shares_ahead(index, run, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::AheadNotNoted { space } => {
                this.ahead_not_noted(index, space);
                None
            }
            // The account's verifications and its device,
            // recovery and backup states belong to its
            // verification panel (`verification.rs`).
            event @ (kyubi_matrix::account::actor::AccountEvent::Verification { .. }
            | kyubi_matrix::account::actor::AccountEvent::Recovery(_)
            | kyubi_matrix::account::actor::AccountEvent::Backup(_)
            | kyubi_matrix::account::actor::AccountEvent::Device(_)
            | kyubi_matrix::account::actor::AccountEvent::IdentityReset(_)
            | kyubi_matrix::account::actor::AccountEvent::OwnIdentity { .. }
            | kyubi_matrix::account::actor::AccountEvent::NewRecoveryKey(_)) => {
                this.verification_event(index, event, cx);
                this.mark_devices(index, cx);
                // Another device may have been verified.
                this.privacy_account_changed(index, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::NetworkPulse(pulse) => {
                this.receive_network_pulse(index, pulse, cx);
                None
            }
            kyubi_matrix::account::actor::AccountEvent::NetworkChanged => {
                this.network_map_changed(index, cx);
                None
            }
            event => Some(event),
        };
        let place = this.nav_place();
        let before = this.open_row_before(index);
        if let (Some(event), Some(account)) = (event, this.accounts.get_mut(index)) {
            let acct = account.acct.to_string();
            this.features
                .before_event(index, &acct, &account.handle, account.state, &event, cx);
            // The kinds of a batch of changes to the account's
            // spaces: the core says which tab the navigator
            // browses once the batch is applied (RL-16).
            let spaces_batch = nav_tab::spaces_batch(&event);
            // The first rooms of an actor that took another's place are the
            // whole list again.
            match &event {
                kyubi_matrix::account::actor::AccountEvent::Rooms(_)
                    if this.reroutes.first_rooms(index) =>
                {
                    account.rooms.clear();
                }
                kyubi_matrix::account::actor::AccountEvent::TabRooms { .. }
                    if this.reroutes.first_tab_rooms(index) =>
                {
                    account.tab_rooms.clear();
                }
                _ => {}
            }
            // New messages at a loaded timeline's end, which
            // the core's announcer hears (`announcer.rs`), read
            // against the rows the mirror holds before the batch.
            let synced = matches!(
                event,
                kyubi_matrix::account::actor::AccountEvent::State(AccountState::Syncing)
            );
            let heard = announcer::added_rows(&event, &account.timelines);
            let rooms = matches!(event, kyubi_matrix::account::actor::AccountEvent::Rooms(_));
            let space_children = matches!(
                event,
                kyubi_matrix::account::actor::AccountEvent::SpaceChildren(_)
            );
            let named = matches!(
                event,
                kyubi_matrix::account::actor::AccountEvent::Profile(_)
            );
            let levels = matches!(
                event,
                kyubi_matrix::account::actor::AccountEvent::Levels(_)
                    | kyubi_matrix::account::actor::AccountEvent::RoomMentions(_)
                    | kyubi_matrix::account::actor::AccountEvent::AccountMuted(_)
            );
            // What a gate reads changed, so what the rows show
            // may have too.
            let gates = matches!(
                event,
                kyubi_matrix::account::actor::AccountEvent::ServerFacts(_)
                    | kyubi_matrix::account::actor::AccountEvent::RoomFacts { .. }
                    | kyubi_matrix::account::actor::AccountEvent::RoomSettings { .. }
            );
            // So did what decides whether a file is looked at or marked
            // (`file_facts.rs`).
            let looks = match &event {
                kyubi_matrix::account::actor::AccountEvent::RedactRights { room, .. } => {
                    Some(Some(*room))
                }
                kyubi_matrix::account::actor::AccountEvent::RoomSettings { .. } => Some(None),
                _ => None,
            };
            if let Some(room) = looks {
                this.file_facts.ask_again(Some(index), room);
            }
            // A timeline's batch goes to the mirror through the
            // core's calls, and then to the panels' lists.
            let timeline = match event {
                kyubi_matrix::account::actor::AccountEvent::Timeline {
                    room,
                    diffs,
                    carried,
                } => Some((room, account.apply_timeline(room, diffs, &carried))),
                event => {
                    account.apply(event);
                    None
                }
            };
            if let Some((room, _)) = &timeline
                && this.forget_deleted_files(index, *room)
            {
                this.privacy_changed(cx);
            }
            let rebuilt = this.features.take_rebuilt();
            for &(account, room) in &rebuilt {
                this.lists.rebuilt(account, room);
                this.timelines_changed(account, cx);
            }
            for account in this.features.take_moved() {
                this.timelines_changed(account, cx);
            }
            for (account, room) in rebuilt {
                this.reader_page_lost(account, room, cx);
            }
            if index == this.nav.account {
                this.keep_selected(place);
            }
            this.settle_reveal(cx);
            this.settle_arrival(cx);
            this.settle_joined(index, cx);
            this.follow_open_room(before, cx);
            if levels {
                this.everyone_counts_again(index);
                this.inbox_is_stale();
            }
            if rooms {
                this.inbox.rooms_changed();
                this.privacy_rooms_changed(index, cx);
                this.network_map_changed(index, cx);
            }
            if space_children {
                this.network_map_changed(index, cx);
            }
            // Two accounts may have one name now.
            if named {
                this.privacy_changed(cx);
            }
            if rooms {
                this.read_invitations_again(index, cx);
                this.forget_answers_of_joined(index);
            }
            // What failed while the account was away may load now.
            if synced {
                this.avatars.ask_again(Some(index));
                this.previews.ask_again(Some(index));
                this.previews_let_go(index, cx);
                this.texts.ask_again(Some(index));
                this.file_facts.ask_again(Some(index), None);
                this.packs.ask_again(index);
                // A restored panel that waits for this account is
                // asked about again (D110).
                this.account_synced(index, cx);
                this.privacy_account_changed(index, cx);
                this.network_map_changed(index, cx);
            }
            if let Some(batch) = spaces_batch {
                this.spaces_changed(index, &batch);
                this.browse_found(index, &batch, cx);
                this.network_map_changed(index, cx);
            }
            if let Some((room, batch)) = timeline {
                this.timeline_batch(index, room, &batch, cx);
                this.settle_landing(cx);
            }
            // The bar over the messages offers to delete them by it.
            if let Some(Some(room)) = looks {
                this.count_messages_in(index, room);
            }
            if gates {
                this.rows_shown_changed(index, cx);
                this.modules_resolved(index, cx);
                this.settle_forward(index);
            }
            if let Some((room, rows)) = heard {
                this.heard_rows(index, room, &rows, cx);
            }
        }
        this.heard_failed(index, failed, cx);
        if let Some(state) = state {
            this.hear_tor(index, state, cx);
            this.photos_follow(index, state, cx);
            this.hear_outage(index, state, cx);
            this.look_whether_unused(index, cx);
        }
        this.data_revision += 1;
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::navigator::Step;

    use super::move_in;

    /// The shell's conversion around the core's selection move: an empty
    /// list has no selection, moves stop at the ends, and a place the list
    /// has outgrown comes back to its last item.
    #[test]
    fn selection_moves_go_through_the_core() {
        assert_eq!(move_in(Some(0), 0, Step::Next), None);
        assert_eq!(move_in(Some(0), 3, Step::Next), Some(1));
        assert_eq!(move_in(Some(2), 3, Step::Next), Some(2));
        assert_eq!(move_in(Some(0), 3, Step::Prev), Some(0));
        assert_eq!(move_in(None, 3, Step::Prev), Some(2));
        assert_eq!(move_in(Some(7), 3, Step::Prev), Some(2));
    }
}
