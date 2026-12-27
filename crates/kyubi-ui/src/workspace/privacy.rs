// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The privacy dashboard
//! ([D590 to D593](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The privacy dashboard](../../../../docs/ui-and-keyboard.md#the-privacy-dashboard);
//! [verification.md §126](../../../../docs/verification.md#126-the-privacy-audit)):
//! what the accounts of the window's profile give away, how serious it is,
//! and the way to the remedy.
//!
//! What is a finding is the core's (`kyubi_core::privacy_audit`). This file
//! gathers what it is asked with and carries out what the user picks:
//!
//! - **What kyubi knows by itself** is read from the settings store
//!   (`privacy_settings.rs`), the account manager's comparison of the
//!   accounts ([`Manager::links`]) and the room lists, and each account's
//!   own store is asked for its devices. None of it sends anything. The
//!   list is made again [`PAUSE`] after something it rests on changed.
//! - **What only the homeserver knows** comes when the user presses Check,
//!   for one account at a time. "Check all" lets the accounts take turns by
//!   the core's `fan_out_schedule` (D11). The answers stay in memory.
//! - **Dismissals** are the core's marks. They are saved with the window's
//!   layout, sealed (`session_file.rs`).
//!
//! Addresses are drawn only while the user has them shown, and are hidden
//! again when the window loses the focus. No name, address or identifier is
//! in a label, a snapshot or a log line.
//!
//! What a finding says is `privacy_words.rs`, how it is drawn
//! `privacy_view.rs`.

use std::collections::{BTreeSet, HashMap};
use std::hash::{Hash as _, Hasher as _};
use std::time::Duration;

use gpui::{BorrowAppContext as _, Context, InteractiveElement, ScrollHandle, Task, Window};
use kyubi_core::address_facts::{self, HomeNetworks, Marking, NetworkKind, Sighting};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::navigator::Step;
use kyubi_core::privacy_audit::{
    self as audit, AccountFacts, DeviceFacts, DeviceName, Facts, Finding, Mark, SettingFacts,
    Severity, Shared,
};
use kyubi_core::timing::{Draw, GapBounds, fan_out_schedule};
use kyubi_matrix::account::actor::{AccountState, Command};
use kyubi_matrix::account::exposure::{Bound, Checked, ExposureCommand, OwnDevice, renewed};
use kyubi_matrix::account::linked::{Linked, Links, Of, Place, number};
use kyubi_matrix::account::room_settings::OwnPlace;
use kyubi_matrix::account::rows::Membership;
use kyubi_matrix::key_pool::{FAN_OUT_MAX_GAP_MS, FAN_OUT_MIN_GAP_MS};
use kyubi_matrix::networks::{self, Origin as NetworkOrigin};
use kyubi_settings::{SettingMeta, store::Settings};
use tokio::sync::oneshot;

use super::file_facts::MediaExposure;
use super::privacy_settings::{self, Postures};
use super::privacy_words::{self, About, Said, counted};
use super::status::StatusLine;
use super::{Workspace, labels, move_in};
use crate::accounts::{AccountsGlobal, Reader};
use crate::at_rest;
use crate::settings::SettingsGlobal;
use crate::settings_editor::EditorAction;
use crate::views::ViewKind;

/// How long after a change the list is made again: changes come in runs.
const PAUSE: Duration = Duration::from_millis(500);

/// The actions of the privacy dashboard (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold plain data"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Ask an account's homeserver what it has of the account.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = privacy)]
    pub struct Check {
        /// The account, from 1; the selected one's when absent.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Select a line of the dashboard: an account's, or a finding's.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = privacy)]
    pub struct Select {
        /// The account, from 1.
        #[serde(default)]
        pub account: Option<usize>,
        /// The finding, by its number, as in its `.finding.<n>` ID.
        #[serde(default)]
        pub finding: Option<u64>,
    }

    /// A way to deal with a finding.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum WayArg {
        /// Put the default of the setting back.
        Restore,
        /// Take the setting out of the rooms that set it themselves.
        Rooms,
        /// Open the settings editor at the setting.
        Setting,
        /// Take the time zone off the profile.
        TimeZone,
        /// Open the account's devices at the one the finding is about,
        /// which asks its homeserver for them.
        Device,
        /// Open the form that changes how the account connects.
        Connection,
        /// Show the account's direct chats in the navigator.
        DirectChats,
        /// Mark the network the account was seen from as the user's home
        /// network, or take the mark off.
        HomeNetwork,
        /// Go to the newest message whose picture gives something away.
        Pictures,
        /// Pause the account, so that it is not connected at the same time
        /// as the account of the other profile.
        Pause,
    }

    /// Deal with the selected finding, or with one named by its number.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = privacy)]
    pub struct Fix {
        /// The finding; the selected one when absent.
        #[serde(default)]
        pub finding: Option<u64>,
        /// How; what its first button does when absent.
        #[serde(default)]
        pub way: Option<WayArg>,
    }

    /// Dismiss a finding, or bring a dismissed one back.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = privacy)]
    pub struct Dismiss {
        /// The finding; the selected one when absent.
        #[serde(default)]
        pub finding: Option<u64>,
    }

    /// Show the addresses of one account, or hide them again: the one its
    /// homeserver saw, and those bound to it.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = privacy)]
    pub struct ToggleAddress {
        /// The account, from 1; the selected line's when absent.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Mark the network an account was last seen from as your home network,
    /// or take the mark off (D982).
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = privacy)]
    pub struct MarkHomeNetwork {
        /// The account, from 1; the selected line's when absent.
        #[serde(default)]
        pub account: Option<usize>,
        /// Whether to mark it or to take the mark off; whichever changes
        /// something when absent.
        #[serde(default)]
        pub home: Option<bool>,
    }

    /// Which findings are listed.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum SeverityArg {
        /// All of them.
        All,
        /// The ones that link profiles, or say who or where you are.
        High,
        /// The ones that narrow that down.
        Medium,
        /// The ones worth knowing.
        Info,
    }

    /// List only the findings of one severity, or all.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = privacy)]
    pub struct SetFilter {
        /// Which.
        pub severity: SeverityArg,
    }

    /// List only what concerns one account, or all.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = privacy)]
    pub struct ShowAccount {
        /// The account, from 1; all of them when absent.
        #[serde(default)]
        pub account: Option<usize>,
    }

    gpui::actions!(
        privacy,
        [
            /// Open the privacy dashboard, or focus it where it is.
            OpenDashboard,
            /// Ask the homeserver of every account of the profile, one
            /// after another.
            CheckAll,
            /// Show or hide the addresses of every listed account.
            ToggleAddresses,
            /// List the dismissed findings too, or leave them out.
            ToggleDismissed,
            /// Select the next line.
            SelectNext,
            /// Select the previous line.
            SelectPrev,
            /// Select the first line.
            SelectFirst,
            /// Select the last line.
            SelectLast,
            /// List the findings of the next severity.
            NextFilter,
            /// List the findings of the previous severity.
            PrevFilter,
        ]
    );
}

use actions::{SeverityArg, WayArg};

