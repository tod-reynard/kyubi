// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `Workspace` entity: it owns the core's [`Layout`], reconciles GPUI
//! elements from it after every edit, and turns each action into exactly one
//! `kyubi-core::layout` edit ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#reconcile-into-gpui-entities)).
//! It decides nothing about the layout itself (D8, D15, D17): where a panel
//! goes, which group takes focus and what is drawn are the core's answers.

use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable as _, Hsla, IntoElement, ParentElement,
    Pixels, Render, Role, SharedString, Styled, Subscription, Window, WindowAppearance, div, list,
    prelude::*, px, relative, rems,
};
use gpui_base::input::{InputAccessibility, InputState, Textarea, TextareaState};
use kyubi_core::appearance::{self, AppearanceMode, OsAppearance, ThemeMode};
use kyubi_core::capture::CaptureRead;
use kyubi_core::composer::{
    ComposerState, EnterKey, EnterStep, EscapeStep, enter_step, escape_step,
};
use kyubi_core::key_pool::EnabledRead;
use kyubi_core::layout::{
    AcctRef, Axis, ContextKey, Dest, Direction, Drawn, EditError, Layout, NodeId, NodeView,
    OpenKind, PanelAccounts, PanelFacts, PanelId, PanelRole, ProfileRef, Region, Side, Visibility,
};
use kyubi_core::navigator::Step;
use kyubi_core::renderer::UnsupportedEvents;
use kyubi_core::timeline_list::Move;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountState, Command, Tab};
use kyubi_matrix::account::manager::PasswordLogin;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowPool, SendState};

use crate::a11y;
use crate::accounts::{
    self, AccountModel, AccountsGlobal, Marker, composer, navigator, pooled_row,
};
use crate::actions::{self, RegionArg};
use crate::capture::{self, Capture};
use crate::features::FeatureState;
use crate::module_rows;
use crate::palette::Palette;
use crate::settings::SettingsGlobal;
use crate::settings_editor::{self, EditorState, Subject};
use crate::snapshot::{
    AccountSnap, ConfirmSnap, ModelSnap, NodeSnap, PanelSnap, PoolSnap, RailSnap, RegionSnap,
    RowSnap, SendAsSnap, SettingRowSnap, TabSnap, WorkspaceSnap,
};
use crate::theme::Tokens;
use crate::views::ViewKind;
use crate::which_key::WhichKey;

mod account_manager;
pub use account_manager::{ManagerSnap, RenameSnap};
mod announcer;
mod attachment_review;
pub use attachment_review::ReviewSnap;
mod dividers;
#[cfg(test)]
mod drift_tests;
mod focused;
#[cfg(test)]
mod golden_tests;
mod hints;
mod invites;
pub use invites::{FailedInviteSnap, InviteSnap};
#[cfg(test)]
mod invite_tests;
mod labels;
pub(crate) mod layouts;
#[cfg(test)]
mod layouts_tests;
mod link_opener;
mod members;
/// One resize keystroke moves 5 % of the parent (ui-and-keyboard.md,
/// Weights and integer geometry).
mod nav_tab;
mod notifier;
pub use notifier::end_if_over as end_dnd_if_over;
mod pins;
mod poll_dialog;
#[cfg(test)]
mod preset_tests;
pub use poll_dialog::PollDraftSnap;
mod receipts;
mod removal;
pub use removal::RemovalSnap;
#[cfg(test)]
mod removal_tests;
mod reporting;
mod rich_rows;
mod room_picker;
pub(crate) mod row_actions;
mod select;
#[cfg(test)]
mod select_tests;
mod send_as;
mod slash;
mod source;
mod space_browser;
mod space_edit;
mod status;
mod thread_rows;
mod threads;
mod timeline_list;
mod verification;
pub use verification::{FlowSnap, VerificationSnap};
#[cfg(test)]
mod verification_tests;
#[cfg(test)]
mod view_tests;

pub use account_manager::manager_actions as account_manager_actions;
pub use account_manager::rename_actions as device_rename_actions;
pub use attachment_review::actions as attachment_review_actions;
pub use focused::actions as event_panel_actions;
pub use hints::actions as hint_actions;
pub use invites::actions as invite_actions;
pub use link_opener::actions as link_actions;
pub use members::actions as members_actions;
pub use pins::actions as pins_actions;
pub use poll_dialog::actions as poll_dialog_actions;
pub use removal::removal_actions as account_removal_actions;
pub use reporting::actions as report_dialog_actions;
pub use rich_rows::actions as rich_text_actions;
use row_actions::{Act, TimelineUi};
pub use source::actions as source_actions;
use space_browser::BrowserUi;
pub use space_browser::actions as space_browser_actions;
pub use status::ActionAnswer;
use status::StatusLine;
pub use threads::actions as thread_select_actions;
pub use verification::actions as verification_actions;

const RESIZE_STEP: u32 = 500;

/// The first context key interned for a timeline or an account's settings
/// editor; keys below it are the single-context views' ([`ViewKind::key`]).
const FIRST_INTERNED_CONTEXT: u64 = 1000;

/// Whether this process has shown the screen-capture notice (D42). Nothing
/// keeps it between runs yet: the window state file of D32 does not exist.
static CAPTURE_NOTICE_SHOWN: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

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
    /// A settings editor: for an account, by its index in
    /// `Workspace::accounts`, or for the window when `None`.
    Settings(Option<usize>),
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
    /// The verification panel of an account, by its index in
    /// `Workspace::accounts` (`verification.rs`).
    Verification(usize),
    /// The source panel of a row of (account, room), by its context
    /// key (`source.rs`).
    Source(usize, RoomKey, u64),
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
    /// How many frames `render` has drawn (`frames`).
    frames: u64,
    /// The resolved theme mode (AP-1).
    mode: ThemeMode,
    tokens: Tokens,
    /// What the last action said, refused or not, shown in the status line.
    status: Option<StatusLine>,
    /// A notice that is not a refusal (the screen-capture notice, D42),
    /// shown in the status line while no refusal is, until the next
    /// successful edit. The automation endpoint never reports it as a
    /// refusal.
    notice: Option<SharedString>,
    /// How many edits have succeeded; snapshots report it.
    revision: u64,
    palette: Option<Entity<Palette>>,
    which_key: Entity<WhichKey>,
    /// Every account, in the order they were added; a panel's account is
    /// its index here plus one, as an `AcctRef`.
    accounts: Vec<AccountModel>,
    /// The interned timeline contexts: context key to (account, room).
    timeline_contexts: HashMap<u64, (usize, RoomKey)>,
    /// The interned account settings contexts: context key to account.
    settings_contexts: HashMap<u64, usize>,
    /// The next context key to intern; timelines and settings editors share
    /// the key space.
    next_context: u64,
    /// Each settings editor panel's state, by `PanelId`.
    editors: HashMap<u64, EditorState>,
    /// What the navigator browses.
    nav: NavState,
    /// Each timeline panel's composer, by `PanelId`.
    composers: HashMap<u64, Entity<TextareaState>>,
    /// Each timeline panel's selection, reply target and pending
    /// confirmation, by `PanelId`.
    timeline_ui: HashMap<u64, TimelineUi>,
    /// Each timeline panel's list and each shown timeline's paging watch
    /// (`timeline_list.rs`).
    lists: timeline_list::TimelineLists,
    /// The thread panels and thread lists (`threads`).
    threads: threads::ThreadsUi,
    /// Logins in flight, for the idle signal.
    pending_logins: usize,
    /// Recoveries in flight (`account_manager::Recover`), for the idle
    /// signal.
    pending_recoveries: usize,
    /// How each account's last recovery went, by its index: `recovering`,
    /// `recovered` or `failed`, for the snapshot.
    recoveries: HashMap<usize, &'static str>,
    /// Bumped by every change to account data, for the idle signal.
    data_revision: u64,
    /// The shortcuts of this frame's bound elements (`select.rs`).
    frame_keys: select::FrameKeys,
    /// The feature modules' gate state for each account.
    features: FeatureState,
    /// Each space browser's state, by its context key (`space_browser.rs`).
    browsers: HashMap<u64, BrowserUi>,
    /// The room picker of `spaces::AddChild`, while it is open
    /// (`room_picker.rs`).
    room_picker: Option<Entity<room_picker::RoomPicker>>,
    /// Each account's joined rooms, for the space browser's marks
    /// (`space_edit.rs`).
    joined: space_edit::JoinedSets,
    /// The pinned-events lists of timeline panels (`pins.rs`).
    pins: pins::PinsUi,
    /// The event panels (`focused.rs`, D68).
    focused: focused::FocusedUi,
    /// The members views (`members.rs`).
    members: members::MembersUi,
    /// The source panels (`source.rs`).
    source: source::SourceUi,
    /// The verification panels and each account's verifications
    /// (`verification.rs`).
    verification: verification::VerificationUi,
    /// Hint mode (`hints.rs`).
    hints: hints::HintUi,
    /// The live-region announcer (`announcer.rs`).
    announcer: announcer::AnnouncerUi,
    /// The report dialogs of timeline panels (`reporting.rs`).
    reports: reporting::ReportsUi,
    /// The invite dialogs of timeline panels and the failed invites
    /// (`invites.rs`).
    invites: invites::InvitesUi,
    /// The poll dialogs of timeline panels (`poll_dialog.rs`).
    poll_dialogs: poll_dialog::PollDialogs,
    /// The attachment review dialogs of timeline panels
    /// (`attachment_review.rs`).
    review_dialogs: attachment_review::ReviewDialogs,
    /// The account manager panels' selections and rename dialogs
    /// (`account_manager.rs`).
    manager: account_manager::ManagerUi,
    /// The account manager panels' removal dialogs and the removal run
    /// (`removal.rs`).
    removal: removal::RemovalUi,
    /// Automatic read receipts and typing notices (`receipts.rs`).
    receipts: receipts::ReceiptsUi,
    /// The desktop notifications this window posted (`notifier.rs`).
    notifier: notifier::Notifier,
    /// The window title last set, from the badge total (`notifier.rs`).
    title: Option<String>,
    /// The window, which a notification's tag names.
    window: gpui::WindowId,
    _subscriptions: Vec<Subscription>,
}

impl Workspace {
    /// The `classic` layout preset, loaded by the core (`layouts.rs`): the
    /// navigator in the left dock and the start panel in the centre.
    pub fn new(window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        // TODO (TODO.md, "The owner's answers to Q145 and Q195 in the core
        // and the shell"): the window's own profile, once the shell interns
        // profiles. Until then every workspace is made with the same one,
        // and no edit here asks about it (LT-48).
        let profile = ProfileRef::new(0);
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
        let which_key = cx.new(|cx| WhichKey::new(window, cx));
        let appearance = cx.observe_window_appearance(window, |this: &mut Self, window, cx| {
            this.apply_appearance(window, cx);
        });
        let dnd_end = notifier::observe_dnd_end(cx);
        let mut this = Self {
            layout,
            focus_handles: HashMap::new(),
            frames: 0,
            mode: ThemeMode::Light,
            tokens: Tokens::for_mode(ThemeMode::Light),
            status,
            notice: None,
            revision: 0,
            palette: None,
            which_key,
            accounts: Vec::new(),
            timeline_contexts: HashMap::new(),
            settings_contexts: HashMap::new(),
            next_context: FIRST_INTERNED_CONTEXT,
            editors: HashMap::new(),
            nav: NavState {
                account: 0,
                tab: Tab::Outside,
                selection: 0,
            },
            composers: HashMap::new(),
            timeline_ui: HashMap::new(),
            lists: timeline_list::TimelineLists::default(),
            threads: threads::ThreadsUi::default(),
            pending_logins: 0,
            pending_recoveries: 0,
            recoveries: HashMap::new(),
            data_revision: 0,
            frame_keys: select::FrameKeys::default(),
            features: FeatureState::default(),
            browsers: HashMap::new(),
            room_picker: None,
            joined: space_edit::JoinedSets::default(),
            pins: pins::PinsUi::default(),
            focused: focused::FocusedUi::default(),
            members: members::MembersUi::default(),
            source: source::SourceUi::default(),
            verification: verification::VerificationUi::default(),
            hints: hints::HintUi::default(),
            announcer: announcer::AnnouncerUi::default(),
            reports: reporting::ReportsUi::default(),
            invites: invites::InvitesUi::default(),
            poll_dialogs: poll_dialog::PollDialogs::default(),
            review_dialogs: attachment_review::ReviewDialogs::default(),
            manager: account_manager::ManagerUi::default(),
            removal: removal::RemovalUi::default(),
            receipts: receipts::ReceiptsUi::default(),
            notifier: notifier::Notifier::default(),
            title: None,
            window: window.window_handle().window_id(),
            _subscriptions: vec![appearance, dnd_end],
        };
        threads::register_host(window, cx.entity().downgrade(), cx);
        this.apply_appearance(window, cx);
        this.apply_capture(window, cx);
        this.sync_focus(window, cx);
        this
    }

    /// Applies `privacy.screen_capture.exclude` for the window's profile
    /// (D42): the core decides from what the read gave (SC-1 to SC-3: a
    /// failed read keeps the window hidden), `capture::apply` carries it
    /// out. A failed read says so; the first window hidden in this process
    /// shows the notice.
    fn apply_capture(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let read = cx.try_global::<SettingsGlobal>().map(|settings| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: kyubi_core::settings::DEFAULT_PROFILE,
                })
                .and_then(|stack| stack.group::<kyubi_settings::groups::ScreenCapture>())
        });
        let read = match read {
            Some(Ok(group)) => CaptureRead::Value(group.exclude),
            Some(Err(_)) => {
                self.notice = Some(
                    "The screen-capture setting could not be read; the window stays hidden from capture"
                        .into(),
                );
                CaptureRead::Failed
            }
            None => CaptureRead::Absent {
                default: kyubi_settings::groups::ScreenCapture::default().exclude,
            },
        };
        let exclude = kyubi_core::capture::capture_exclusion(read);
        match capture::apply(window, exclude) {
            Ok(Capture::Excluded) => {
                if !CAPTURE_NOTICE_SHOWN.swap(true, std::sync::atomic::Ordering::SeqCst) {
                    self.notice = Some(capture::NOTICE.into());
                }
            }
            Ok(Capture::Shown | Capture::Unsupported) => {}
            Err(_) => {
                self.notice = Some("The window could not be hidden from screen capture".into());
            }
        }
        cx.notify();
    }

    /// Asks the core which theme mode to use and applies it (AP-1). The
    /// conversion from `WindowAppearance` is the only shell part; the setting
    /// is `system` until settings exist.
    fn apply_appearance(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let os = match window.appearance() {
            WindowAppearance::Light | WindowAppearance::VibrantLight => OsAppearance::Light,
            WindowAppearance::Dark | WindowAppearance::VibrantDark => OsAppearance::Dark,
        };
        self.mode = appearance::resolve(AppearanceMode::System, os);
        self.tokens = Tokens::for_mode(self.mode);
        let component_mode = match self.mode {
            ThemeMode::Light => gpui_component::ThemeMode::Light,
            ThemeMode::Dark => gpui_component::ThemeMode::Dark,
        };
        gpui_component::Theme::change(component_mode, Some(window), cx);
        cx.notify();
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

    /// The homeservers of the accounts in this window, as they were
    /// entered, for the automation endpoint's fixture-session check.
    pub fn account_homeservers(&self) -> Vec<String> {
        self.accounts
            .iter()
            .filter(|a| !a.removed)
            .map(|a| a.homeserver.clone())
            .collect()
    }

    /// The idle signal's inputs: how many operations the UI waits on are in
    /// flight (logins here, and each actor's sends and timeline opens), and
    /// the data revision, which every account event bumps.
    pub fn busy_and_data_revision(&self) -> (usize, u64) {
        let busy = self.pending_logins
            + self.pending_recoveries
            + self.verification.pending()
            + self.members.pending()
            + self.invites.pending()
            + self.manager.pending
            + self.removal.pending
            + self.accounts.iter().map(|a| a.handle.busy()).sum::<usize>();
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
            self.status = Some("Refused: the account has stopped".into());
            cx.notify();
            return;
        }
        self.recoveries.insert(index, "recovering");
        self.pending_recoveries += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.pending_recoveries = this.pending_recoveries.saturating_sub(1);
                let ok = matches!(outcome, Ok(Ok(())));
                this.recoveries
                    .insert(index, if ok { "recovered" } else { "failed" });
                if ok {
                    this.notice = Some("Recovered: this device is verified".into());
                } else {
                    let why = match outcome {
                        Ok(Err(e)) => e.to_string(),
                        _ => "the account has stopped".to_owned(),
                    };
                    this.status = Some(format!("Recovery failed: {why}").into());
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Runs a password login through the account manager `kyubi` installed,
    /// then mirrors the new account and drains its events.
    fn add_password(&mut self, login: &accounts::AddPassword, cx: &mut Context<'_, Self>) {
        let Some(manager) = cx.try_global::<AccountsGlobal>().map(|g| Arc::clone(&g.0)) else {
            self.status = Some("Refused: no account manager in this build".into());
            cx.notify();
            return;
        };
        let reply = manager.add_password(PasswordLogin {
            homeserver: login.homeserver.clone(),
            user: login.user.clone(),
            password: login.password.clone(),
            // The window's profile; one profile exists until profiles can be
            // chosen (D37).
            profile: kyubi_matrix::storage::DEFAULT_PROFILE.to_owned(),
        });
        self.pending_logins += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = reply.await;
            let started = this.update(cx, |this, cx| {
                this.pending_logins = this.pending_logins.saturating_sub(1);
                this.data_revision += 1;
                cx.notify();
                match result {
                    Ok(Ok(started)) => {
                        this.status = None;
                        let index = this.account_started(
                            AccountStart {
                                acct: started.acct,
                                handle: Arc::new(started.handle),
                                added: started.added,
                                profile: started.profile,
                                homeserver: started.homeserver,
                                network: started.network,
                                state: AccountState::Starting,
                            },
                            cx,
                        );
                        Some((index, started.events))
                    }
                    Ok(Err(e)) => {
                        this.status = Some(format!("Login failed: {e}").into());
                        None
                    }
                    Err(_) => {
                        this.status = Some("Login failed: the task ended".into());
                        None
                    }
                }
            });
            let Ok(Some((index, events))) = started else {
                return;
            };
            drain_events(&this, cx, index, events).await;
        })
        .detach();
    }

    /// Lists the registry's accounts once, when the main window opens: the
    /// account manager restores them (accounts-and-crypto.md, Restoring at
    /// startup), each in the state the core gives it and in the registry's
    /// `order`, so an account keeps its place on the rail and its
    /// `acct:<n>` from one start to the next while none is removed. Each
    /// account's actor starts after its own delay; its handle takes commands
    /// from the start. The listing counts as a login in flight.
    pub(crate) fn restore_accounts(&mut self, cx: &mut Context<'_, Self>) {
        let Some(manager) = cx.try_global::<AccountsGlobal>().map(|g| Arc::clone(&g.0)) else {
            return;
        };
        let listed = manager.restore();
        self.pending_logins += 1;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let restored = listed.await.unwrap_or_default();
            let drained = this.update(cx, |this, cx| {
                this.pending_logins = this.pending_logins.saturating_sub(1);
                this.data_revision += 1;
                cx.notify();
                restored
                    .into_iter()
                    .map(|account| {
                        let index = this.account_started(
                            AccountStart {
                                acct: account.acct,
                                handle: Arc::new(account.handle),
                                added: account.added,
                                profile: account.profile,
                                homeserver: account.homeserver,
                                network: account.network,
                                state: account.state,
                            },
                            cx,
                        );
                        (index, account.events)
                    })
                    .collect::<Vec<_>>()
            });
            let Ok(drained) = drained else {
                return;
            };
            for (index, events) in drained {
                let this = this.clone();
                cx.spawn(async move |cx| {
                    drain_events(&this, cx, index, events).await;
                })
                .detach();
            }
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
            label: start.added.label,
            order: start.added.order,
            profile: start.profile,
            // `auto` until the store is read just below.
            marker: Marker::new(
                &[start.added.order],
                start.added.order,
                &kyubi_settings::groups::AccountMarkers::default(),
            ),
            muted: false,
            homeserver: start.homeserver,
            state: start.state,
            rooms: eyeball_im::Vector::new(),
            timelines: HashMap::new(),
            spaces: eyeball_im::Vector::new(),
            strip: eyeball_im::Vector::new(),
            tab_rooms: eyeball_im::Vector::new(),
            tab_rooms_for: None,
        });
        self.refresh_markers(cx);
        let index = self.accounts.len() - 1;
        if let Some(model) = self.accounts.get(index) {
            self.features
                .account_added(index, &model.handle, policy, cx);
        }
        index
    }

    /// The navigator's space tabs for the browsed account, as the core's
    /// `nav_tabs` lists them (RL-10): the pinned tab of rooms outside any
    /// space, then each top-level joined space the strip shows, in the
    /// SDK's order (D38). The strip holds while the spaces are being
    /// replaced (RL-20).
    fn nav_tabs(&self) -> Vec<Tab> {
        let spaces: Vec<u64> = self
            .accounts
            .get(self.nav.account)
            .map_or_else(Vec::new, |m| m.strip.iter().map(|s| s.space.0).collect());
        kyubi_core::room_list::nav_tabs(&spaces)
            .into_iter()
            .map(|tab| match tab {
                kyubi_core::room_list::Tab::Outside => Tab::Outside,
                kyubi_core::room_list::Tab::Space(space) => Tab::Space(RoomKey(space)),
            })
            .collect()
    }

    /// The browsed tab's rooms, in the actor's order: none until the
    /// actor's list belongs to the chosen tab, so a room of the previous
    /// tab is never listed, or opened, under the new one.
    fn nav_rooms(&self) -> Vec<(RoomKey, String)> {
        self.accounts
            .get(self.nav.account)
            .filter(|m| m.tab_rooms_for == Some(self.nav.tab))
            .map_or_else(Vec::new, |m| {
                m.tab_rooms
                    .iter()
                    .map(|e| (e.room, e.name.clone()))
                    .collect()
            })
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
        self.status = None;
        self.data_revision += 1;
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

    /// Reads each account's marker colour and tag through the settings
    /// store, after an account starts and after every settings write. The
    /// colour is decided from the registry's `order` value, which is the
    /// account's position while no account can be removed (TODO.md). A
    /// marker that cannot be read keeps its last look, and the status line
    /// says so: a failed read is never replaced by a default.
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
        // A setting may change what the rows show
        // (`timeline.unsupported_events`).
        for index in 0..self.accounts.len() {
            self.rows_shown_changed(index, cx);
        }
    }

    /// The orders an `auto` marker's position is counted among (MK-2): the
    /// registry's, read now, or, without an account manager or when the
    /// registry cannot be read, those of the window's accounts that are not
    /// removed.
    fn marker_orders(&self, cx: &gpui::App) -> Vec<u32> {
        cx.try_global::<AccountsGlobal>()
            .and_then(|g| g.0.orders())
            .unwrap_or_else(|| {
                self.accounts
                    .iter()
                    .filter(|a| !a.removed)
                    .map(|a| a.order)
                    .collect()
            })
    }

    /// Reads each account's marker colour and tag through the settings
    /// store, after an account starts or is removed and after every
    /// settings write. An `auto` colour is the core's, from the account's
    /// position among the registry's orders, which a removal leaves with a
    /// gap (MK-2, MK-3; Q191). A marker that cannot be read keeps its last
    /// look, and the status line says so: a failed read is never replaced
    /// by a default.
    pub(crate) fn refresh_markers(&mut self, cx: &mut Context<'_, Self>) {
        let orders = self.marker_orders(cx);
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return;
        };
        let mut failed = false;
        let mut mute_failed = false;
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
                .and_then(|stack| stack.group::<kyubi_settings::groups::AccountMarkers>());
            match read {
                Ok(markers) => account.marker = Marker::new(&orders, account.order, &markers),
                Err(_) => failed = true,
            }
            // An account's mute (D66). What reading it gave counts as for
            // the badge total is the core's (NT-20): one that cannot be read
            // hides no highlights, and the status line says so.
            let muted = notifier::account_muted(&settings.0, &acct);
            mute_failed |= muted.is_none();
            account.muted = kyubi_core::notify::muted_for_badge(&muted.map_or(
                kyubi_core::notify::Read::Failed,
                kyubi_core::notify::Read::Value,
            ));
        }
        if failed {
            self.status = Some("An account marker could not be read from the settings".into());
        } else if mute_failed {
            self.status = Some("An account's mute could not be read from the settings".into());
        }
        // What reading `key_pool.enabled` gave for each profile with an
        // account here goes to the key pool (D46), which asks the core's
        // `pool_enabled` (KS-34); turning it off drops the pooled results
        // at once.
        let pool = cx
            .try_global::<AccountsGlobal>()
            .map(|g| g.0.key_pool().clone());
        if let (Some(pool), Some(settings)) = (pool, cx.try_global::<SettingsGlobal>()) {
            let mut profiles: Vec<&str> =
                self.accounts.iter().map(|a| a.profile.as_str()).collect();
            profiles.sort_unstable();
            profiles.dedup();
            for profile in profiles {
                let read = settings
                    .0
                    .stack(&kyubi_settings::store::Context::Window { profile })
                    .and_then(|stack| stack.group::<kyubi_settings::groups::KeyPool>());
                if let Ok(group) = read {
                    pool.set_enabled(profile, EnabledRead::Value(group.enabled));
                } else {
                    pool.set_enabled(profile, EnabledRead::Failed);
                    self.status =
                        Some("key_pool.enabled could not be read from the settings".into());
                }
            }
        }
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

    /// Shows the browsed account's `tab`, from its first entry.
    fn browse_tab(&mut self, tab: Tab, cx: &mut Context<'_, Self>) {
        if let Some(model) = self.accounts.get(self.nav.account) {
            let _sent = model.handle.command(Command::BrowseTab { tab });
        }
        self.nav.tab = tab;
        self.nav.selection = 0;
        self.data_revision += 1;
        cx.notify();
    }

    /// Moves the room tree's selection by one entry, where the core says
    /// (NV-2). An empty tree keeps the first place, so the first room is
    /// selected once rooms arrive.
    fn move_room_selection(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let count = self.nav_rooms().len();
        self.nav.selection = move_in(Some(self.nav.selection), count, step).unwrap_or(0);
        self.data_revision += 1;
        cx.notify();
    }

    /// The context key of (account, room), interned on first use. It is
    /// also the per-process integer a navigator entry's IDs carry.
    fn timeline_context(&mut self, account: usize, room: RoomKey) -> ContextKey {
        if let Some((key, _)) = self
            .timeline_contexts
            .iter()
            .find(|(_, v)| **v == (account, room))
        {
            return ContextKey::new(*key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.timeline_contexts.insert(key, (account, room));
        ContextKey::new(key)
    }

    /// The context key of (account, room), if it was interned: what
    /// snapshots, which cannot intern, read.
    fn interned_context(&self, account: usize, room: RoomKey) -> Option<u64> {
        self.timeline_contexts
            .iter()
            .find(|(_, v)| **v == (account, room))
            .map(|(key, _)| *key)
    }

    /// Opens the selected room's timeline through the browsed account, from
    /// the focused panel, by the core's rules for where an open lands, and
    /// asks that account's actor, and no other, to stream it (D11, D38).
    fn open_selected_room(
        &mut self,
        kind: OpenKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let account = self.nav.account;
        let Some((room, _)) = self.nav_rooms().get(self.nav.selection).cloned() else {
            self.status = Some("Refused: no room selected".into());
            cx.notify();
            return;
        };
        self.open_room(account, room, kind, window, cx);
    }

    /// Opens the timeline of (`account`, `room`) from the focused panel, by
    /// the core's rules for where an open lands, and asks that account's
    /// actor, and no other, to stream it (D11, D38).
    fn open_room(
        &mut self,
        account: usize,
        room: RoomKey,
        kind: OpenKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.accounts.get(account).is_none_or(|a| a.removed) {
            self.status = Some("Refused: no such account".into());
            cx.notify();
            return;
        }
        let context = self.timeline_context(account, room);
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let facts = PanelFacts {
            context,
            role: PanelRole::Timeline,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        let from = self.layout.focused_panel();
        self.edit(window, cx, |l| l.open(from, facts, kind));
        if let Some(model) = self.accounts.get(account) {
            self.features
                .open_timeline(account, &model.handle, room, cx);
        }
    }

    /// Focuses the focused timeline panel's composer.
    fn focus_composer(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if let Some(composer) = self.composers.get(&panel.raw()) {
            let handle = composer.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// Carries out a press of `enter` in `panel`'s composer, or of
    /// `secondary-enter` when `secondary`, as the core answers it (SL-12,
    /// SL-13). The composer has no completion menu yet, so none is passed,
    /// and without one both keys send; with one, `enter` on a menu with no
    /// selected entry is Q271's.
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
        match enter_step(key, None) {
            EnterStep::Send => self.send_from(panel, window, cx),
            // TODO (TODO.md, "The composer's `enter`"): accepting an entry
            // waits for a completion menu; with no menu passed the core
            // never answers it, and there is nothing to accept.
            EnterStep::Accept { .. } => {}
        }
    }

    /// Carries out a press of `escape` in `panel`'s composer, as the core
    /// answers it from what is open there (SL-10): clear the reply target,
    /// or leave the composer. The composer has no completion menu and no
    /// edit mode yet, so neither is open.
    fn escape_from(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<'_, Self>) {
        let replying = self
            .timeline_ui
            .get(&panel.raw())
            .is_some_and(|u| u.reply_to.is_some());
        let state = ComposerState {
            completing: false,
            editing: false,
            replying,
        };
        match escape_step(state) {
            EscapeStep::CancelReply => {
                if let Some(ui) = self.timeline_ui.get_mut(&panel.raw()) {
                    ui.reply_to = None;
                }
                self.data_revision += 1;
                cx.notify();
            }
            EscapeStep::Leave => self.sync_focus(window, cx),
            // TODO (TODO.md, "The draft's mentions and the order of
            // `escape`"; Q176): closing a menu and cancelling an edit wait
            // for the completion menu and edit mode; with neither open the
            // core never answers them.
            EscapeStep::CloseMenu | EscapeStep::CancelEdit => {}
        }
    }

    /// Sends the draft of `panel`'s composer through the panel's account,
    /// then clears it. The panel's context names the account; nothing else
    /// does (D11).
    fn send_from(&mut self, panel: PanelId, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.send_in_thread(panel, window, cx) {
            return;
        }
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return;
        };
        // The draft stays until its message is queued; a second send of it
        // waits for that answer.
        if self
            .timeline_ui
            .get(&panel.raw())
            .is_some_and(|u| u.sending)
        {
            return;
        }
        let Some(composer) = self.composers.get(&panel.raw()).cloned() else {
            return;
        };
        let body = composer.read(cx).value().to_string();
        if body.trim().is_empty() {
            return;
        }
        // A slash command is run here and never sent; a dispatched one
        // clears the draft, a refused one keeps it (`slash.rs`).
        let body = match self.compose(account, room, &body, window, cx) {
            slash::Composed::Send(text) => text,
            slash::Composed::Command(ran) => {
                if ran {
                    composer.update(cx, |state, cx| state.set_value("", window, cx));
                }
                return;
            }
        };
        // A reply target set by `timeline::Reply` makes this message its
        // reply, carrying the confirmation the user gave for a pooled row
        // and the row's context. The draft stays until the message is
        // queued (`send_as.rs`).
        let reply = self
            .timeline_ui
            .get_mut(&panel.raw())
            .and_then(|u| u.reply_to.take());
        let pending = send_as::PendingSend::Text { body, reply };
        self.dispatch_send(panel.raw(), account, room, pending, false, window, cx);
    }

    /// What `panel` shows.
    fn panel_kind(&self, panel: PanelId) -> PanelKind {
        let Some(facts) = self.layout.facts(panel) else {
            return PanelKind::View(ViewKind::Start);
        };
        if let Some((account, room)) = self.timeline_contexts.get(&facts.context.raw()) {
            return PanelKind::Timeline(*account, *room);
        }
        if let Some(account) = self.settings_contexts.get(&facts.context.raw()) {
            return PanelKind::Settings(Some(*account));
        }
        if self.browsers.contains_key(&facts.context.raw()) {
            return PanelKind::SpaceBrowser(facts.context.raw());
        }
        if let Some(kind) = self.threads.kind(facts.context.raw()) {
            return kind;
        }
        if let Some(kind) = self.focused.kind(facts.context.raw()) {
            return kind;
        }
        if let Some(kind) = self.members.kind(facts.context.raw()) {
            return kind;
        }
        if let Some(kind) = self.source.kind(facts.context.raw()) {
            return kind;
        }
        if let Some(kind) = self.verification.kind(facts.context.raw()) {
            return kind;
        }
        if facts.context == ViewKind::Settings.key() {
            return PanelKind::Settings(None);
        }
        PanelKind::View(ViewKind::from_key(facts.context).unwrap_or(ViewKind::Start))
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
            PanelKind::Verification(_) => verification::VERIFICATION_VIEW,
            PanelKind::Source(..) => source::SOURCE_VIEW,
        }
    }

    /// The tab title and accessible label of a panel.
    fn panel_title(&self, panel: PanelId) -> String {
        match self.panel_kind(panel) {
            PanelKind::View(kind) => kind.title().to_owned(),
            // The tab names its account, so two panels of one room through
            // two accounts are told apart (D38).
            PanelKind::Timeline(account, room) => self.accounts.get(account).map_or_else(
                || "Timeline".to_owned(),
                |a| format!("{} - {}", a.room_name(room), a.label),
            ),
            PanelKind::SpaceBrowser(context) => self.browser_title(context),
            PanelKind::Thread(account, room, _) => self.thread_title(account, room),
            PanelKind::ThreadList(account, room) => self.thread_list_title(account, room),
            PanelKind::Event(account, room, _) => self.focused_title(account, room),
            PanelKind::Members(account, room) => self.members_title(account, room),
            PanelKind::Verification(account) => self.verification_title(account),
            PanelKind::Source(account, room, _) => self.source_title(account, room),
            // An account's editor names its account (D11).
            PanelKind::Settings(account) => match account.and_then(|a| self.accounts.get(a)) {
                Some(a) => format!("{} - {}", ViewKind::Settings.title(), a.label),
                None => ViewKind::Settings.title().to_owned(),
            },
        }
    }

    /// Makes a composer for every timeline panel and an editor state for
    /// every settings panel that has none, and drops those of closed panels.
    fn reconcile_composers(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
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
        self.features
            .keep_rooms(&shown, &|index| handles.get(index).cloned(), cx);
        self.editors.retain(|raw, _| live.contains(raw));
        self.keep_pinned(&live);
        self.keep_reports(&live);
        self.keep_invites(&live);
        self.keep_poll_dialogs(&live);
        self.keep_review_dialogs(&live);
        self.keep_manager(&live);
        self.keep_removal(&live);
        for panel in panels {
            match self.panel_kind(panel) {
                PanelKind::Timeline(..) if !self.composers.contains_key(&panel.raw()) => {
                    let state = cx.new(|cx| TextareaState::new(window, cx));
                    self.composers.insert(panel.raw(), state);
                }
                PanelKind::Settings(account) if !self.editors.contains_key(&panel.raw()) => {
                    if let Some(subject) = self.subject(account) {
                        let id = format!("kyubi.panel.settings.{}.value", panel.raw());
                        let input = cx.new(|cx| {
                            let mut state = InputState::new(window, cx);
                            state.set_accessibility(
                                InputAccessibility::new(Some(Role::TextInput))
                                    .with_label(Some("New value".into()))
                                    .with_accessibility_id(Some(id.into())),
                            );
                            state
                        });
                        self.editors
                            .insert(panel.raw(), EditorState::new(&subject, input));
                    }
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

    /// What a settings editor of `account`, or of the window, is for. The
    /// window's profile is `default` until a window can choose one (D37).
    fn subject(&self, account: Option<usize>) -> Option<Subject> {
        match account {
            None => Some(Subject::Window {
                profile: kyubi_core::settings::DEFAULT_PROFILE.to_owned(),
            }),
            Some(a) => self.accounts.get(a).map(|model| Subject::Account {
                acct: model.acct.to_string(),
                profile: model.profile.clone(),
            }),
        }
    }

    /// Opens the settings editor for the focused panel's context (D11): its
    /// account for a timeline or an account's editor, the browsed account
    /// for the navigator, and the window otherwise. An editor already open
    /// for that context is focused (LT-16).
    fn open_settings(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        let account = match self.panel_kind(from) {
            PanelKind::Timeline(a, _) | PanelKind::Settings(Some(a)) => Some(a),
            PanelKind::View(ViewKind::Navigator) if self.nav.account < self.accounts.len() => {
                Some(self.nav.account)
            }
            _ => None,
        };
        let facts = match account {
            None => ViewKind::Settings.facts(),
            Some(a) => {
                let Ok(raw) = u32::try_from(a + 1) else {
                    return;
                };
                let existing = self
                    .settings_contexts
                    .iter()
                    .find(|(_, v)| **v == a)
                    .map(|(k, _)| *k);
                let key = existing.unwrap_or_else(|| {
                    let key = self.next_context;
                    self.next_context += 1;
                    self.settings_contexts.insert(key, a);
                    key
                });
                PanelFacts {
                    context: ContextKey::new(key),
                    role: PanelRole::Other,
                    accounts: PanelAccounts::One(AcctRef::new(raw)),
                    per_room: false,
                }
            }
        };
        self.edit(window, cx, |l| l.open(from, facts, OpenKind::Target));
        // The editor's state exists from its opening, not from its first
        // frame: a minimized window may not draw before the next action.
        self.reconcile_composers(window, cx);
    }

    /// Runs `f` on the focused settings editor, with its subject, and
    /// redraws. Does nothing when the focused panel is not one.
    fn with_editor(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut EditorState, &Subject, &mut Window, &mut gpui::App) -> bool,
    ) {
        let panel = self.layout.focused_panel();
        let PanelKind::Settings(account) = self.panel_kind(panel) else {
            return;
        };
        let Some(subject) = self.subject(account) else {
            return;
        };
        let Some(state) = self.editors.get_mut(&panel.raw()) else {
            return;
        };
        let wrote = f(state, &subject, window, cx);
        let editing = state.editing;
        if wrote {
            self.refresh_markers(cx);
            self.notifications_settings_changed(cx);
            self.refresh_features(cx);
            self.apply_capture(window, cx);
        }
        if !editing {
            self.sync_focus(window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Carries out one settings editor action on the focused editor.
    fn editor_action(
        &mut self,
        action: settings_editor::EditorAction,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.with_editor(window, cx, |state, subject, window, cx| {
            settings_editor::act(state, subject, action, window, cx)
        });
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
        if self.palette.is_some() {
            return;
        }
        let handle = self.handle_for(self.layout.focused_panel(), cx);
        window.focus(&handle, cx);
    }

    /// Runs one core edit. On success the revision moves and focus follows
    /// the core; on refusal the layout is unchanged (LT-2) and the status line
    /// names the reason.
    fn edit<T>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
        f: impl FnOnce(&mut Layout) -> Result<T, EditError>,
    ) {
        match f(&mut self.layout) {
            Ok(_) => {
                self.revision += 1;
                self.status = None;
                self.notice = None;
            }
            Err(err) => self.status = Some(format!("Refused: {err:?}").into()),
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    fn focus_move(&mut self, dir: Direction, window: &mut Window, cx: &mut Context<'_, Self>) {
        // `keyboard.focus_enters_docks` defaults to true; settings come later.
        let moved = self.layout.focus_move(dir, true);
        if moved.is_some() {
            self.revision += 1;
            self.status = None;
        }
        self.sync_focus(window, cx);
        cx.notify();
    }

    fn split(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<'_, Self>) {
        let group = self.layout.focus();
        let panel = self.layout.focused_panel();
        let Some(facts) = self.layout.facts(panel) else {
            return;
        };
        self.edit(window, cx, |l| l.split(group, axis, Side::After, facts));
    }

    /// Opens `kind` from the focused panel by the core's rules for where an
    /// open lands (LT-16, LT-19): an open context is focused, else a panel is
    /// made in the focused panel's target.
    fn open_view(&mut self, kind: ViewKind, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        self.edit(window, cx, |l| l.open(from, kind.facts(), OpenKind::Target));
    }

    /// One `RESIZE_STEP` (5 % of the parent) toward `dir` (LT-41).
    fn resize_toward(&mut self, dir: Direction, window: &mut Window, cx: &mut Context<'_, Self>) {
        let g = self.layout.focus();
        self.edit(window, cx, |l| l.resize_toward(g, dir, RESIZE_STEP));
    }

    fn split_out(&mut self, axis: Axis, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        self.edit(window, cx, |l| l.split_out(panel, axis, Side::After));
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
        self.open_palette_with(None, window, cx);
    }

    /// Opens the palette with `query` already typed, if one is given.
    fn open_palette_with(
        &mut self,
        query: Option<&str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.palette.is_some() {
            return;
        }
        let workspace = cx.entity().downgrade();
        let offer = crate::palette::Offer {
            mode: self.mode,
            // The rail's accounts, by their position from 1, for
            // `navigator::BrowseAccount`'s preset entries.
            accounts: self
                .accounts
                .iter()
                .enumerate()
                .filter(|(_, a)| !a.removed)
                .map(|(i, _)| i + 1)
                .collect(),
            query: query.map(str::to_owned),
        };
        let palette = cx.new(|cx| Palette::new(workspace, offer, window, cx));
        palette.update(cx, |p, cx| p.focus(window, cx));
        self.palette = Some(palette);
        cx.notify();
    }

    /// Closes the palette and gives focus back to the core's focused panel.
    pub fn close_palette(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.palette = None;
        self.sync_focus(window, cx);
        cx.notify();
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
            appearance: match self.mode {
                ThemeMode::Light => "light",
                ThemeMode::Dark => "dark",
            },
            regions,
            focus_group: node_name(self.layout.focus()),
            focus_panel: self.layout.focused_panel().raw(),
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
            hints: self.hints.snap(),
            announcement: self.announcer.said(),
            notifications: {
                let (delivery, posted, withheld) = crate::notify::counts(cx);
                crate::snapshot::NotificationsSnap {
                    delivery: delivery.name(),
                    posted,
                    withheld,
                    do_not_disturb: notifier::do_not_disturb(cx),
                    badge: self.badge(),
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
                let (place, label) = self.decrypter(by);
                PoolSnap {
                    state: "shown",
                    by: place,
                    text: row_actions::badge_text(&label),
                    by_label: label,
                }
            }
            RowPool::Hidden { by } => {
                let (place, label) = self.decrypter(by);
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
                Some(ModelSnap::Navigator {
                    account: browsed.map(|_| self.nav.account + 1),
                    rail: self
                        .accounts
                        .iter()
                        .enumerate()
                        .filter(|(_, a)| !a.removed)
                        .map(|(i, a)| RailSnap {
                            account: i + 1,
                            label: a.label.clone(),
                            colour: a.marker.colour,
                            tag: a.marker.tag.clone(),
                            selected: i == self.nav.account,
                        })
                        .collect(),
                    tabs: self
                        .nav_tabs()
                        .into_iter()
                        .map(|tab| TabSnap {
                            space: match tab {
                                Tab::Outside => None,
                                Tab::Space(k) => Some(k.0),
                            },
                            name: match tab {
                                Tab::Outside => "Rooms outside spaces".to_owned(),
                                Tab::Space(k) => spaces
                                    .iter()
                                    .find(|s| s.space == k)
                                    .map_or_else(String::new, |s| s.name.clone()),
                            },
                            selected: tab == self.nav.tab,
                        })
                        .collect(),
                    entries: self
                        .nav_rooms()
                        .into_iter()
                        .enumerate()
                        .map(|(i, (room, name))| self.nav_entry_snap(i, room.0, name))
                        .collect(),
                    report: self.report_snap(panel.raw(), cx),
                })
            }
            PanelKind::Timeline(account, room) => {
                let model = self.accounts.get(account)?;
                // A module's or the fallback's row says what the panel
                // draws of it, as the core chooses for the room.
                let modules = row_actions::modules_or_none(cx);
                let setting =
                    self.features
                        .unsupported_events(account, room, &model.acct.to_string(), cx);
                let resolutions = self.features.resolutions(account, Some(room));
                let rows = model.timelines.get(&room).map_or_else(Vec::new, |rows| {
                    rows.iter()
                        .filter(|r| !matches!(r.content, RowContent::Virtual))
                        .map(|r| RowSnap {
                            key: r.key.0,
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
                                RowContent::Message { body } => {
                                    Some(self.shown_body(panel.raw(), r, body))
                                }
                                // The renderer's label, or what the
                                // fallback shows; none for a hidden row.
                                content if content.is_dispatched() => {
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
                            thread: r.thread.as_ref().map(thread_rows::snap),
                            rich: Some(self.rich_snap(panel.raw(), (account, room), r, cx)),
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
                    draft_chars: draft,
                    selected: ui.and_then(|u| u.selected).map(|k| k.0),
                    reply_to: ui.and_then(|u| u.reply_to).map(|(k, _, _)| k.0),
                    pinned: self.pinned_snap(panel.raw()),
                    report: self.report_snap(panel.raw(), cx),
                    confirm: ui.and_then(|u| u.confirm.as_ref()).map(|c| {
                        let (by, by_label) = self.decrypter(c.by);
                        ConfirmSnap {
                            action: c.act.name(),
                            row: c.row.0,
                            by,
                            text: row_actions::confirm_text(&c.act, &model.label, &by_label),
                        }
                    }),
                    send_as: ui
                        .and_then(|u| u.send_confirm.as_ref())
                        .map(|s| SendAsSnap {
                            send: s.name(),
                            text: send_as::confirm_text(&model.label),
                        }),
                    link: self.link_snap(panel.raw()),
                    poll: self.poll_draft_snap(panel.raw(), cx),
                    attachment: self.review_snap(panel.raw(), cx).map(Box::new),
                    invite: self.invite_snap(panel.raw(), cx),
                    failed_invites: self.failed_invites_snap(account, room),
                })
            }
            PanelKind::Settings(account) => {
                let state = self.editors.get(&panel.raw())?;
                let view = match (self.subject(account), cx.try_global::<SettingsGlobal>()) {
                    (Some(subject), Some(settings)) => settings_editor::view(
                        &settings.0,
                        &subject,
                        state.target,
                        &self.editor_notes(account, cx),
                    )
                    .map_err(|e| e.to_string()),
                    (None, _) => Err("this editor's account has stopped".to_owned()),
                    (_, None) => Err("no settings store in this window".to_owned()),
                };
                // The snapshot says why an editor shows no rows.
                let view = match view {
                    Ok(view) => view,
                    Err(text) => {
                        return Some(ModelSnap::Settings {
                            account: account.map(|a| a + 1),
                            targets: Vec::new(),
                            format: "jsonc",
                            notice: None,
                            editing: false,
                            draft_chars: 0,
                            message: Some((text, true)),
                            rows: Vec::new(),
                        });
                    }
                };
                Some(ModelSnap::Settings {
                    account: account.map(|a| a + 1),
                    targets: view
                        .targets
                        .iter()
                        .map(|t| (t.name.clone(), t.selected))
                        .collect(),
                    format: match view.format {
                        kyubi_settings::schema::FileFormat::Jsonc => "jsonc",
                        kyubi_settings::schema::FileFormat::Toml => "toml",
                        kyubi_settings::schema::FileFormat::Yaml => "yaml",
                    },
                    notice: view.notice.map(str::to_owned),
                    editing: state.editing,
                    draft_chars: state.input.read(cx).value().chars().count(),
                    message: state.message.clone().map(|m| (m.text, m.error)),
                    rows: view
                        .rows
                        .into_iter()
                        .enumerate()
                        .map(|(i, r)| SettingRowSnap {
                            key: r.key,
                            value: r.value,
                            origin: r.origin,
                            here: r.here,
                            refusal: r.refusal,
                            overridden_by: r.overridden_by,
                            limited_by: r.limited_by,
                            managed_by: r.managed_by,
                            also_set_in: r.also_set_in,
                            selected: i == state.selection,
                            experimental: r.experimental,
                            next_start: r.next_start || r.next_launch,
                            inactive_here: r.inactive_here,
                        })
                        .collect(),
                })
            }
            PanelKind::SpaceBrowser(context) => self.browser_model(context),
            PanelKind::Thread(..) | PanelKind::ThreadList(..) => self.thread_model(panel, cx),
            PanelKind::Event(_, _, focus) => self.focused_model(focus),
            PanelKind::Members(..) => self.members_model(panel, cx),
            PanelKind::Verification(_) => {
                self.verification_model(panel).map(ModelSnap::Verification)
            }
            PanelKind::Source(_, _, context) => self.source_model(context),
            PanelKind::View(ViewKind::AccountManager) => Some(ModelSnap::AccountManager(
                self.manager_snap(panel.raw(), cx),
            )),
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
            PanelKind::View(_) => None,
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
                    .map(|p| PanelSnap {
                        id: p.raw(),
                        view: self.panel_view_name(p),
                        label: self.panel_title(p),
                        model: self.panel_model(p, cx),
                    })
                    .collect(),
                active,
                collapsed,
            },
        })
    }

    fn render_node(
        &mut self,
        id: NodeId,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        match self.layout.node(id) {
            Some(NodeView::Split {
                axis,
                children,
                weights,
            }) => {
                let total: u32 = weights.iter().sum::<u32>().max(1);
                let mut split = div()
                    .flex()
                    .size_full()
                    .id(SharedString::from(format!("split-{}", node_name(id))));
                split = match axis {
                    Axis::Horizontal => split.flex_row(),
                    Axis::Vertical => split.flex_col(),
                };
                let border = self.tokens.border;
                let mut kids: Vec<AnyElement> = Vec::with_capacity(2 * children.len());
                for (c, (child, w)) in children
                    .into_iter()
                    .zip(weights.iter().copied())
                    .enumerate()
                {
                    // A divider between each child and the one before it.
                    if let Some(before) = c.checked_sub(1)
                        && let Some(&weight) = weights.get(before)
                    {
                        kids.push(self.render_divider(id, axis, before, weight));
                    }
                    // EX-1: the weight becomes a flex fraction; the integer
                    // geometry, not pixels, decides adjacency.
                    #[expect(
                        clippy::cast_precision_loss,
                        reason = "weights sum to at most 10 000, exact in f32"
                    )]
                    let share = relative(w as f32 / total as f32);
                    let cell = div().flex().overflow_hidden().border_color(border);
                    let cell = match axis {
                        Axis::Horizontal => cell.h_full().w(share),
                        Axis::Vertical => cell.w_full().h(share),
                    };
                    kids.push(
                        cell.child(self.render_node(child, win, cx))
                            .into_any_element(),
                    );
                }
                split.children(kids).into_any_element()
            }
            Some(NodeView::TabGroup {
                panels,
                active,
                collapsed: _,
            }) => self.render_group(id, &panels, active, win, cx),
            None => div().into_any_element(),
        }
    }

    fn render_group(
        &mut self,
        id: NodeId,
        panels: &[PanelId],
        active: usize,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let focused = self.layout.focus() == id;
        let drawn = self.layout.draw_state(id, win.0, win.1);
        let group_name = node_name(id);
        if drawn == Drawn::Hidden {
            return div().into_any_element();
        }
        let count = panels.len();
        let tabs: Vec<AnyElement> = panels
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let title = self.panel_title(*p);
                let is_active = i == active;
                div()
                    .id(SharedString::from(format!("tab-{}", p.raw())))
                    .role(Role::Tab)
                    .aria_label(title.clone())
                    .aria_selected(is_active)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .on_a11y_action(
                        gpui::AccessibleAction::Click,
                        a11y::select_handler(
                            None,
                            Box::new(actions::ActivatePanel { panel: p.raw() }),
                        ),
                    )
                    .px_2()
                    .py_0p5()
                    .when(is_active, |d| {
                        d.bg(if focused { t.accent_bg } else { t.tab_active })
                            .text_color(t.fg)
                    })
                    .when(!is_active, |d| d.text_color(t.muted))
                    .child(title)
                    .into_any_element()
            })
            .collect();
        let mut group = div()
            .id(SharedString::from(format!("group-{group_name}")))
            .role(Role::Group)
            .aria_label(format!("Tab group {group_name}"))
            .accessibility_id(format!("kyubi.group.{group_name}"))
            .key_context("TabGroup")
            .relative()
            .child(self.hint_target(hints::HintAction::Group(id)))
            .flex()
            .flex_col()
            .size_full()
            .border_1()
            .border_color(if focused { t.accent } else { t.border });
        if drawn == Drawn::Strip {
            // A collapsed group is its tab list, drawn as a strip and
            // reported collapsed.
            let text = format!("{count} tabs");
            return group
                .child(
                    div()
                        .id(SharedString::from(format!("tabs-{group_name}")))
                        .role(Role::TabList)
                        .aria_label(format!("{text}, collapsed"))
                        .aria_expanded(false)
                        .px_1()
                        .text_color(t.muted)
                        .child(text),
                )
                .into_any_element();
        }
        let tab_bar = div()
            .id(SharedString::from(format!("tabs-{group_name}")))
            .role(Role::TabList)
            .aria_label("Tabs")
            .aria_expanded(true)
            .flex()
            .flex_row()
            .gap_1()
            .bg(if focused {
                t.tab_bar_focused
            } else {
                t.tab_bar
            })
            .children(tabs);
        group = group.child(tab_bar);
        if let Some(panel) = panels.get(active).copied() {
            let kind = self.panel_kind(panel);
            let view = self.panel_view_name(panel);
            let key_context = match kind {
                PanelKind::View(ViewKind::AccountManager) if self.removing(panel.raw()) => {
                    "AccountManager removing"
                }
                PanelKind::View(ViewKind::AccountManager) if self.renaming(panel.raw()) => {
                    "AccountManager renaming"
                }
                PanelKind::View(kind) => kind.key_context(),
                PanelKind::Timeline(..)
                    if self
                        .timeline_ui
                        .get(&panel.raw())
                        .is_some_and(|u| u.confirm.is_some()) =>
                {
                    "Timeline confirming"
                }
                PanelKind::Timeline(..)
                    if self
                        .timeline_ui
                        .get(&panel.raw())
                        .is_some_and(|u| u.send_confirm.is_some()) =>
                {
                    "Timeline send_confirming"
                }
                PanelKind::Timeline(..) if self.link_asking(panel.raw()) => "Timeline link_asking",
                PanelKind::Timeline(..) => "Timeline",
                PanelKind::Settings(_) => ViewKind::Settings.key_context(),
                PanelKind::SpaceBrowser(context) => self
                    .browsers
                    .get(&context)
                    .map_or("Navigation SpaceBrowser", BrowserUi::key_context),
                PanelKind::Thread(..) if self.thread_send_confirming(panel.raw()) => {
                    "ThreadPanel send_confirming"
                }
                PanelKind::Thread(..) => "ThreadPanel",
                PanelKind::ThreadList(..) => "Navigation ThreadList",
                PanelKind::Event(..) => "EventPanel",
                PanelKind::Members(..) if self.member_chat_asking(panel.raw()) => {
                    "Navigation Members chat_asking"
                }
                PanelKind::Members(..) => "Navigation Members",
                PanelKind::Verification(account) => self.verification_key_context(account),
                PanelKind::Source(..) => source::SOURCE_CONTEXT,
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
                .flex()
                .flex_col()
                .gap_1()
                .p_3()
                .flex_grow(1.)
                .min_h_0()
                .text_color(t.fg)
                .on_action(cx.listener(move |this, a: &composer::Send, w, cx| {
                    this.enter_from(panel, a.secondary, w, cx);
                }))
                .on_action(cx.listener(move |this, _: &composer::Leave, w, cx| {
                    this.escape_from(panel, w, cx);
                }))
                .on_action(cx.listener(move |this, a: &composer::Attach, w, cx| {
                    this.attach(panel, a.path.clone(), w, cx);
                }));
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
                PanelKind::Members(account, _) => {
                    self.install_member_reports(body, account, panel.raw(), cx)
                }
                _ => self.install_space_actions(body, kind, panel.raw(), cx),
            };
            let body = match kind {
                PanelKind::View(ViewKind::Navigator) if !self.accounts.is_empty() => {
                    body.child(self.render_navigator(panel))
                }
                PanelKind::View(ViewKind::AccountManager) if !self.accounts.is_empty() => {
                    body.child(self.render_account_manager(panel))
                }
                PanelKind::View(ViewKind::Features) if !self.live_accounts().is_empty() => {
                    body.child(self.render_features(panel, cx))
                }
                PanelKind::Timeline(account, room) => {
                    body.child(self.render_timeline(panel, account, room, cx))
                }
                PanelKind::Settings(account) => {
                    body.child(self.render_settings(panel, account, cx))
                }
                PanelKind::SpaceBrowser(context) => {
                    body.child(self.render_space_browser(panel, context))
                }
                PanelKind::Thread(account, room, thread) => {
                    body.child(self.render_thread(panel, account, room, thread, cx))
                }
                PanelKind::ThreadList(account, room) => {
                    body.child(self.render_thread_list(panel, account, room))
                }
                PanelKind::Event(_, _, focus) => body.child(self.render_focused(panel, focus, cx)),
                PanelKind::Members(account, room) => {
                    body.child(self.render_members(panel, account, room, cx))
                }
                PanelKind::Verification(account) => {
                    body.child(self.render_verification(panel, account))
                }
                PanelKind::Source(_, _, context) => {
                    body.child(self.render_source_panel(panel.raw(), context))
                }
                PanelKind::View(kind) => {
                    let p = panel.raw();
                    let start = kind == ViewKind::Start;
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
                            .when(i > 0, |d| d.text_color(t.muted).text_sm())
                            .child(*line)
                    }))
                    .when(start, |d| d.child(self.render_start_accounts(p)))
                }
            };
            group = group.child(body);
        }
        group.into_any_element()
    }

    /// The start panel's accounts button, which opens the account manager
    /// through `workspace::OpenAccountManager`, as `space o a` does. It is
    /// invocable in AccessKit's sense (clickable, with no selected,
    /// toggled or expanded state), so UIA gives it `InvokePattern`; it
    /// registers no accessibility Click handler of its own, so Invoke
    /// takes GPUI's fallback, a mouse click synthesized at the node's
    /// centre, which reaches `on_click` (Q88).
    fn render_start_accounts(&self, p: u64) -> AnyElement {
        div()
            .id(SharedString::from(format!("start-accounts-{p}")))
            .role(Role::Button)
            .aria_label("Open accounts")
            .accessibility_id(format!("kyubi.panel.start.{p}.accounts"))
            .when_some(
                self.frame_keys.start_accounts(p),
                StatefulInteractiveElement::aria_keyshortcuts,
            )
            .mt_2()
            .px_2()
            .border_1()
            .border_color(self.tokens.border)
            .cursor_pointer()
            .text_color(self.tokens.accent)
            .on_click(|_, window, cx| {
                window.dispatch_action(Box::new(actions::OpenAccountManager), cx);
            })
            .child("Open accounts")
            .into_any_element()
    }

    /// An account marker (accounts-and-crypto.md, Account markers): a
    /// swatch of the account's palette colour beside `text`, so the marker
    /// never rests on colour (WCAG 2.2 SC 1.4.1). Tabs, rail markers and
    /// entries pass the tag where one is set and the label otherwise
    /// ([`Self::marker_text`]); headers and the composer pass the label.
    fn marker(&self, marker: &Marker, text: &str, strong: bool) -> gpui::Div {
        let t = &self.tokens;
        let colour = t
            .accounts
            .get(usize::from(marker.colour))
            .copied()
            .unwrap_or(t.accent);
        div()
            .flex()
            .flex_row()
            .items_center()
            .gap_1()
            .px_1()
            .border_1()
            .rounded_sm()
            .border_color(if strong { colour } else { t.border })
            .text_color(if strong { t.fg } else { t.muted })
            .child(div().size_2().rounded_sm().bg(colour))
            .child(text.to_owned())
    }

    /// The encryption states account `account`'s marker shows beside it
    /// (accounts-and-crypto.md, Cross-signing bootstrap; Recovery and key
    /// backup): "unverified device", "recovery not set up" or "recovery
    /// incomplete", each in words; none when no state has a mark. The
    /// rail, the timeline's header and the composer's draw it.
    fn crypto_marks(&self, account: usize) -> Option<gpui::Div> {
        let marks = self.verification.marks(account);
        (!marks.is_empty()).then(|| {
            div()
                .flex()
                .flex_row()
                .gap_1()
                .text_sm()
                .text_color(self.tokens.muted)
                .children(marks.into_iter().map(|m| format!("({})", m.text())))
        })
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

    /// What a short marker shows: the tag where one is set, the label
    /// otherwise.
    fn marker_text(account: &AccountModel) -> String {
        account
            .marker
            .tag
            .clone()
            .unwrap_or_else(|| account.label.clone())
    }

    /// The navigator (D38): the account rail, the browsed account's space
    /// tabs, and the chosen tab's rooms. Every entry is a room seen through
    /// the browsed account and is opened through it. Entries are named by
    /// interned keys, never by room ID.
    fn render_navigator(&mut self, panel: PanelId) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        let account = self.nav.account;
        let rail: Vec<AnyElement> = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.removed)
            .map(|(i, a)| {
                let selected = i == account;
                div()
                    .id(SharedString::from(format!("rail-{p}-{}", i + 1)))
                    .role(Role::Tab)
                    .aria_label(format!(
                        "{}, {}{}",
                        a.label,
                        accounts::state_name(a.state),
                        self.crypto_marks_label(i)
                    ))
                    .aria_selected(selected)
                    .accessibility_id(format!("kyubi.panel.navigator.{p}.account.{}", i + 1))
                    .when_some(
                        self.frame_keys.rail(p, i + 1),
                        StatefulInteractiveElement::aria_keyshortcuts,
                    )
                    .on_a11y_action(
                        gpui::AccessibleAction::Click,
                        a11y::select_handler(
                            Some(p),
                            Box::new(navigator::BrowseAccount { account: i + 1 }),
                        ),
                    )
                    .flex()
                    .flex_row()
                    .gap_1()
                    .child(self.marker(&a.marker, &Self::marker_text(a), selected))
                    .children(self.crypto_marks(i))
                    .into_any_element()
            })
            .collect();
        let spaces: Vec<(Tab, String)> = self.accounts.get(account).map_or_else(Vec::new, |m| {
            m.strip
                .iter()
                .map(|s| (Tab::Space(s.space), s.name.clone()))
                .collect()
        });
        let tabs: Vec<AnyElement> = std::iter::once((Tab::Outside, "Rooms".to_owned()))
            .chain(spaces)
            .map(|(tab, name)| {
                let selected = tab == self.nav.tab;
                let key = match tab {
                    Tab::Outside => "outside".to_owned(),
                    Tab::Space(k) => k.0.to_string(),
                };
                div()
                    .id(SharedString::from(format!("navtab-{p}-{key}")))
                    .role(Role::Tab)
                    .aria_label(match tab {
                        Tab::Outside => "Rooms outside spaces".to_owned(),
                        Tab::Space(_) => name.clone(),
                    })
                    .aria_selected(selected)
                    .accessibility_id(format!("kyubi.panel.navigator.{p}.tab.{key}"))
                    .on_a11y_action(
                        gpui::AccessibleAction::Click,
                        a11y::select_handler(
                            Some(p),
                            Box::new(navigator::ShowTab { tab: key.clone() }),
                        ),
                    )
                    .px_2()
                    .when(selected, |d| d.bg(t.accent_bg).text_color(t.fg))
                    .when(!selected, |d| d.text_color(t.muted))
                    .child(name)
                    .into_any_element()
            })
            .collect();
        let label = self
            .accounts
            .get(account)
            .map_or_else(String::new, |a| a.label.clone());
        let (marker, short) = self.accounts.get(account).map_or_else(
            || (Marker::default(), String::new()),
            |a| (a.marker.clone(), Self::marker_text(a)),
        );
        let rooms = self.nav_rooms();
        let count = rooms.len();
        let entries: Vec<AnyElement> = rooms
            .into_iter()
            .enumerate()
            .map(|(i, (room, name))| {
                let selected = i == self.nav.selection;
                let k = self.timeline_context(account, room).raw();
                div()
                    .id(SharedString::from(format!("entry-{p}-{k}")))
                    .role(Role::ListBoxOption)
                    .aria_label(self.nav_entry_label(i, &name, &label))
                    .aria_selected(selected)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .accessibility_id(format!("kyubi.panel.navigator.{p}.entry.{k}"))
                    .on_a11y_action(
                        gpui::AccessibleAction::Click,
                        a11y::select_handler(Some(p), Box::new(navigator::Select { entry: k })),
                    )
                    // Focus stays on the panel while j and k move the
                    // selection, so the selected entry is the active
                    // descendant a screen reader announces.
                    .when(selected, StatefulInteractiveElement::aria_active_descendant)
                    .px_1()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .when(selected, |d| d.bg(t.accent_bg))
                    .child(self.marker(&marker, &short, false))
                    .child(name)
                    .into_any_element()
            })
            .collect();
        div()
            .id(SharedString::from(format!("navigator-{p}")))
            .role(Role::Navigation)
            .aria_label(format!("Navigator, {label}"))
            .flex()
            .flex_col()
            .gap_1()
            .size_full()
            .child(
                div()
                    .id(SharedString::from(format!("rail-{p}")))
                    .role(Role::TabList)
                    .aria_label("Accounts")
                    .flex()
                    .flex_row()
                    .gap_1()
                    .children(rail),
            )
            .children(self.accounts.get(account).map(|a| {
                let state = accounts::state_name(a.state);
                div()
                    .id(SharedString::from(format!("nav-sync-{p}")))
                    .role(Role::Status)
                    .aria_label(format!("{}: {state}", a.label))
                    .accessibility_id(format!("kyubi.panel.navigator.{p}.sync"))
                    .text_sm()
                    .text_color(t.muted)
                    .child(state)
            }))
            .child(
                div()
                    .id(SharedString::from(format!("navtabs-{p}")))
                    .role(Role::TabList)
                    .aria_label(format!("Spaces of {label}"))
                    .flex()
                    .flex_row()
                    .gap_1()
                    .border_b_1()
                    .border_color(t.border)
                    .children(tabs),
            )
            .child(
                div()
                    .id(SharedString::from(format!("tree-{p}")))
                    .role(Role::ListBox)
                    .aria_label(format!("Rooms of {label}"))
                    .flex()
                    .flex_col()
                    .children(entries),
            )
            .children(self.render_navigator_report(p))
            .into_any_element()
    }

    /// What a settings editor says about the feature modules: an account's
    /// editor marks the settings of a module whose gate is closed for the
    /// account, by its account-level resolution.
    fn editor_notes(&self, account: Option<usize>, cx: &gpui::App) -> settings_editor::ModuleNotes {
        settings_editor::ModuleNotes::installed(cx, &|id| {
            account.is_some_and(|a| self.features.account_active(a, id) == Some(false))
        })
    }

    /// A settings editor panel: the store's rows for its context, or why
    /// there are none.
    fn render_settings(
        &self,
        panel: PanelId,
        account: Option<usize>,
        cx: &gpui::App,
    ) -> AnyElement {
        let t = &self.tokens;
        let label = account
            .and_then(|a| self.accounts.get(a))
            .map_or_else(|| "this window".to_owned(), |a| a.label.clone());
        let state = self.editors.get(&panel.raw());
        let view = match (
            self.subject(account),
            cx.try_global::<SettingsGlobal>(),
            state,
        ) {
            (Some(subject), Some(settings), Some(state)) => settings_editor::view(
                &settings.0,
                &subject,
                state.target,
                &self.editor_notes(account, cx),
            )
            .map_err(|e| e.to_string()),
            (_, None, _) => Err("No settings store in this window".to_owned()),
            _ => Err("This editor's account has stopped".to_owned()),
        };
        match (view, state) {
            (Ok(view), Some(state)) => {
                settings_editor::render(&view, state, panel.raw(), &label, t)
            }
            (Err(text), _) => div().text_color(t.muted).child(text).into_any_element(),
            (Ok(_), None) => div().into_any_element(),
        }
    }

    /// The Features view: each live account's modules, with why each is
    /// active or not and its services' last statuses.
    fn render_features(&self, panel: PanelId, cx: &gpui::App) -> AnyElement {
        let accounts: Vec<crate::features::diagnostics::AccountLines<'_>> = self
            .live_accounts()
            .into_iter()
            .filter_map(|i| {
                Some(crate::features::diagnostics::AccountLines {
                    account: i + 1,
                    label: &self.accounts.get(i)?.label,
                    lines: self.features.lines(i, cx),
                })
            })
            .collect();
        crate::features::diagnostics::render(&accounts, panel.raw(), &self.tokens)
    }

    /// The account manager: each account with its label and state.
    fn render_account_manager(&self, panel: PanelId) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        let selected = self.manager_selection(p);
        let live = self.live_accounts();
        let list = div()
            .id(SharedString::from(format!("accounts-{p}")))
            .role(Role::List)
            .aria_label("Accounts")
            .flex()
            .flex_col()
            .children(live.iter().enumerate().filter_map(|(place, &i)| {
                let a = self.accounts.get(i)?;
                let state = accounts::state_name(a.state);
                let chosen = selected == Some(i);
                Some(
                    div()
                        .id(SharedString::from(format!("account-{p}-{i}")))
                        .role(Role::ListItem)
                        .aria_label(format!("{}, {state}", a.label))
                        .aria_selected(chosen)
                        .aria_position_in_set(place + 1)
                        .aria_size_of_set(live.len())
                        .accessibility_id(format!(
                            "kyubi.panel.account_manager.{p}.entry.{}",
                            i + 1
                        ))
                        .flex()
                        .flex_row()
                        .gap_2()
                        .when(chosen, |d| d.bg(t.accent_bg))
                        .on_a11y_action(
                            gpui::AccessibleAction::Click,
                            a11y::select_handler(
                                Some(p),
                                Box::new(account_manager::manager_actions::Select {
                                    account: i + 1,
                                }),
                            ),
                        )
                        .child(a.label.clone())
                        .child(div().text_color(t.muted).child(state)),
                )
            }));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(list)
            .children(self.render_rename_dialog(p))
            .children(self.render_removal_dialog(p))
            .into_any_element()
    }

    /// A timeline panel: its header naming the room and the sending
    /// account, its rows through the panel's list, and its composer.
    fn render_timeline(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let room_name = model.room_name(room);
        let ui = self.timeline_ui.get(&p);
        // What draws the rows the core timeline does not: a module's
        // renderer or the generic fallback, as the core chooses for the
        // room's resolutions (features-and-mscs.md, Renderer registry).
        let modules = row_actions::modules_or_none(cx);
        let setting = self
            .features
            .unsupported_events(account, room, &model.acct.to_string(), cx);
        // The list holds one item for each row of the mirror, drawn or not
        // (verification.md §36, reading 1), and draws each by its place.
        // The rows' places among those drawn, for the feed's set positions,
        // are counted once a frame.
        let positions = Rc::new(self.drawn_positions(account, room, &modules, setting));
        let rows = self.lists.list(p).cloned().map(|state| {
            list(
                state,
                cx.processor(move |this: &mut Self, ix: usize, _window, cx| {
                    let drawn = DrawnRows {
                        modules: &modules,
                        setting,
                        positions: &positions,
                    };
                    this.render_timeline_row(panel, account, room, ix, &drawn, cx)
                }),
            )
            // The feed's column gives the list the height left over
            // (the gpui skill's `list` example).
            .flex_1()
            .w_full()
        });
        // The confirmation before acting on a pooled row, and the reply
        // target above the composer.
        let confirm = ui.and_then(|u| u.confirm.as_ref()).map(|pending| {
            let (_, by) = self.decrypter(pending.by);
            let text = row_actions::confirm_text(&pending.act, &model.label, &by);
            div()
                .id(SharedString::from(format!("confirm-{p}")))
                .role(Role::AlertDialog)
                .aria_label(text.clone())
                .accessibility_id(format!("kyubi.panel.timeline.{p}.confirm"))
                .border_1()
                .border_color(t.border)
                .p_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(text)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_color(t.muted)
                        .child(format!("enter: continue as {}", model.label))
                        .child(format!("o: open as {by}"))
                        .child("escape: cancel"),
                )
        });
        // The confirmation `composer.confirm_send` asks for, naming the
        // account the send goes out as.
        let send_confirm = ui.and_then(|u| u.send_confirm.as_ref()).map(|_| {
            let text = send_as::confirm_text(&model.label);
            div()
                .id(SharedString::from(format!("send-confirm-{p}")))
                .role(Role::AlertDialog)
                .aria_label(text.clone())
                .accessibility_id(format!("kyubi.panel.timeline.{p}.send_confirm"))
                .border_1()
                .border_color(t.border)
                .p_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(text)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_color(t.muted)
                        .child(format!("enter: send as {}", model.label))
                        .child("escape: cancel"),
                )
        });
        let reply = ui.and_then(|u| u.reply_to).map(|(row, _, _)| {
            let sender = model
                .timelines
                .get(&room)
                .and_then(|rows| rows.iter().find(|r| r.key == row))
                .map_or_else(String::new, |r| r.sender_name.clone());
            div()
                .id(SharedString::from(format!("reply-{p}")))
                .role(Role::Status)
                .aria_label(format!("Replying to {sender}"))
                .accessibility_id(format!("kyubi.panel.timeline.{p}.reply"))
                .text_color(t.muted)
                .child(format!("Replying to {sender}"))
        });
        // The composer's header names the sending account with its marker,
        // and the timeline's header names the account it is seen through,
        // so the acting account is never in doubt (D38; accounts-and-crypto.md,
        // Never sending from the wrong account).
        let composer = self.composers.get(&p).map(|state| {
            // The input itself carries the composer's label and ID
            // (`reconcile_composers`); this group holds it with its header.
            div()
                .id(SharedString::from(format!("composer-{p}")))
                .role(Role::Group)
                .aria_label(format!("Composer, sending as {}", model.label))
                .key_context("Composer")
                .border_t_1()
                .border_color(t.border)
                .pt_1()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap_2()
                        .text_color(t.muted)
                        .child("Sending as")
                        .child(self.marker(&model.marker, &model.label, true))
                        .children(self.crypto_marks(account)),
                )
                .children(reply)
                .child(Textarea::new(state))
        });
        div()
            .flex()
            .flex_col()
            .size_full()
            .child(
                div()
                    .id(SharedString::from(format!("timeline-header-{p}")))
                    .role(Role::Heading)
                    .aria_label(format!(
                        "{room_name}, as {}{}",
                        model.label,
                        self.crypto_marks_label(account)
                    ))
                    .flex()
                    .flex_row()
                    .gap_2()
                    .child(self.marker(&model.marker, &model.label, true))
                    .children(self.crypto_marks(account))
                    .child(div().text_color(t.muted).child(room_name.clone()))
                    .child({
                        let state = accounts::state_name(model.state);
                        div()
                            .id(SharedString::from(format!("sync-{p}")))
                            .role(Role::Status)
                            .aria_label(format!("{}: {state}", model.label))
                            .accessibility_id(format!("kyubi.panel.timeline.{p}.sync"))
                            .ml_auto()
                            .text_sm()
                            .text_color(t.muted)
                            .child(state)
                    }),
            )
            .children(self.render_pinned(p, &room_name))
            .child(
                div()
                    .id(SharedString::from(format!("rows-{p}")))
                    // A feed: rows are added and removed at either end as
                    // history loads (WAI-ARIA 1.2, feed).
                    .role(Role::Feed)
                    .aria_label(format!("Messages in {room_name}"))
                    .flex()
                    .flex_col()
                    .flex_grow(1.)
                    .min_h_0()
                    .children(rows),
            )
            .children(confirm)
            .children(send_confirm)
            .children(self.render_link_ask(p))
            .children(self.render_failed_invites(p, account, room))
            .children(self.render_report(p, &room_name))
            .children(self.render_invite(p, &room_name))
            .children(self.render_poll_dialog(p))
            .children(self.render_review(p, &model.label, cx))
            .children(composer)
            .into_any_element()
    }

    /// The place among the rows the panel draws of each row of
    /// (`account`, `room`), from 0, and how many it draws: the rows the
    /// core's selection rests on (KS-35), a module's and the fallback's
    /// included (D55).
    fn drawn_positions(
        &self,
        account: usize,
        room: RoomKey,
        modules: &Modules,
        setting: UnsupportedEvents,
    ) -> (Vec<Option<usize>>, usize) {
        let dispatched = row_actions::Dispatched::Chosen {
            modules,
            resolutions: self.features.resolutions(account, Some(room)),
            setting,
        };
        let mut drawn = 0;
        let places = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .map_or_else(Vec::new, |rows| {
                rows.iter()
                    .map(|r| {
                        row_actions::is_listed(r, dispatched).then(|| {
                            drawn += 1;
                            drawn - 1
                        })
                    })
                    .collect()
            });
        (places, drawn)
    }

    /// The row at place `ix` of a timeline panel's list: the mirror's row
    /// there as the panel draws it, or nothing for a row it does not draw.
    fn render_timeline_row(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
        ix: usize,
        drawn_rows: &DrawnRows<'_>,
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let empty = || div().into_any_element();
        let Some(r) = self
            .accounts
            .get(account)
            .and_then(|m| m.timelines.get(&room))
            .and_then(|rows| rows.get(ix))
        else {
            return empty();
        };
        let (places, loaded) = drawn_rows.positions;
        let Some(at) = places.get(ix).copied().flatten() else {
            return empty();
        };
        let loaded = *loaded;
        let setting = drawn_rows.setting;
        let t = self.tokens.clone();
        let p = panel.raw();
        let selected = self.timeline_ui.get(&p).and_then(|u| u.selected);
        let is_selected = selected == Some(r.key);
        if r.content.is_dispatched() {
            let resolutions = self.features.resolutions(account, Some(room));
            let Some(choice) = drawn_rows.modules.choose(r, resolutions, setting) else {
                return empty();
            };
            // A formatted `m.text` the fallback may draw is parsed off the
            // UI thread, as a message's body is.
            self.parse_fallback((account, room), r, cx);
            let revealed = self.spoilers_revealed(p, r.key);
            let formatted = |html: &Arc<str>| self.fallback_formatted(html, revealed);
            let Some(drawn) = module_rows::prepare(r, choice, setting, (&t, &formatted), p) else {
                return empty();
            };
            // A module's row, such as a poll, that roots a thread or is
            // a reply in one carries its thread part as any row does.
            let mut label = drawn.label;
            if let Some(thread) = &r.thread {
                label.push_str(", ");
                label.push_str(&thread_rows::label_part(thread));
            }
            if r.pinned {
                label.push_str(", pinned");
            }
            return div()
                .id(SharedString::from(format!("row-{p}-{}", r.key.0)))
                .role(Role::Article)
                .aria_label(label)
                .aria_selected(is_selected)
                .aria_position_in_set(at + 1)
                .aria_size_of_set(loaded)
                .when(
                    is_selected,
                    StatefulInteractiveElement::aria_active_descendant,
                )
                .accessibility_id(format!("kyubi.panel.timeline.{p}.row.{}", r.key.0))
                .on_a11y_action(
                    gpui::AccessibleAction::Click,
                    a11y::select_handler(Some(p), Box::new(accounts::SelectRow { row: r.key.0 })),
                )
                .flex()
                .flex_col()
                .when(is_selected, |d| d.bg(t.accent_bg))
                .child(drawn.body)
                .children(self.render_row_thread(p, r))
                .children(send_status("timeline", p, r, &t))
                .into_any_element();
        }
        // What the row shows, and the shared-key badge or the trust notice
        // the key pool adds (D46).
        let (text, muted) = match (&r.content, r.pool) {
            // A spoiler's text stays out until the panel reveals it.
            (RowContent::Message { body }, _) => (self.shown_body(p, r, body), false),
            (RowContent::Undecryptable, Some(RowPool::Hidden { by })) => {
                (row_actions::hidden_text(&self.decrypter(by).1), true)
            }
            (RowContent::Undecryptable, _) => (row_actions::UNDECRYPTABLE_TEXT.to_owned(), true),
            _ => return empty(),
        };
        let badge = match r.pool {
            Some(RowPool::Shown { by, .. }) => {
                let (_, label) = self.decrypter(by);
                Some(row_actions::badge_text(&label))
            }
            _ => None,
        };
        let pending = matches!(r.send_state, SendState::Sending | SendState::Failed(_));
        // "sender, time, text", then the badge and the send state.
        let mut label = labels::row_head(&r.sender_name, r.time, &text);
        if let Some(b) = &badge {
            label.push_str(", ");
            label.push_str(b);
        }
        if let Some(thread) = &r.thread {
            label.push_str(", ");
            label.push_str(&thread_rows::label_part(thread));
        }
        if r.pinned {
            label.push_str(", pinned");
        }
        match r.send_state {
            SendState::Sending => label.push_str(", sending"),
            SendState::Failed(failure) => {
                label.push_str(", not sent: ");
                label.push_str(failure.text());
            }
            _ => {}
        }
        div()
            .id(SharedString::from(format!("row-{p}-{}", r.key.0)))
            .role(Role::Article)
            .aria_label(label)
            .aria_selected(is_selected)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(loaded)
            .when(
                is_selected,
                StatefulInteractiveElement::aria_active_descendant,
            )
            .accessibility_id(format!("kyubi.panel.timeline.{p}.row.{}", r.key.0))
            .on_a11y_action(
                gpui::AccessibleAction::Click,
                a11y::select_handler(Some(p), Box::new(accounts::SelectRow { row: r.key.0 })),
            )
            .relative()
            .child(self.hint_target(hints::HintAction::Row(panel, r.key)))
            .flex()
            .flex_col()
            .when(is_selected, |d| d.bg(t.accent_bg))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .gap_2()
                    .when(pending || muted, |d| d.text_color(t.muted))
                    .child(div().text_color(t.accent).child(r.sender_name.clone()))
                    .child(self.render_body(p, (account, room), r, text, cx)),
            )
            .children(self.render_row_thread(p, r))
            .children(send_status("timeline", p, r, &t))
            .when(r.pinned, |d| {
                d.child(div().text_sm().text_color(t.muted).child("pinned"))
            })
            .children(badge.map(|b| {
                div()
                    .id(SharedString::from(format!("badge-{p}-{}", r.key.0)))
                    .role(Role::Status)
                    .aria_label(b.clone())
                    .accessibility_id(format!("kyubi.panel.timeline.{p}.row.{}.badge", r.key.0))
                    .text_sm()
                    .text_color(t.muted)
                    .child(b)
            }))
            .into_any_element()
    }

    fn render_dock(
        &mut self,
        r: Region,
        win: (u32, u32),
        cx: &mut Context<'_, Self>,
    ) -> Option<AnyElement> {
        let root = self.layout.root(r)?;
        if self.layout.dock_visibility(r) == Visibility::Hidden {
            return None;
        }
        let size = self.layout.dock_size(r);
        let tree = self.render_node(root, win, cx);
        let dock = div()
            .id(SharedString::from(format!("region-{}", region_name(r))))
            .role(Role::Group)
            .aria_label(match r {
                Region::Left => "Left dock",
                Region::Right => "Right dock",
                _ => "Bottom dock",
            })
            .accessibility_id(format!("kyubi.dock.{}", region_name(r)))
            .flex()
            .flex_shrink_0()
            .bg(self.tokens.dock_bg);
        // EX-1: text units become rems.
        #[expect(
            clippy::cast_precision_loss,
            reason = "dock sizes are at most 120 text units, exact in f32"
        )]
        let dock = match r {
            Region::Bottom => dock.w_full().h(rems(size as f32 * 1.5)),
            _ => dock.h_full().w(rems(size as f32)),
        };
        Some(dock.child(tree).into_any_element())
    }
}