/// What tells one finding from every other for as long as the window lives:
/// it keeps its number while its counts, accounts and severity change.
#[derive(Clone, PartialEq, Eq, Hash)]
enum Key {
    Address(u64),
    Name(u64),
    Server(u64),
    SharedRooms,
    RoomsElsewhere(usize),
    Pool,
    Device(usize, u64),
    TimeZone(usize),
    Bound(usize),
    PlainChats(usize),
    Pictures(usize),
    HomeNetwork(usize),
    Setting(&'static str),
    Passphrase,
}

/// One finding of the list.
pub(super) struct Row {
    /// Its number in this window.
    pub(super) number: u64,
    /// The core's, its accounts by their places in [`Report::own`].
    pub(super) finding: Finding,
    pub(super) severity: Severity,
    pub(super) dismissed: bool,
    /// The accounts it concerns, by the window's index.
    pub(super) accounts: Vec<usize>,
    /// What a dismissal of it is; none for one that cannot be dismissed.
    mark: Option<Mark>,
}

impl Row {
    /// Whether it can be dismissed.
    pub(super) fn can_dismiss(&self) -> bool {
        self.mark.is_some()
    }
}

/// The list, and what it was made from.
#[derive(Default)]
pub(super) struct Report {
    /// The profile's accounts, by the window's index.
    own: Vec<usize>,
    /// The findings, in the core's order.
    pub(super) rows: Vec<Row>,
    /// The devices of the accounts, each with its account's index.
    devices: Vec<(usize, OwnDevice)>,
    postures: Postures,
    /// How many High findings are neither dismissed nor dealt with.
    pub(super) high: usize,
    /// How many accounts of other profiles have not run since kyubi
    /// started, so that their names and rooms are not known.
    pub(super) unread: usize,
    /// How many accounts of this profile have a display name that is not
    /// known yet.
    pub(super) unnamed: usize,
    /// Whether the accounts could not be compared at all.
    pub(super) unreadable: bool,
}

/// What is known of one account beyond the window's own model.
#[derive(Default)]
pub(super) struct Known {
    /// The devices as its own store has them.
    stored: Vec<OwnDevice>,
    /// The devices as its homeserver listed them.
    listed: Option<Listed>,
    /// Where this device was when the homeserver last saw it: the tables'
    /// word on the address in `listed`.
    pub(super) origin: Option<NetworkOrigin>,
    /// How the account connected when that was asked: the address says
    /// nothing of a connection made since.
    pub(super) route: Option<NetworkPolicy>,
    /// Whether its profile gives a time zone, once asked.
    time_zone: Option<bool>,
    /// The addresses bound to it, once asked.
    pub(super) bound: Option<Vec<Bound>>,
    pub(super) asking: Asking,
    /// Whether a part of the last answer is missing.
    pub(super) partial: bool,
    /// Whether the time zone was taken off while a check was under way,
    /// whose answer may be from before.
    cleared: bool,
}

/// A homeserver's list of an account's devices.
struct Listed {
    /// When it was asked, in milliseconds since the Unix epoch.
    at: u64,
    devices: Vec<OwnDevice>,
    /// What the account's own store had then.
    stored: Vec<OwnDevice>,
}

/// How far a check of an account is.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Asking {
    /// None is under way.
    #[default]
    No,
    /// It waits for the accounts before it.
    Waits,
    /// The homeserver is being asked.
    Asks,
}

impl Known {
    /// What the homeserver says of this device, and when it was asked.
    pub(super) fn this_device(&self) -> Option<(u64, Option<&OwnDevice>)> {
        let listed = self.listed.as_ref()?;
        Some((listed.at, listed.devices.iter().find(|device| device.this)))
    }
}

/// A line that can be selected.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Line {
    /// An account's, by the window's index.
    Account(usize),
    /// A finding's, by its number.
    Finding(u64),
}

/// The networks the user marked as home; none in a new window.
pub(super) struct Homes(pub(super) HomeNetworks);

impl Default for Homes {
    fn default() -> Self {
        Self(HomeNetworks::restored(&[]))
    }
}

/// What the window keeps of the privacy dashboard.
#[derive(Default)]
pub(super) struct PrivacyUi {
    pub(super) report: Report,
    known: HashMap<usize, Known>,
    numbers: HashMap<Key, u64>,
    pub(super) dismissed: Vec<Mark>,
    /// The networks the user marked as their home network (D982).
    pub(super) homes: Homes,
    pub(super) severity: Option<Severity>,
    pub(super) account: Option<usize>,
    pub(super) shows_dismissed: bool,
    /// The accounts whose addresses are drawn, by the window's index.
    addresses: BTreeSet<usize>,
    selected: Option<Line>,
    stale: bool,
    /// The accounts whose store is read again with the next list.
    reread: BTreeSet<usize>,
    /// Whether every account's older photos are counted again then.
    recount: bool,
    /// Whether the dashboard had the focus when a panel last got it.
    focused: bool,
    /// The wait before the list is made again.
    due: Option<Task<()>>,
    /// What each account's room list was when the findings were last made
    /// from it.
    rooms: HashMap<usize, RoomsSeen>,
    /// Hears of what accounts of any profile recorded since.
    _links_changed: Option<Task<()>>,
    /// Whether a "Check all" is under way.
    pub(super) taking_turns: bool,
    /// Whether a change of settings is on its way to disk.
    restoring: bool,
    pub(super) scroll: ScrollHandle,
    /// Stands for the account manager in tests, which have none.
    #[cfg(test)]
    pub(super) links: Option<Links>,
}

impl PrivacyUi {
    /// The state of a new window, which hears of what accounts record.
    pub(super) fn new(cx: &Context<'_, Workspace>) -> Self {
        Self {
            _links_changed: Workspace::follow_links(cx),
            ..Self::default()
        }
    }

    /// What is known of an account.
    pub(super) fn known(&self, account: usize) -> Option<&Known> {
        self.known.get(&account)
    }

    /// Whether the addresses of the account at `index` are drawn.
    pub(super) fn shows_address(&self, index: usize) -> bool {
        self.addresses.contains(&index)
    }

    /// Whether those of every listed account are.
    pub(super) fn shows_addresses(&self) -> bool {
        let mut accounts = self.accounts().peekable();
        accounts.peek().is_some() && accounts.all(|index| self.shows_address(index))
    }

    /// Whether the homeserver told of an address of the account at `index`.
    pub(super) fn has_address(&self, index: usize) -> bool {
        self.known(index).is_some_and(|known| {
            let device = known.this_device().and_then(|(_, device)| device);
            device.is_some_and(|device| device.address.is_some())
                || known.bound.as_ref().is_some_and(|bound| !bound.is_empty())
        })
    }

    /// The number of the network that the account at `index` was seen from,
    /// which is what a mark is put on; none where that is not known.
    pub(super) fn network(&self, index: usize) -> Option<u32> {
        self.known(index)?.origin.as_ref()?.network
    }

    /// The word for that network (D981); none before a check, and where the
    /// homeserver gave no address.
    pub(super) fn network_kind(&self, index: usize) -> Option<NetworkKind> {
        let origin = self.known(index)?.origin.as_ref()?;
        Some(origin.kind(&self.homes.0))
    }

    /// Whether the account at `index` went over Tor when its homeserver was
    /// asked where it saw it.
    pub(super) fn seen_over_tor(&self, index: usize) -> bool {
        matches!(
            self.known(index).and_then(|known| known.route),
            Some(NetworkPolicy::Tor | NetworkPolicy::TorExternal)
        )
    }

    /// The finding numbered `number`, while it is listed.
    pub(super) fn row(&self, number: u64) -> Option<&Row> {
        self.report.rows.iter().find(|row| row.number == number)
    }

    /// The findings the filters let through, in order.
    pub(super) fn shown(&self) -> impl Iterator<Item = &Row> {
        self.report.rows.iter().filter(|row| {
            self.severity.is_none_or(|only| only == row.severity)
                && self.account.is_none_or(|only| row.accounts.contains(&only))
                && (self.shows_dismissed || !row.dismissed)
        })
    }

    /// How many findings of `severity`, or of any, the account filter lets
    /// through, without the dismissed ones.
    pub(super) fn count(&self, severity: Option<Severity>) -> usize {
        let rows = self.report.rows.iter().filter(|row| !row.dismissed);
        rows.filter(|row| self.account.is_none_or(|only| row.accounts.contains(&only)))
            .filter(|row| severity.is_none_or(|only| only == row.severity))
            .count()
    }

    /// How many accounts have settings that could not be read.
    pub(super) const fn unread_settings(&self) -> usize {
        self.report.postures.unread
    }

    /// How many findings are dismissed.
    pub(super) fn dismissals(&self) -> usize {
        let rows = self.report.rows.iter();
        rows.filter(|row| row.dismissed).count()
    }

    /// The accounts that the table lists.
    pub(super) fn accounts(&self) -> impl Iterator<Item = usize> + '_ {
        let own = self.report.own.iter().copied();
        own.filter(|own| self.account.is_none_or(|only| only == *own))
    }

    /// Every line that can be selected, in order.
    fn lines(&self) -> Vec<Line> {
        self.accounts()
            .map(Line::Account)
            .chain(self.shown().map(|row| Line::Finding(row.number)))
            .collect()
    }

    /// The selected line, while it is listed.
    pub(super) fn selected(&self) -> Option<Line> {
        self.selected.filter(|line| self.lines().contains(line))
    }

    /// Forgets what is known of the account at `index`, which left.
    pub(super) fn forget_account(&mut self, index: usize) {
        self.known.remove(&index);
        self.rooms.remove(&index);
        self.reread.remove(&index);
        self.addresses.remove(&index);
        if self.account == Some(index) {
            self.account = None;
        }
        self.stale = true;
    }

    /// Takes the accounts that `gone` says left out of every dismissal, and
    /// whether that changed any (D593).
    pub(super) fn drop_dismissals(&mut self, gone: &dyn Fn(u64) -> bool) -> bool {
        let mut changed = false;
        self.dismissed.retain_mut(|mark| {
            let before = mark.accounts.len() + mark.room_accounts.len();
            mark.accounts.retain(|id| !gone(*id));
            mark.room_accounts.retain(|id| !gone(*id));
            let left = mark.accounts.len() + mark.room_accounts.len();
            changed |= left != before;
            // One that never had any is about Kyubi itself (D985).
            left > 0 || before == 0
        });
        self.stale |= changed;
        changed
    }
}

/// What of an account's room list the findings rest on.
#[derive(PartialEq, Eq)]
struct RoomsSeen {
    /// The joined rooms as one number, which their order does not change.
    joined: u64,
    plain_chats: usize,
}

impl RoomsSeen {
    fn of(model: &crate::accounts::AccountModel) -> Self {
        let joined = model
            .rooms
            .iter()
            .filter(|room| room.membership == Membership::Joined);
        Self {
            joined: joined.fold(0, |all, room| {
                let mut hasher = std::hash::DefaultHasher::new();
                room.room.hash(&mut hasher);
                all.wrapping_add(hasher.finish())
            }),
            plain_chats: plain_chats(model),
        }
    }
}

/// The number that stands for an account in a dismissal.
pub(super) fn account_number(acct: &str) -> u64 {
    number(Of::Account, acct)
}

/// The handlers of the dashboard's actions.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::OpenDashboard, w, cx| this.open_privacy(w, cx)))
        .on_action(cx.listener(|this, a: &actions::Check, _, cx| {
            this.check_privacy(a.account, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::CheckAll, _, cx| this.check_all_privacy(cx)))
        .on_action(cx.listener(|this, a: &actions::ToggleAddress, _, cx| {
            this.toggle_address(a.account, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleAddresses, _, cx| {
            let privacy = &mut this.privacy;
            if privacy.shows_addresses() {
                privacy.addresses.clear();
            } else {
                let accounts: Vec<usize> = privacy.accounts().collect();
                privacy.addresses.extend(accounts);
            }
            this.privacy_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleDismissed, _, cx| {
            this.privacy.shows_dismissed = !this.privacy.shows_dismissed;
            this.privacy_acted(cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
            this.move_privacy_selection(Step::Next, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
            this.move_privacy_selection(Step::Prev, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectFirst, _, cx| {
            this.move_privacy_selection(Step::First, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectLast, _, cx| {
            this.move_privacy_selection(Step::Last, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Select, _, cx| {
            this.select_privacy_line(a.account, a.finding, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Fix, w, cx| {
            this.fix_privacy(a.finding, a.way, w, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Dismiss, _, cx| {
            this.dismiss_privacy(a.finding, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::MarkHomeNetwork, _, cx| {
            let index = match a.account {
                Some(account) => account.checked_sub(1),
                None => this.privacy_account(),
            };
            this.mark_home_network(index, a.home, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::SetFilter, _, cx| {
            this.privacy.severity = severity_of(a.severity);
            this.privacy_acted(cx);
        }))
        .on_action(cx.listener(|this, a: &actions::ShowAccount, _, cx| {
            this.show_privacy_account(a.account, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::NextFilter, _, cx| {
            this.turn_privacy_filter(1, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::PrevFilter, _, cx| {
            this.turn_privacy_filter(FILTERS.len() - 1, cx);
        }))
}

/// The filters by severity, in order.
pub(super) const FILTERS: [(Option<Severity>, SeverityArg); 4] = [
    (None, SeverityArg::All),
    (Some(Severity::High), SeverityArg::High),
    (Some(Severity::Medium), SeverityArg::Medium),
    (Some(Severity::Info), SeverityArg::Info),
];

fn severity_of(arg: SeverityArg) -> Option<Severity> {
    let found = FILTERS.into_iter().find(|(_, a)| *a == arg);
    found.and_then(|(severity, _)| severity)
}

/// Said where the finding to act on has left the list since it was drawn.
const LEFT: &str = "Refused: the dashboard no longer lists that";

impl Workspace {
    /// `privacy::OpenDashboard`.
    fn open_privacy(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_in_preview(ViewKind::PrivacyDashboard.facts(), window, cx);
        self.privacy_read_again(cx);
    }

    /// `panel` has the focus. When the dashboard gets it, however it was
    /// opened, what it says is read again.
    pub(super) fn privacy_focused(
        &mut self,
        panel: kyubi_core::layout::PanelId,
        cx: &mut Context<'_, Self>,
    ) {
        let on = self.panel_kind(panel) == super::PanelKind::View(ViewKind::PrivacyDashboard);
        if on && !std::mem::replace(&mut self.privacy.focused, on) {
            self.privacy_read_again(cx);
        }
        self.privacy.focused = on;
    }

    /// Reads what every account's store says, and counts the older photos.
    /// Both change without a word to the window: another device may have been
    /// verified, and more of a room may have been loaded.
    fn privacy_read_again(&mut self, cx: &mut Context<'_, Self>) {
        self.privacy.reread.extend(self.live_accounts());
        self.privacy_changed(cx);
    }

    /// A setting changed, which may be one that says which photos a check
    /// downloads.
    pub(super) fn privacy_settings_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.privacy.recount = true;
        self.privacy_changed(cx);
    }

    /// Says that the dashboard changed by an action.
    fn privacy_acted(&mut self, cx: &mut Context<'_, Self>) {
        self.data_revision += 1;
        cx.notify();
    }

    /// Something the list rests on changed: it is made again in a while.
    pub(super) fn privacy_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.privacy.stale = true;
        if self.privacy.due.is_some() {
            return;
        }
        self.privacy.due = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _gone = this.update(cx, |ws, cx| {
                ws.privacy.due = None;
                let open = ws.layout.find(ViewKind::PrivacyDashboard.key()).is_some();
                let mut count = std::mem::take(&mut ws.privacy.reread);
                for account in &count {
                    ws.read_exposure(*account, cx);
                }
                if std::mem::take(&mut ws.privacy.recount) {
                    count.extend(ws.live_accounts());
                }
                for account in count.into_iter().filter(|_| open) {
                    ws.count_older_photos(account);
                }
                ws.refresh_privacy(cx);
            });
        }));
    }

    /// Makes the list again whenever an account of any profile recorded
    /// something new to compare.
    fn follow_links(cx: &Context<'_, Self>) -> Option<Task<()>> {
        let mut changed = cx.try_global::<AccountsGlobal>()?.0.links_changed();
        Some(cx.spawn(async move |this, cx| {
            while changed.changed().await.is_ok() {
                if this.update(cx, Self::privacy_changed).is_err() {
                    return;
                }
            }
        }))
    }

    /// The room list of an account changed: the list is made again if the
    /// account is in other rooms than before, or a chat was encrypted.
    pub(super) fn privacy_rooms_changed(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(model) = self.accounts.get(index) else {
            return;
        };
        let now = RoomsSeen::of(model);
        if self.privacy.rooms.get(&index) != Some(&now) {
            self.privacy.rooms.insert(index, now);
            self.privacy.reread.insert(index);
            self.privacy_changed(cx);
        }
    }

    /// An account's own store may say something else now.
    pub(super) fn privacy_account_changed(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        self.privacy.reread.insert(index);
        self.privacy_changed(cx);
    }

    /// The window lost the focus: addresses are hidden (D591).
    pub(super) fn hide_addresses(&mut self, cx: &mut Context<'_, Self>) {
        if !std::mem::take(&mut self.privacy.addresses).is_empty() {
            self.privacy_acted(cx);
        }
    }

    /// `privacy::ToggleAddress`: shows the addresses of one account, or hides
    /// them (D591).
    fn toggle_address(&mut self, account: Option<usize>, cx: &mut Context<'_, Self>) {
        let index = match account {
            Some(account) => account.checked_sub(1),
            None => self.privacy_account(),
        };
        let live = self.live_accounts();
        let Some(index) = index.filter(|index| live.contains(index)) else {
            self.refuse("Refused: no account is selected", cx);
            return;
        };
        let addresses = &mut self.privacy.addresses;
        if !addresses.remove(&index) {
            if !self.privacy.has_address(index) {
                self.refuse("Refused: no address of this account is known", cx);
                return;
            }
            self.privacy.addresses.insert(index);
        }
        self.privacy_acted(cx);
    }

    /// Asks an account's own store for its devices. Sends nothing.
    fn read_exposure(&self, index: usize, cx: &Context<'_, Self>) {
        let Some(model) = self.accounts.get(index).filter(|model| !model.removed) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        let command = Command::Exposure(ExposureCommand::Read { done });
        if model.handle.command(command).is_err() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let Ok(devices) = answer.await else {
                return;
            };
            let _gone = this.update(cx, |ws, cx| {
                if ws.accounts.get(index).is_none_or(|model| model.removed) {
                    return;
                }
                ws.privacy.known.entry(index).or_default().stored = devices;
                ws.privacy.stale = true;
                ws.refresh_privacy(cx);
            });
        })
        .detach();
    }

    /// What the accounts have in common with each other and with those of
    /// other profiles.
    fn privacy_links(&self, own: &[usize], cx: &gpui::App) -> Links {
        #[cfg(test)]
        if let Some(links) = &self.privacy.links {
            return links.clone();
        }
        let accts = own.iter().filter_map(|index| self.accounts.get(*index));
        if let Some(manager) = cx.try_global::<AccountsGlobal>() {
            let accts: Vec<_> = accts.map(|model| model.acct).collect();
            return manager.0.links(self.window_profile(), &accts);
        }
        // Without the registry only the homeservers are known.
        let places: Vec<_> = accts
            .map(|model| Place {
                acct: model.acct,
                server: number(Of::Server, &model.homeserver),
                address: None,
            })
            .collect();
        Linked::default().links(&places, &[])
    }

    /// Makes the list again if something it rests on changed.
    fn refresh_privacy(&mut self, cx: &mut Context<'_, Self>) {
        if !std::mem::take(&mut self.privacy.stale) {
            return;
        }
        let own = self.live_accounts();
        let accts: Vec<String> = own
            .iter()
            .filter_map(|index| self.acct_name(*index))
            .collect();
        let links = self.privacy_links(&own, cx);
        let postures = cx
            .try_global::<SettingsGlobal>()
            .map_or_else(Postures::default, |settings| {
                privacy_settings::read(&settings.0, &accts)
            });
        let devices = self.own_devices(&own);
        let facts = Facts {
            accounts: self.account_facts(&own, &links, &postures),
            elsewhere: links.elsewhere.clone(),
            rooms: links.rooms.clone(),
            devices: devices
                .iter()
                .map(|(at, asked, device)| DeviceFacts {
                    account: *at,
                    this: device.this,
                    name: device.kind,
                    seen: device.seen,
                    asked: *asked,
                    signed: device.signed,
                })
                .collect(),
            settings: postures
                .settings
                .iter()
                .map(|posture| SettingFacts {
                    accounts: posture.at.clone(),
                })
                .collect(),
            passphrase: at_rest::has_passphrase(cx),
        };
        let ids: Vec<u64> = accts.iter().map(|acct| account_number(acct)).collect();
        let listed = audit::audit(&facts);
        let mut rows = Vec::with_capacity(listed.len());
        for listed in &listed {
            let networks = |index| self.privacy.network(index);
            let (key, subject) = key_of(
                &listed.finding,
                &own,
                &links,
                &devices,
                &postures,
                &networks,
            );
            let next = self.privacy.numbers.len() as u64 + 1;
            let number = *self.privacy.numbers.entry(key).or_insert(next);
            let mark = audit::mark(listed, &ids, subject);
            rows.push(Row {
                number,
                accounts: concerned(&listed.finding)
                    .into_iter()
                    .filter_map(|at| own.get(at).copied())
                    .collect(),
                finding: listed.finding.clone(),
                severity: listed.severity,
                dismissed: audit::is_dismissed(&self.privacy.dismissed, mark.as_ref()),
                mark,
            });
        }
        let dismissed: Vec<bool> = rows.iter().map(|row| row.dismissed).collect();
        self.privacy.report = Report {
            high: audit::open_high(&listed, &dismissed),
            unread: links.unread,
            unnamed: links.unnamed,
            unreadable: links.unreadable,
            devices: devices
                .into_iter()
                .filter_map(|(at, _, device)| Some((*own.get(at)?, device)))
                .collect(),
            own,
            rows,
            postures,
        };
        self.privacy_acted(cx);
    }

    /// The devices of the accounts `own`: each with the place of its account
    /// there and the time its list is of. The homeserver's list stands where
    /// there is one, with what the store heard since.
    fn own_devices(&self, own: &[usize]) -> Vec<(usize, u64, OwnDevice)> {
        let mut all = Vec::new();
        for (at, index) in own.iter().enumerate() {
            let Some(known) = self.privacy.known(*index) else {
                continue;
            };
            let (asked, devices) = match &known.listed {
                Some(listed) => (
                    listed.at,
                    renewed(&listed.devices, &listed.stored, &known.stored),
                ),
                None => (0, known.stored.clone()),
            };
            all.extend(devices.into_iter().map(|device| (at, asked, device)));
        }
        all
    }

    /// What the core is told of each account.
    fn account_facts(
        &self,
        own: &[usize],
        links: &Links,
        postures: &Postures,
    ) -> Vec<AccountFacts> {
        own.iter()
            .enumerate()
            .map(|(at, index)| {
                let link = links.accounts.get(at);
                let known = self.privacy.known(*index);
                let pictures = self.media_exposure(*index);
                let count = |of: fn(&MediaExposure) -> usize| {
                    let count = pictures.as_ref().map_or(0, of);
                    u32::try_from(count).unwrap_or(u32::MAX)
                };
                AccountFacts {
                    // An account the registry does not know is like no
                    // other.
                    server: link.map_or(at as u64, |link| link.server),
                    address: link.and_then(|link| link.address),
                    name: link.and_then(|link| link.name),
                    timezone: known.is_some_and(|k| k.time_zone == Some(true)),
                    bound: known
                        .and_then(|k| k.bound.as_ref())
                        .map_or(0, |bound| u32::try_from(bound.len()).unwrap_or(u32::MAX)),
                    plain_chats: self
                        .accounts
                        .get(*index)
                        .map_or(0, |m| u32::try_from(plain_chats(m)).unwrap_or(u32::MAX)),
                    places: count(|pictures| pictures.places),
                    others: count(|pictures| pictures.others),
                    pool: postures.pool.get(at).copied().unwrap_or(false),
                    sighting: self.sighting(*index, postures.expects_vpn.get(at) == Some(&true)),
                }
            })
            .collect()
    }

    /// Whether it is a finding where the account at `index` was seen, by the
    /// core's rule (D982).
    fn sighting(&self, index: usize, expects_vpn: bool) -> Option<Sighting> {
        let kind = self.privacy.network_kind(index)?;
        address_facts::sighting(kind, self.privacy.seen_over_tor(index), expects_vpn)
    }

    /// Whether the account at `index` connects another way than when its
    /// homeserver was asked where it saw it.
    pub(super) fn seen_before_reroute(&self, index: usize) -> bool {
        let then = self.privacy.known(index).and_then(|known| known.route);
        let now = self.accounts.get(index).map(|model| model.policy);
        then.is_some() && then != now
    }

    /// The posture that a finding on a setting is about.
    fn posture(&self, row: &Row) -> Option<&privacy_settings::Posture> {
        match &row.finding {
            Finding::Relaxed { setting, .. } => self.privacy.report.postures.settings.get(*setting),
            _ => None,
        }
    }

    /// The setting that a finding is about, if it is about one.
    fn setting_of(&self, row: &Row) -> Option<&'static SettingMeta> {
        self.posture(row).map(|posture| posture.meta)
    }

    /// A finding in words, for `reader`.
    pub(super) fn privacy_said(&self, row: &Row, reader: Reader) -> Said {
        let report = &self.privacy.report;
        let device = match &row.finding {
            Finding::Device { device, .. } => report.devices.get(*device).map(|(_, d)| d),
            Finding::HomeNetwork { .. } => row
                .accounts
                .first()
                .and_then(|index| self.privacy.known(*index)?.this_device()?.1),
            _ => None,
        };
        let phones = match &row.finding {
            Finding::Bound { .. } => row
                .accounts
                .first()
                .and_then(|index| self.privacy.known(*index)?.bound.as_ref())
                .map_or(0, |bound| bound.iter().filter(|b| b.phone).count()),
            _ => 0,
        };
        let about = About {
            name: &|at| {
                let index = report.own.get(at).copied().unwrap_or(usize::MAX);
                self.account_name(index, reader)
            },
            device: match reader {
                Reader::Eye => device.and_then(|device| device.name.as_deref()),
                Reader::Tree => None,
            },
            device_name: device.map_or(DeviceName::Unnamed, |device| device.kind),
            seen: device
                .and_then(|device| labels::moment(device.seen?))
                .and_then(|at| Some(at.split_once(' ')?.0.to_owned())),
            phones,
            setting: self.setting_of(row).map_or("A setting", |meta| meta.title),
            resettable: self
                .posture(row)
                .map_or(0, |posture| posture.rooms.iter().map(Vec::len).sum()),
        };
        privacy_words::said(&row.finding, &about)
    }

    /// The ways to deal with a finding, the first one first, each with the
    /// words of its button.
    pub(super) fn privacy_ways(&self, row: &Row) -> Vec<(WayArg, &'static str)> {
        let mut ways = self.privacy_repairs(row);
        // What two profiles have in common shows least while only one of the
        // two accounts is connected (D594).
        let apart = match row.finding {
            // And a paused account is not seen at all.
            Finding::RoomsElsewhere { .. } | Finding::HomeNetwork { .. } => true,
            Finding::Common { elsewhere, .. } => elsewhere > 0,
            _ => false,
        };
        if let (true, [index]) = (apart, &row.accounts[..])
            && !self.rests(*index)
            && self.can_pause(*index)
        {
            ways.push((WayArg::Pause, "Pause the account"));
        }
        ways
    }

    /// The ways that repair what a finding is about.
    fn privacy_repairs(&self, row: &Row) -> Vec<(WayArg, &'static str)> {
        match &row.finding {
            Finding::Common {
                what: Shared::Address,
                ..
            } => vec![(WayArg::Connection, "Change the connection")],
            Finding::Device { .. } => vec![(WayArg::Device, "Show the device")],
            Finding::KeyPool { .. } => vec![(WayArg::Setting, "Open the setting")],
            Finding::NoPassphrase => vec![(WayArg::Setting, "Security settings")],
            Finding::TimeZone { .. } => vec![(WayArg::TimeZone, "Remove the time zone")],
            Finding::HomeNetwork { marked: true, .. } => vec![
                (WayArg::Connection, "Change the connection"),
                (WayArg::HomeNetwork, "Not my home network"),
            ],
            Finding::HomeNetwork { marked: false, .. } => vec![
                (WayArg::Connection, "Change the connection"),
                (WayArg::HomeNetwork, "It is my home network"),
                (WayArg::Setting, "Open the setting"),
            ],
            Finding::PlainChats { .. } => vec![(WayArg::DirectChats, "Show direct chats")],
            Finding::Pictures { .. } => vec![(WayArg::Pictures, "Show the newest")],
            Finding::Relaxed { accounts, .. } => {
                let mut ways = Vec::new();
                if !accounts.is_empty() {
                    ways.push((WayArg::Restore, "Restore the default"));
                }
                ways.push((WayArg::Setting, "Open the setting"));
                // Never the first, which `enter` does: once the default is
                // back, a second press must not take the rooms' values out.
                let posture = self.posture(row);
                if posture.is_some_and(|p| p.rooms.iter().any(|rooms| !rooms.is_empty())) {
                    ways.push((WayArg::Rooms, "Reset the rooms"));
                }
                ways
            }
            Finding::Common { .. }
            | Finding::SharedRooms { .. }
            | Finding::RoomsElsewhere { .. }
            | Finding::Bound { .. } => Vec::new(),
        }
    }

    /// Selects the line one `step` away.
    fn move_privacy_selection(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let lines = self.privacy.lines();
        let at = self
            .privacy
            .selected
            .and_then(|line| lines.iter().position(|l| *l == line));
        let to = move_in(at, lines.len(), step);
        self.privacy.selected = to.and_then(|at| lines.get(at).copied());
        self.privacy_acted(cx);
    }

    /// `privacy::Select`.
    fn select_privacy_line(
        &mut self,
        account: Option<usize>,
        finding: Option<u64>,
        cx: &mut Context<'_, Self>,
    ) {
        let line = match (finding, account) {
            (Some(finding), _) => Some(Line::Finding(finding)),
            (None, Some(account)) => account.checked_sub(1).map(Line::Account),
            (None, None) => None,
        };
        if let Some(line) = line.filter(|line| self.privacy.lines().contains(line)) {
            self.privacy.selected = Some(line);
        } else {
            // A button selects its line and then acts on the selection: it
            // must not act on the line selected before.
            self.privacy.selected = None;
            self.status = Some(StatusLine::refused(LEFT));
        }
        self.privacy_acted(cx);
    }

    /// The finding an action names, or the selected one.
    fn privacy_row(&self, number: Option<u64>) -> Option<&Row> {
        let number = number.or(match self.privacy.selected() {
            Some(Line::Finding(number)) => Some(number),
            _ => None,
        })?;
        self.privacy.row(number)
    }

    /// Whether a finding is selected.
    pub(super) fn privacy_can_act(&self) -> bool {
        self.privacy_row(None).is_some()
    }

    /// The account of the selected line, or an only account.
    pub(super) fn privacy_account(&self) -> Option<usize> {
        match self.privacy.selected() {
            Some(Line::Account(account)) => Some(account),
            Some(Line::Finding(number)) => self.privacy.row(number)?.accounts.first().copied(),
            None => match self.live_accounts().as_slice() {
                [only] => Some(*only),
                _ => None,
            },
        }
    }

    /// The one account of the selected line, for what is not to happen to one
    /// of several.
    pub(super) fn privacy_only_account(&self) -> Option<usize> {
        if let Some(Line::Finding(number)) = self.privacy.selected() {
            let [only] = self.privacy.row(number)?.accounts[..] else {
                return None;
            };
            return Some(only);
        }
        self.privacy_account()
    }

    /// `privacy::ShowAccount`.
    fn show_privacy_account(&mut self, account: Option<usize>, cx: &mut Context<'_, Self>) {
        let index = account.map(|account| account.checked_sub(1).unwrap_or(usize::MAX));
        if index.is_some_and(|index| !self.live_accounts().contains(&index)) {
            self.refuse("Refused: no such account", cx);
            return;
        }
        self.privacy.account = index;
        self.privacy_acted(cx);
    }

    /// Turns the filter by severity `by` places on.
    fn turn_privacy_filter(&mut self, by: usize, cx: &mut Context<'_, Self>) {
        let now = self.privacy.severity;
        let at = FILTERS.iter().position(|(severity, _)| *severity == now);
        let next = (at.unwrap_or(0) + by) % FILTERS.len();
        self.privacy.severity = FILTERS.get(next).and_then(|(severity, _)| *severity);
        self.privacy_acted(cx);
    }

    /// `privacy::Check`: asks one account's homeserver (D591).
    fn check_privacy(&mut self, account: Option<usize>, cx: &mut Context<'_, Self>) {
        let index = match account {
            Some(account) => account.checked_sub(1),
            None => self.privacy_account(),
        };
        let live = self.live_accounts();
        let Some(index) = index.filter(|index| live.contains(index)) else {
            self.refuse("Refused: no account is selected", cx);
            return;
        };
        if self
            .privacy
            .known(index)
            .is_some_and(|k| k.asking != Asking::No)
        {
            self.refuse("Refused: this account is being checked", cx);
            return;
        }
        match self.ask_homeserver(index, cx) {
            Some(check) => check.detach(),
            None => self.refuse("Refused: this account is not connected", cx),
        }
    }

    /// Asks the homeserver of the account at `index`; none where the account
    /// is not connected. The task ends once the answer is in the list.
    fn ask_homeserver(&mut self, index: usize, cx: &mut Context<'_, Self>) -> Option<Task<()>> {
        let model = self.accounts.get(index)?;
        if model.removed || model.state != AccountState::Syncing {
            return None;
        }
        let (done, answer) = oneshot::channel();
        let command = Command::Exposure(ExposureCommand::Check { done });
        model.handle.command(command).ok()?;
        let route = model.policy;
        let known = self.privacy.known.entry(index).or_default();
        known.asking = Asking::Asks;
        known.cleared = false;
        self.privacy_acted(cx);
        Some(cx.spawn(async move |this, cx| {
            let answer = answer.await.ok();
            // What the store had is taken at once, so that a newer reading of
            // it, made while the address is looked up, stands.
            if let Some(answer) = answer.as_ref().filter(|answer| answer.devices.is_some()) {
                let _gone = this.update(cx, |ws, _| {
                    if let Some(known) = ws.privacy.known.get_mut(&index) {
                        known.stored.clone_from(&answer.stored);
                    }
                });
            }
            // The tables take a moment to unpack, so the address is looked
            // up before the answer is taken: the two are never apart.
            let address = answer.as_ref().and_then(|answer| {
                let mut devices = answer.devices.iter().flatten();
                devices.find(|device| device.this)?.address.clone()
            });
            let looked = cx.background_executor().spawn(async move {
                let found = networks::origins(&[address?.as_str()]);
                found.into_iter().next().flatten()
            });
            let sighted = (looked.await, route);
            let _gone = this.update(cx, |ws, cx| {
                ws.homeserver_answered(index, answer, sighted, cx);
            });
        }))
    }

    /// Takes a homeserver's answer, with what the tables say of the address in
    /// it and how the account connected when it was asked. What the answer
    /// left out stays as it was.
    fn homeserver_answered(
        &mut self,
        index: usize,
        answer: Option<Checked>,
        (origin, route): (Option<NetworkOrigin>, NetworkPolicy),
        cx: &mut Context<'_, Self>,
    ) {
        if self.accounts.get(index).is_none_or(|model| model.removed) {
            return;
        }
        let known = self.privacy.known.entry(index).or_default();
        known.asking = Asking::No;
        known.partial = true;
        let mut seen = false;
        if let Some(answer) = answer {
            known.partial =
                answer.devices.is_none() || answer.time_zone.is_none() || answer.bound.is_none();
            if let Some(devices) = answer.devices {
                seen = true;
                known.origin = origin;
                known.route = Some(route);
                known.listed = Some(Listed {
                    at: answer.at,
                    devices,
                    stored: answer.stored,
                });
            }
            if !known.cleared {
                known.time_zone = answer.time_zone.or(known.time_zone);
            }
            known.bound = answer.bound.or(known.bound.take());
        }
        if known.partial {
            self.status = Some(StatusLine::failed(
                "The homeserver did not answer everything the dashboard asked",
            ));
        }
        self.privacy.stale = true;
        self.refresh_privacy(cx);
        if seen {
            self.end_dismissals(index, cx);
        }
        self.privacy_acted(cx);
    }

    /// The homeserver of the account at `index` has said where it saw the
    /// account: a dismissal of a sighting that is over ends, so that the
    /// same network is a finding again when it is seen the next time (D982).
    fn end_dismissals(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let Some(acct) = self.acct_name(index) else {
            return;
        };
        let checked = [account_number(&acct)];
        let privacy = &mut self.privacy;
        let rows = privacy.report.rows.iter();
        let now: Vec<Mark> = rows.filter_map(|row| row.mark.clone()).collect();
        let before = privacy.dismissed.len();
        privacy
            .dismissed
            .retain(|held| !audit::is_over(held, &now, &checked));
        if privacy.dismissed.len() != before {
            self.open_state_changed(cx);
        }
    }

    /// `privacy::MarkHomeNetwork`: marks the network that the account at
    /// `index` was seen from as the user's home network, or takes the mark
    /// off (D982). With `home` it does only that one: a button says which it
    /// does, and a check may have changed the network since it was drawn.
    fn mark_home_network(
        &mut self,
        index: Option<usize>,
        home: Option<bool>,
        cx: &mut Context<'_, Self>,
    ) {
        let live = self.live_accounts();
        let Some(index) = index.filter(|index| live.contains(index)) else {
            self.refuse("Refused: no account is selected", cx);
            return;
        };
        let Some(network) = self.privacy.network(index) else {
            let said = match self.privacy.known(index).and_then(Known::this_device) {
                None => "Refused: check the account first",
                Some(_) => "Refused: it is not known which network the account was seen from",
            };
            self.refuse(said, cx);
            return;
        };
        let homes = &mut self.privacy.homes.0;
        let marked = homes.numbers().contains(&network);
        if home == Some(marked) {
            let said = if marked {
                "Refused: the network is marked as your home network already"
            } else {
                "Refused: the network is not marked as your home network"
            };
            self.refuse(said, cx);
            return;
        }
        let said = if homes.unmark(network) {
            "The network is no longer marked as your home network"
        } else {
            match homes.mark(network) {
                Marking::Marked | Marking::Already => {
                    "Marked: you are warned when an account is seen from there"
                }
                Marking::Full => {
                    self.refuse(
                        "Refused: too many networks are marked as home. Take a mark off first.",
                        cx,
                    );
                    return;
                }
            }
        };
        self.status = Some(said.into());
        self.privacy.stale = true;
        self.refresh_privacy(cx);
        self.open_state_changed(cx);
        self.privacy_acted(cx);
    }

    /// `privacy::CheckAll`: the connected accounts of the profile are asked
    /// one after another, each once the one before is done and its own gap
    /// is over, by the core's `fan_out_schedule` from a fresh seed for each
    /// (D11, D591). An account no seed can be drawn for is not asked.
    fn check_all_privacy(&mut self, cx: &mut Context<'_, Self>) {
        if self.privacy.taking_turns {
            self.refuse("Refused: the accounts are being checked", cx);
            return;
        }
        let mut draws = Vec::new();
        let mut waiting: Vec<(u128, usize)> = Vec::new();
        for index in self.live_accounts() {
            let Some(model) = self.accounts.get(index) else {
                continue;
            };
            let idle = self
                .privacy
                .known(index)
                .is_none_or(|k| k.asking == Asking::No);
            if model.state != AccountState::Syncing || !idle {
                continue;
            }
            let raw = model.acct.as_u128();
            let Ok(seed) = kyubi_matrix::storage::keys::random_seed() else {
                self.status = Some(StatusLine::failed(
                    "No randomness to space the accounts' checks: some are not checked",
                ));
                continue;
            };
            draws.push(Draw {
                account: kyubi_core::key_pool::AcctId::new(raw),
                seed,
            });
            waiting.push((raw, index));
        }
        if waiting.is_empty() {
            self.refuse("Refused: no account is connected", cx);
            return;
        }
        let bounds = GapBounds {
            min: FAN_OUT_MIN_GAP_MS,
            max: FAN_OUT_MAX_GAP_MS,
        };
        let turns: Vec<(u32, usize)> = fan_out_schedule(&draws, bounds)
            .into_iter()
            .filter_map(|step| {
                let raw = step.account.raw();
                let (_, index) = waiting.iter().find(|(of, _)| *of == raw)?;
                Some((step.wait, *index))
            })
            .collect();
        for (_, index) in &turns {
            self.privacy.known.entry(*index).or_default().asking = Asking::Waits;
        }
        self.privacy.taking_turns = true;
        cx.spawn(async move |this, cx| {
            for (at, (wait, index)) in turns.into_iter().enumerate() {
                // Nobody waits before the first.
                if at > 0 {
                    let wait = Duration::from_millis(u64::from(wait));
                    cx.background_executor().timer(wait).await;
                }
                let check = this.update(cx, |ws, cx| {
                    if let Some(known) = ws.privacy.known.get_mut(&index) {
                        known.asking = Asking::No;
                    }
                    ws.ask_homeserver(index, cx)
                });
                match check {
                    Ok(Some(check)) => check.await,
                    // It lost its connection while it waited.
                    Ok(None) => {}
                    Err(_gone) => return,
                }
            }
            let _gone = this.update(cx, |ws, cx| {
                ws.privacy.taking_turns = false;
                ws.privacy_acted(cx);
            });
        })
        .detach();
        self.privacy_acted(cx);
    }

    /// `privacy::Dismiss`: dismisses a finding, or brings it back (D593).
    fn dismiss_privacy(&mut self, number: Option<u64>, cx: &mut Context<'_, Self>) {
        let Some(row) = self.privacy_row(number) else {
            self.refuse("Refused: no finding is selected", cx);
            return;
        };
        let (number, dismissed) = (row.number, row.dismissed);
        let Some(mark) = row.mark.clone() else {
            self.refuse("Refused: this finding can't be dismissed", cx);
            return;
        };
        let lines = self.privacy.lines();
        let privacy = &mut self.privacy;
        if dismissed {
            privacy.dismissed.retain(|held| !audit::covers(held, &mark));
        } else {
            // What it covers itself is said once.
            privacy.dismissed.retain(|held| !audit::covers(&mark, held));
            privacy.dismissed.push(mark);
        }
        privacy.stale = true;
        self.refresh_privacy(cx);
        // The selection goes to the line that takes its place.
        if self.privacy.selected == Some(Line::Finding(number)) && self.privacy.selected().is_none()
        {
            let at = lines.iter().position(|l| *l == Line::Finding(number));
            let now = self.privacy.lines();
            self.privacy.selected = at
                .and_then(|at| now.get(at).or(now.last()))
                .copied()
                .filter(|line| matches!(line, Line::Finding(_)));
        }
        self.status = Some(
            if dismissed {
                "The finding is back"
            } else {
                "Dismissed until it gets worse"
            }
            .into(),
        );
        self.open_state_changed(cx);
        self.privacy_acted(cx);
    }

    /// `privacy::Fix`: one way to deal with a finding, or what its first
    /// button does.
    fn fix_privacy(
        &mut self,
        number: Option<u64>,
        way: Option<WayArg>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if number.is_none()
            && let Some(Line::Account(index)) = self.privacy.selected()
        {
            self.open_account(index, window, cx);
            return;
        }
        let Some(row) = self.privacy_row(number) else {
            self.refuse("Refused: no finding is selected", cx);
            return;
        };
        let ways = self.privacy_ways(row);
        let way = match way {
            Some(way) => ways.iter().find(|(w, _)| *w == way),
            None => ways.first(),
        };
        let Some((way, _)) = way.copied() else {
            self.refuse("Refused: Kyubi can't change that for you", cx);
            return;
        };
        let key = match row.finding {
            // These are findings of their own.
            Finding::KeyPool { .. } => Some(privacy_settings::POOL),
            Finding::NoPassphrase => Some(privacy_settings::KEY_STORAGE),
            Finding::HomeNetwork { .. } => Some(privacy_settings::EXPECTS_VPN),
            _ => self.setting_of(row).map(|meta| meta.key),
        };
        let first = row.accounts.first().copied();
        let device = match row.finding {
            Finding::Device { device, .. } => self.privacy.report.devices.get(device),
            _ => None,
        };
        let device = device.map(|(_, device)| device.key);
        match way {
            WayArg::Restore => self.restore_default(key, window, cx),
            WayArg::Rooms => self.reset_rooms(key, cx),
            WayArg::Setting => {
                if let Some(key) = key {
                    self.open_exposed_setting(key, first, window, cx);
                }
            }
            WayArg::TimeZone => self.clear_time_zone(first, cx),
            WayArg::HomeNetwork => {
                let marked = matches!(row.finding, Finding::HomeNetwork { marked: true, .. });
                self.mark_home_network(first, Some(!marked), cx);
            }
            WayArg::Device => {
                if let Some(number) = device {
                    self.open_device(first.map(|index| index + 1), number, window, cx);
                }
            }
            WayArg::Connection => {
                self.open_connection(first.map(|index| index + 1), window, cx);
            }
            WayArg::Pause => self.pause_meant(first.map(|index| index + 1), cx),
            WayArg::Pictures => {
                // The one that the title warns of.
                let places = matches!(row.finding, Finding::Pictures { places: 1.., .. });
                self.show_newest_exposed(first, places, window, cx);
            }
            WayArg::DirectChats => {
                if let Some(index) = first {
                    self.browse_account(index, cx);
                    self.show_navigator(window, cx);
                    self.show_direct(cx);
                }
            }
        }
    }

    /// Opens the account manager with the account at `index` selected.
    fn open_account(&mut self, index: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_account_manager(window, cx);
        self.select_in_manager(self.layout.focused_panel().raw(), index);
        cx.notify();
    }

    /// Opens the window's settings at `key`: on the tab of the account at
    /// `index` where the setting may be one of an account's, else on a tab
    /// that accounts share.
    fn open_exposed_setting(
        &mut self,
        key: &str,
        index: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let narrow = cx.try_global::<SettingsGlobal>().is_some_and(|settings| {
            let meta = settings.0.registry().get(key);
            meta.is_some_and(|meta| {
                !matches!(
                    meta.max_scope,
                    kyubi_settings::Scope::Application | kyubi_settings::Scope::Profile
                )
            })
        });
        let opened = match index.filter(|_| narrow) {
            Some(index) => self.open_account_settings(Some(index + 1), window, cx),
            None => self.open_shared_settings(window, cx),
        };
        if !opened {
            return;
        }
        // An editor open already lists only what its search found (B500).
        for action in [
            EditorAction::ClearSearch,
            EditorAction::Select(key.to_owned()),
        ] {
            self.editor_action(action, window, cx);
        }
    }

    /// Puts the default of a setting back for the profile's accounts (D592).
    fn restore_default(
        &mut self,
        key: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(key) = key.filter(|_| cx.has_global::<SettingsGlobal>()) else {
            self.refuse("Refused: settings are not loaded", cx);
            return;
        };
        let live = self.live_accounts();
        let accts: Vec<String> = live.iter().filter_map(|i| self.acct_name(*i)).collect();
        let profile = self.window_profile().to_owned();
        let restore =
            |settings: &mut Settings| privacy_settings::restore(settings, &profile, &accts, key);
        let done = cx.update_global::<SettingsGlobal, _>(|g, _| restore(&mut g.0));
        self.settings_written(window, cx);
        self.status = Some(match done {
            Ok(None) => "The default is back".into(),
            Ok(Some(holder)) => {
                StatusLine::failed(format!("The setting is still less safe: held by {holder}"))
            }
            Err(e) => StatusLine::failed(format!("The default was not restored: {e}")),
        });
        self.privacy.stale = true;
        self.refresh_privacy(cx);
        self.privacy_acted(cx);
    }

    /// Takes a setting out of the rooms and spaces that set a less safe
    /// value of their own (D592).
    fn reset_rooms(&mut self, key: Option<&'static str>, cx: &mut Context<'_, Self>) {
        let report = &self.privacy.report;
        let posture = report
            .postures
            .settings
            .iter()
            .find(|posture| Some(posture.meta.key) == key);
        let (Some(key), Some(posture)) = (key, posture) else {
            self.refuse(LEFT, cx);
            return;
        };
        if self.privacy.restoring {
            self.refuse("Refused: the rooms are being reset", cx);
            return;
        }
        let asks: Vec<(usize, Vec<OwnPlace>)> = report
            .own
            .iter()
            .copied()
            .zip(posture.rooms.iter().cloned())
            .filter(|(_, rooms)| !rooms.is_empty())
            .collect();
        let of: usize = asks.iter().map(|(_, rooms)| rooms.len()).sum();
        let mut answers = Vec::new();
        for (index, rooms) in asks {
            let (done, answer) = oneshot::channel();
            let key = key.to_owned();
            if let Some(model) = self.accounts.get(index) {
                // An account that has stopped drops the sender, and its rooms
                // count as not reset.
                let command = Command::RestoreRoomSetting { key, rooms, done };
                let _stopped = model.handle.command(command);
            }
            answers.push(answer);
        }
        self.privacy.restoring = true;
        cx.spawn(async move |this, cx| {
            let mut reset = 0;
            for answer in answers {
                reset += answer.await.unwrap_or(0);
            }
            let _gone = this.update(cx, |ws, cx| {
                ws.privacy.restoring = false;
                let rooms = counted(reset, "room follows", "rooms follow");
                ws.status = Some(if reset == of {
                    format!("{rooms} the account's setting again").into()
                } else {
                    StatusLine::failed(format!("Only {reset} of {of} rooms could be reset"))
                });
                ws.privacy.stale = true;
                ws.refresh_privacy(cx);
                ws.privacy_acted(cx);
            });
        })
        .detach();
        self.privacy_acted(cx);
    }

    /// Takes the time zone off the profile of the account at `index`.
    fn clear_time_zone(&mut self, index: Option<usize>, cx: &mut Context<'_, Self>) {
        let asked = index.and_then(|index| {
            let model = self.accounts.get(index)?;
            let (done, answer) = oneshot::channel();
            let command = Command::Exposure(ExposureCommand::ClearTimeZone { done });
            let connected = model.state == AccountState::Syncing;
            (connected && model.handle.command(command).is_ok()).then_some((index, answer))
        });
        let Some((index, answer)) = asked else {
            self.refuse("Refused: this account is not connected", cx);
            return;
        };
        self.status = Some("Removing the time zone…".into());
        self.privacy_acted(cx);
        cx.spawn(async move |this, cx| {
            let cleared = answer.await.unwrap_or(false);
            let _gone = this.update(cx, |ws, cx| {
                ws.status = Some(if cleared {
                    "The profile no longer gives a time zone".into()
                } else {
                    StatusLine::failed("The homeserver did not remove the time zone")
                });
                if cleared && let Some(known) = ws.privacy.known.get_mut(&index) {
                    known.time_zone = Some(false);
                    known.cleared = true;
                    ws.privacy.stale = true;
                    ws.refresh_privacy(cx);
                }
                ws.privacy_acted(cx);
            });
        })
        .detach();
    }

    /// The account called `acct` left the profile: no dismissal names it.
    pub(super) fn drop_dismissed_account(&mut self, acct: &str, cx: &mut Context<'_, Self>) {
        let gone = account_number(acct);
        if self.privacy.drop_dismissals(&|id| id == gone) {
            self.open_state_changed(cx);
        }
    }
}

/// How many direct chats an account has joined that are not encrypted.
fn plain_chats(model: &crate::accounts::AccountModel) -> usize {
    let rooms = model.rooms.iter();
    rooms
        .filter(|room| {
            room.direct && !room.encrypted && !room.space && room.membership == Membership::Joined
        })
        .count()
}

/// The accounts a finding concerns, by their places among the profile's.
fn concerned(finding: &Finding) -> Vec<usize> {
    match finding {
        Finding::Common { accounts, .. }
        | Finding::SharedRooms { accounts, .. }
        | Finding::KeyPool { accounts } => accounts.clone(),
        Finding::RoomsElsewhere { account, .. }
        | Finding::Device { account, .. }
        | Finding::TimeZone { account }
        | Finding::Bound { account, .. }
        | Finding::PlainChats { account, .. }
        | Finding::Pictures { account, .. }
        | Finding::HomeNetwork { account, .. } => vec![*account],
        Finding::Relaxed {
            accounts,
            room_accounts,
            ..
        } => {
            let mut all = accounts.clone();
            all.extend(room_accounts.iter().filter(|a| !accounts.contains(a)));
            all.sort_unstable();
            all
        }
        Finding::NoPassphrase => Vec::new(),
    }
}

/// What tells a finding from the others, and the number of what it is about,
/// which a dismissal holds beside its accounts (D593).
fn key_of(
    finding: &Finding,
    own: &[usize],
    links: &Links,
    devices: &[(usize, u64, OwnDevice)],
    postures: &Postures,
    networks: &dyn Fn(usize) -> Option<u32>,
) -> (Key, u64) {
    let index = |at: &usize| own.get(*at).copied().unwrap_or(usize::MAX);
    match finding {
        Finding::Common { what, accounts, .. } => {
            let link = accounts.first().and_then(|at| links.accounts.get(*at));
            let shared = |of: fn(&kyubi_matrix::account::linked::LinkFacts) -> Option<u64>| {
                link.and_then(of).unwrap_or(0)
            };
            match what {
                Shared::Address => {
                    let of = shared(|link| link.address);
                    (Key::Address(of), of)
                }
                Shared::Name => {
                    let of = shared(|link| link.name);
                    (Key::Name(of), of)
                }
                Shared::Server => {
                    let of = shared(|link| Some(link.server));
                    (Key::Server(of), of)
                }
            }
        }
        Finding::SharedRooms { .. } => (Key::SharedRooms, 0),
        Finding::RoomsElsewhere { account, .. } => (Key::RoomsElsewhere(index(account)), 0),
        Finding::KeyPool { .. } => (Key::Pool, 0),
        Finding::Device {
            device, account, ..
        } => {
            let device = devices.get(*device).map(|(_, _, device)| device);
            let (key, named) = device.map_or((0, 0), |device| (device.key, device.named));
            (Key::Device(index(account), key), named)
        }
        Finding::TimeZone { account } => (Key::TimeZone(index(account)), 0),
        Finding::Bound { account, .. } => (Key::Bound(index(account)), 0),
        Finding::PlainChats { account, .. } => (Key::PlainChats(index(account)), 0),
        Finding::Pictures { account, .. } => (Key::Pictures(index(account)), 0),
        Finding::HomeNetwork { account, .. } => {
            let index = index(account);
            let network = networks(index).unwrap_or(0).to_string();
            (Key::HomeNetwork(index), number(Of::Network, &network))
        }
        Finding::Relaxed { setting, .. } => {
            let key = postures.settings.get(*setting);
            let key = key.map_or("", |posture| posture.meta.key);
            (Key::Setting(key), number(Of::Setting, key))
        }
        Finding::NoPassphrase => (Key::Passphrase, 0),
    }
}

/// What a finding is called in a snapshot.
pub(super) const fn kind_name(finding: &Finding) -> &'static str {
    match finding {
        Finding::Common { what, .. } => match what {
            Shared::Address => "address",
            Shared::Name => "name",
            Shared::Server => "server",
        },
        Finding::SharedRooms { .. } => "shared_rooms",
        Finding::RoomsElsewhere { .. } => "rooms_elsewhere",
        Finding::KeyPool { .. } => "key_pool",
        Finding::Device { .. } => "device",
        Finding::TimeZone { .. } => "time_zone",
        Finding::Bound { .. } => "bound",
        Finding::PlainChats { .. } => "plain_chats",
        Finding::Pictures { .. } => "pictures",
        Finding::HomeNetwork { .. } => "home_network",
        Finding::Relaxed { .. } => "setting",
        Finding::NoPassphrase => "passphrase",
    }
}

/// The view model of the privacy dashboard: what it counts and which
/// buttons it has, and no name, address or identifier.
#[derive(Debug)]
pub struct PrivacySnap {
    /// `all`, `high`, `medium` or `info`.
    pub severity: &'static str,
    /// The only account listed, from 1.
    pub account: Option<usize>,
    /// Whether the addresses of every listed account are drawn.
    pub shows_addresses: bool,
    /// Whether the dismissed findings are listed.
    pub shows_dismissed: bool,
    /// How many findings are dismissed.
    pub dismissed: usize,
    /// How many High findings are open, which the window bar says.
    pub high: usize,
    /// The accounts of the table.
    pub accounts: Vec<PrivacyAccountSnap>,
    /// The findings listed.
    pub findings: Vec<PrivacyFindingSnap>,
    /// The selected finding's number, or none.
    pub selected: Option<u64>,
}

/// One account of the dashboard's table.
#[derive(Debug)]
pub struct PrivacyAccountSnap {
    /// Its position, from 1.
    pub account: usize,
    /// How it reaches its homeserver.
    pub route: &'static str,
    /// `never`, `waiting`, `asking`, `part` or `done`.
    pub checked: &'static str,
    /// Whether its addresses are drawn.
    pub shows_address: bool,
    /// The word for the network it was seen from; none before a check and
    /// where the homeserver gave no address.
    pub network: Option<&'static str>,
    /// Whether its line is selected.
    pub selected: bool,
    /// How many of its older photos a check would download, or has yet to;
    /// none before they were counted and where they could not be.
    pub older_photos: Option<usize>,
    /// Whether that check runs.
    pub checks_photos: bool,
}

/// One finding of the dashboard.
#[derive(Debug)]
pub struct PrivacyFindingSnap {
    /// Its number.
    pub number: u64,
    /// What it is.
    pub kind: &'static str,
    /// `High`, `Medium` or `Info`.
    pub severity: &'static str,
    /// The accounts it concerns, from 1.
    pub accounts: Vec<usize>,
    /// What it says, with neutral names.
    pub title: String,
    /// Whether it is dismissed.
    pub dismissed: bool,
    /// What its buttons say.
    pub ways: Vec<&'static str>,
}

/// How an account reaches its homeserver, in words.
pub(super) const fn route_name(policy: NetworkPolicy) -> &'static str {
    match policy {
        NetworkPolicy::Direct => "Direct",
        NetworkPolicy::Proxy => "Proxy",
        NetworkPolicy::Tor => "Tor",
        NetworkPolicy::TorExternal => "Your own Tor",
    }
}

impl Workspace {
    /// The dashboard's view model.
    pub(super) fn privacy_snap(&self) -> PrivacySnap {
        let privacy = &self.privacy;
        let selected = privacy.selected();
        PrivacySnap {
            severity: match privacy.severity {
                None => "all",
                Some(Severity::High) => "high",
                Some(Severity::Medium) => "medium",
                Some(Severity::Info) => "info",
            },
            account: privacy.account.map(|account| account + 1),
            shows_addresses: privacy.shows_addresses(),
            shows_dismissed: privacy.shows_dismissed,
            dismissed: privacy.dismissals(),
            high: privacy.report.high,
            accounts: privacy
                .accounts()
                .filter_map(|index| {
                    let known = privacy.known(index);
                    let older = self.older_photos(index);
                    Some(PrivacyAccountSnap {
                        account: index + 1,
                        route: route_name(self.accounts.get(index)?.policy),
                        checked: match known.map_or(Asking::No, |known| known.asking) {
                            Asking::Waits => "waiting",
                            Asking::Asks => "asking",
                            Asking::No => match known {
                                Some(known) if known.partial => "part",
                                Some(known) if known.listed.is_some() => "done",
                                _ => "never",
                            },
                        },
                        shows_address: privacy.shows_address(index),
                        network: privacy.network_kind(index).map(privacy_words::network_name),
                        selected: selected == Some(Line::Account(index)),
                        older_photos: older.and_then(|older| {
                            if older.running {
                                Some(older.left)
                            } else {
                                older.missing
                            }
                        }),
                        checks_photos: older.is_some_and(|older| older.running),
                    })
                })
                .collect(),
            findings: privacy
                .shown()
                .map(|row| PrivacyFindingSnap {
                    number: row.number,
                    kind: kind_name(&row.finding),
                    severity: privacy_words::severity_name(row.severity),
                    accounts: row.accounts.iter().map(|account| account + 1).collect(),
                    title: self.privacy_said(row, Reader::Tree).title,
                    dismissed: row.dismissed,
                    ways: self
                        .privacy_ways(row)
                        .iter()
                        .map(|(_, said)| *said)
                        .collect(),
                })
                .collect(),
            selected: match selected {
                Some(Line::Finding(number)) => Some(number),
                _ => None,
            },
        }
    }
}