/// `index.generation`, the form snapshots use for a node.
/// What a timeline panel's list draws its rows by, counted once a frame.
struct DrawnRows<'a> {
    /// The frozen modules, whose renderers draw the rows the core timeline
    /// does not.
    modules: &'a Modules,
    /// The resolved `timeline.unsupported_events`.
    setting: UnsupportedEvents,
    /// Each row's place among the rows drawn, and how many are drawn.
    positions: &'a (Vec<Option<usize>>, usize),
}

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
    let lines = (f32::from(size.height) / (rem * 1.5))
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

/// A pending or failed row's send state as a `Status` node of its own
/// (ui-and-keyboard.md, Accessibility), `.row.<k>.send` in panel `p` of
/// `view` (a timeline or a thread panel); the row's label says it too.
fn send_status(
    view: &str,
    p: u64,
    r: &kyubi_matrix::account::rows::TimelineRow,
    t: &Tokens,
) -> Option<AnyElement> {
    let text = match r.send_state {
        SendState::Sending => "sending".to_owned(),
        SendState::Failed(failure) => format!("not sent: {}", failure.text()),
        _ => return None,
    };
    Some(
        div()
            .id(SharedString::from(format!("send-{p}-{}", r.key.0)))
            .role(Role::Status)
            .aria_label(text.clone())
            .accessibility_id(format!("kyubi.panel.{view}.{p}.row.{}.send", r.key.0))
            .text_sm()
            .text_color(t.muted)
            .child(text)
            .into_any_element(),
    )
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        self.frames = self.frames.wrapping_add(1);
        self.reconcile_composers(window, cx);
        self.reconcile_lists(cx);
        self.reconcile_threads(window, cx);
        self.reconcile_focused(cx);
        self.reconcile_members(window, cx);
        self.reconcile_verification();
        self.reconcile_browsers();
        self.reconcile_source();
        self.update_receipts(window, cx);
        self.update_title(window);
        self.hints.begin_frame();
        self.update_announcer(cx);
        self.read_frame_keys(window, cx);
        let win = window_units(window);
        let t = self.tokens.clone();
        let left = self.render_dock(Region::Left, win, cx);
        let right = self.render_dock(Region::Right, win, cx);
        let bottom = self.render_dock(Region::Bottom, win, cx);
        let centre_root = self.layout.root(Region::Centre);
        let centre = centre_root.map(|root| self.render_node(root, win, cx));
        let status: SharedString = self
            .status
            .as_ref()
            .map(StatusLine::text)
            .or_else(|| self.notice.clone())
            .unwrap_or_else(|| {
                let region = self
                    .layout
                    .region_of(self.layout.focus())
                    .map_or("centre", region_name);
                format!(
                    "{region}  {}",
                    self.panel_title(self.layout.focused_panel())
                )
                .into()
            });
        let focus_colour: Hsla = t.accent;
        div()
            .id("workspace")
            .role(Role::Application)
            .aria_label("kyubi")
            .key_context("Workspace")
            .size_full()
            .flex()
            .flex_col()
            .bg(t.bg)
            .text_color(t.fg)
            .text_sm()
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
                this.split(Axis::Horizontal, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SplitDown, w, cx| {
                this.split(Axis::Vertical, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SplitOutRight, w, cx| {
                this.split_out(Axis::Horizontal, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SplitOutDown, w, cx| {
                this.split_out(Axis::Vertical, w, cx);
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
                let p = this.layout.focused_panel();
                this.edit(w, cx, |l| l.close(p));
            }))
            .on_action(cx.listener(|this, _: &actions::CloseGroup, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.close_group(g));
            }))
            .on_action(cx.listener(|this, _: &actions::CloseOtherTabs, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.close_other_tabs(g));
            }))
            .on_action(cx.listener(|this, _: &actions::CloseOthers, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.close_others(g));
            }))
            .on_action(cx.listener(|this, _: &actions::ToggleZoom, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.toggle_zoom(g));
            }))
            .on_action(cx.listener(|this, _: &actions::Collapse, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.collapse(g));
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
                let d = Self::dock(a.side);
                this.edit(w, cx, |l| l.toggle_dock(d));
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
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.activate_relative(g, true));
            }))
            .on_action(cx.listener(|this, a: &actions::ActivatePanel, w, cx| {
                this.activate_panel(a.panel, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::PrevTab, w, cx| {
                let g = this.layout.focus();
                this.edit(w, cx, |l| l.activate_relative(g, false));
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
                this.edit(w, cx, |l| l.move_panel(p, Dest::Region(r)));
            }))
            .on_action(cx.listener(|this, a: &actions::MoveGroupToRegion, w, cx| {
                let (g, r) = (this.layout.focus(), Self::region(a.region));
                this.edit(w, cx, |l| l.move_group(g, Dest::Region(r)));
            }))
            .on_action(cx.listener(|this, _: &actions::OpenNavigator, w, cx| {
                this.open_view(ViewKind::Navigator, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenAccountManager, w, cx| {
                this.open_view(ViewKind::AccountManager, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenSettings, w, cx| {
                this.open_settings(w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::SelectNext, w, cx| {
                this.editor_action(settings_editor::EditorAction::Step(Step::Next), w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::SelectPrev, w, cx| {
                this.editor_action(settings_editor::EditorAction::Step(Step::Prev), w, cx);
            }))
            .on_action(cx.listener(|this, a: &settings_editor::Select, w, cx| {
                let action = settings_editor::EditorAction::Select(a.key.clone());
                this.editor_action(action, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::NextTarget, w, cx| {
                this.editor_action(settings_editor::EditorAction::Target(Step::Next), w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::PrevTarget, w, cx| {
                this.editor_action(settings_editor::EditorAction::Target(Step::Prev), w, cx);
            }))
            .on_action(cx.listener(|this, a: &settings_editor::SetTarget, w, cx| {
                this.editor_action(settings_editor::EditorAction::SetTarget(a.scope), w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::Edit, w, cx| {
                this.editor_action(settings_editor::EditorAction::Edit, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::Apply, w, cx| {
                this.editor_action(settings_editor::EditorAction::Apply, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::Cancel, w, cx| {
                this.editor_action(settings_editor::EditorAction::Cancel, w, cx);
            }))
            .on_action(cx.listener(|this, _: &settings_editor::Reset, w, cx| {
                this.editor_action(settings_editor::EditorAction::Reset, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::OpenLog, w, cx| {
                this.open_view(ViewKind::Log, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &crate::features::actions::Open, w, cx| {
                    this.open_view(ViewKind::Features, w, cx);
                }),
            )
            .on_action(cx.listener(|this, a: &actions::OpenLayout, w, cx| {
                this.open_layout(a.name.as_deref(), w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::ResetLayout, w, cx| {
                this.apply_preset(layouts::Preset::Classic, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &actions::palette::Open, w, cx| this.open_palette(w, cx)),
            )
            .on_action(cx.listener(|_, _: &actions::Quit, _, cx| cx.quit()))
            .on_action(cx.listener(|this, a: &accounts::AddPassword, _, cx| {
                this.add_password(a, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::Recover, _, cx| {
                this.recover(a, cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::SelectNext, _, cx| {
                this.move_room_selection(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::SelectPrev, _, cx| {
                this.move_room_selection(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::NextAccount, _, cx| {
                this.step_account(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::PrevAccount, _, cx| {
                this.step_account(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, a: &navigator::BrowseAccount, _, cx| {
                this.browse_account(a.account.checked_sub(1).unwrap_or(usize::MAX), cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::NextTab, _, cx| {
                this.step_tab(Step::Next, cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::PrevTab, _, cx| {
                this.step_tab(Step::Prev, cx);
            }))
            .on_action(cx.listener(|this, a: &navigator::ShowTab, _, cx| {
                this.show_tab(&a.tab, cx);
            }))
            .on_action(cx.listener(|this, a: &navigator::Select, _, cx| {
                this.select_entry(a.entry, cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::Open, w, cx| {
                this.open_selected_room(OpenKind::Target, w, cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::OpenRight, w, cx| {
                this.open_selected_room(OpenKind::Beside(Axis::Horizontal, Side::After), w, cx);
            }))
            .on_action(cx.listener(|this, _: &navigator::OpenBelow, w, cx| {
                this.open_selected_room(OpenKind::Beside(Axis::Vertical, Side::After), w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::FocusComposer, w, cx| {
                this.focus_composer(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::SelectNextRow, _, cx| {
                this.move_row(Move::Next, cx);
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
            .on_action(cx.listener(|this, a: &accounts::SelectRow, _, cx| {
                this.select_row(a.row, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::Reply, w, cx| {
                this.row_action(Act::Reply, w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::Quote, w, cx| {
                this.row_action(Act::Quote, w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::ViewSource, w, cx| {
                this.view_source(w, cx);
            }))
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
            .on_action(cx.listener(|this, a: &accounts::SelectThreadRoot, w, cx| {
                this.select_thread_root(a.row, w, cx);
            }))
            .on_action(cx.listener(|this, a: &accounts::React, w, cx| {
                this.row_action(Act::React(a.key.clone()), w, cx);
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
            .on_action(cx.listener(|this, _: &accounts::send_as::Confirm, w, cx| {
                this.send_confirm_continue(w, cx);
            }))
            .on_action(cx.listener(|this, _: &accounts::send_as::Cancel, _, cx| {
                this.send_confirm_cancel(cx);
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
                cx.listener(|this, _: &link_opener::actions::Confirm, w, cx| {
                    this.link_confirm(w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &link_opener::actions::Copy, _, cx| {
                this.link_copy(cx);
            }))
            .on_action(
                cx.listener(|this, _: &link_opener::actions::Cancel, _, cx| {
                    this.link_cancel(cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &link_opener::actions::CopyPermalink, w, cx| {
                    this.copy_permalink(w, cx);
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
            .on_action(cx.listener(|this, _: &pins::actions::GoToPinned, w, cx| {
                this.go_to_pinned(w, cx);
            }))
            .on_action(cx.listener(|this, a: &pins::actions::SelectPinned, _, cx| {
                this.select_pinned(a.entry, cx);
            }))
            .on_action(cx.listener(|this, a: &members::actions::Select, _, cx| {
                this.select_member(a.member, cx);
            }))
            .on_action(
                cx.listener(|this, a: &space_browser::actions::Select, _, cx| {
                    this.browser_select_entry(a.entry, a.list, cx);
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
                cx.listener(|this, _: &members::actions::OpenMembers, w, cx| {
                    this.open_members(w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &invites::actions::Open, w, cx| {
                this.open_invite(w, cx);
            }))
            .on_action(cx.listener(|this, _: &invites::actions::Send, w, cx| {
                this.send_invite(w, cx);
            }))
            .on_action(cx.listener(|this, _: &invites::actions::Cancel, w, cx| {
                this.cancel_invite(w, cx);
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
                cx.listener(|this, _: &removal::removal_actions::KeepSettings, w, cx| {
                    this.removal_step(removal::RemovalAct::KeepSettings, w, cx);
                }),
            )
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
            .on_action(
                cx.listener(|this, _: &account_manager::rename_actions::Cancel, w, cx| {
                    this.rename_step(account_manager::RenameAct::Cancel, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &reporting::actions::Cancel, w, cx| {
                this.cancel_report(w, cx);
            }))
            .on_action(cx.listener(|this, _: &poll_dialog::actions::Next, w, cx| {
                this.poll_dialog_step(poll_dialog::PollStep::Next, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &poll_dialog::actions::AddAnswer, w, cx| {
                    this.poll_dialog_step(poll_dialog::PollStep::AddAnswer, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &poll_dialog::actions::RemoveAnswer, w, cx| {
                    this.poll_dialog_step(poll_dialog::PollStep::RemoveAnswer, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &poll_dialog::actions::ToggleDisclosed, w, cx| {
                    this.poll_dialog_step(poll_dialog::PollStep::ToggleDisclosed, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &poll_dialog::actions::MoreSelections, w, cx| {
                    this.poll_dialog_step(poll_dialog::PollStep::MoreSelections, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &poll_dialog::actions::FewerSelections, w, cx| {
                    this.poll_dialog_step(poll_dialog::PollStep::FewerSelections, w, cx);
                }),
            )
            .on_action(cx.listener(|this, _: &poll_dialog::actions::Send, w, cx| {
                this.poll_dialog_step(poll_dialog::PollStep::Send, w, cx);
            }))
            .on_action(
                cx.listener(|this, _: &poll_dialog::actions::Cancel, w, cx| {
                    this.poll_dialog_step(poll_dialog::PollStep::Cancel, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::Send, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Send, w, cx);
                }),
            )
            .on_action(
                cx.listener(|this, _: &attachment_review::actions::Cancel, w, cx| {
                    this.review_step(attachment_review::ReviewStep::Cancel, w, cx);
                }),
            )
            .on_action(cx.listener(
                |this, _: &attachment_review::actions::ToggleKeepName, w, cx| {
                    this.review_step(attachment_review::ReviewStep::ToggleKeepName, w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &attachment_review::actions::ToggleOriginalQuality, w, cx| {
                    this.review_step(attachment_review::ReviewStep::ToggleOriginalQuality, w, cx);
                },
            ))
            .on_action(cx.listener(
                |this, _: &attachment_review::actions::ConfirmFindings, w, cx| {
                    this.review_step(attachment_review::ReviewStep::ConfirmFindings, w, cx);
                },
            ))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_grow(1.)
                    .min_h_0()
                    .children(left)
                    .child(
                        div()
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
                            .children(bottom),
                    )
                    .children(right),
            )
            .child(
                div()
                    .id("status-line")
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .accessibility_id("kyubi.status")
                    .px_2()
                    .h(px(22.))
                    .flex()
                    .items_center()
                    .border_t_1()
                    .border_color(focus_colour)
                    .text_color(t.muted)
                    .child(status)
                    .child(div().ml_4().child(self.render_announcer())),
            )
            .children(self.render_hints(cx))
            .child(self.which_key.clone())
            .children(self.palette.clone())
            .children(self.room_picker.clone())
    }
}

/// An account the workspace starts to mirror: a new login's or a restored
/// one's.
struct AccountStart {
    acct: kyubi_matrix::storage::AcctId,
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
/// `network.require_tor` is on (NP-4). It names no account, so it is right
/// for one and for several.
const TOR_REQUIRED: &str =
    "Not started: network.require_tor is on, and accounts that do not use Tor may not connect";

async fn drain_events(
    this: &gpui::WeakEntity<Workspace>,
    cx: &mut gpui::AsyncApp,
    index: usize,
    mut events: kyubi_matrix::account::actor::Events,
) {
    while let Some(event) = events.recv().await {
        let applied = this.update(cx, |this, cx| {
            // A space browser's hierarchy belongs to the browser,
            // not to the account's mirror.
            let event = match event {
                kyubi_matrix::account::actor::AccountEvent::Hierarchy { browser, update } => {
                    this.apply_hierarchy(index, browser, update);
                    None
                }
                kyubi_matrix::account::actor::AccountEvent::Threads(event) => {
                    this.threads.apply(index, event);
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
                kyubi_matrix::account::actor::AccountEvent::Focused(event) => {
                    this.focused.apply(index, event);
                    None
                }
                kyubi_matrix::account::actor::AccountEvent::Notification(facts) => {
                    this.notified(index, &facts, cx);
                    None
                }
                kyubi_matrix::account::actor::AccountEvent::TorRequired => {
                    this.status = Some(TOR_REQUIRED.into());
                    None
                }
                // A failed invite waits for the user's choice in its
                // room's timelines (`invites.rs`).
                kyubi_matrix::account::actor::AccountEvent::InviteFailed { invite, room } => {
                    this.invite_failed(index, invite, room, cx);
                    None
                }
                // The account's verifications and its device,
                // recovery and backup states belong to its
                // verification panel (`verification.rs`).
                event @ (kyubi_matrix::account::actor::AccountEvent::Verification { .. }
                | kyubi_matrix::account::actor::AccountEvent::Recovery(_)
                | kyubi_matrix::account::actor::AccountEvent::Backup(_)
                | kyubi_matrix::account::actor::AccountEvent::Device(_)) => {
                    this.verification_event(index, event, cx);
                    None
                }
                event => Some(event),
            };
            if let (Some(event), Some(account)) = (event, this.accounts.get_mut(index)) {
                let acct = account.acct.to_string();
                this.features.before_event(
                    index,
                    &acct,
                    &account.handle,
                    account.state,
                    &event,
                    cx,
                );
                // The kinds of a batch of changes to the account's
                // spaces: the core says which tab the navigator
                // browses once the batch is applied (RL-16).
                let spaces_batch = nav_tab::spaces_batch(&event);
                // New messages at a loaded timeline's end, which
                // the core's announcer hears (`announcer.rs`).
                let heard = announcer::added_rows(&event, |room| {
                    account.timelines.get(&room).map(eyeball_im::Vector::len)
                });
                // What a gate reads changed, so what the rows show
                // may have too.
                let gates = matches!(
                    event,
                    kyubi_matrix::account::actor::AccountEvent::ServerFacts(_)
                        | kyubi_matrix::account::actor::AccountEvent::RoomFacts { .. }
                        | kyubi_matrix::account::actor::AccountEvent::RoomSettings { .. }
                );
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
                for (account, room) in this.features.take_rebuilt() {
                    this.lists.rebuilt(account, room);
                }
                if let Some(batch) = spaces_batch {
                    this.spaces_changed(index, &batch);
                }
                if let Some((room, batch)) = timeline {
                    this.timeline_batch(index, room, &batch, cx);
                }
                if gates {
                    this.rows_shown_changed(index, cx);
                }
                if let Some((room, rows)) = heard {
                    this.heard_rows(index, room, &rows, cx);
                }
            }
            this.data_revision += 1;
            cx.notify();
        });
        if applied.is_err() {
            break;
        }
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
