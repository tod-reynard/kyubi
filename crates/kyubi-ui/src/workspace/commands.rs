// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the workspace tells the command palette when it opens (D165;
//! [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#command-palette)):
//! which accounts, spaces, docks, tabs and reactions there are to offer
//! now. With it are the two steps that make a command's effect visible:
//! showing the navigator that an account or a space is chosen in, and
//! saving the theme mode the palette offers.

use gpui::{Action, App, BorrowAppContext as _, Context, Window};
use kyubi_core::appearance::ZoomStep;
use kyubi_core::layout::{
    Axis, Layout, NodeId, NodeView, Region, SidebarAnswer, SidebarEdit, Visibility,
};
use kyubi_core::replied::ReplyBell;
use kyubi_core::vpn_exits::FetchLists;
use kyubi_matrix::account::actor::Tab;
use kyubi_matrix::account::rows::RowThread;
use kyubi_matrix::storage::exits::ExitSource;
use kyubi_settings::Setting as _;
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::AppearanceFrom;
use kyubi_settings::write::{Edit as SettingsEdit, Target};

use super::changes::actions::ToggleFold;
use super::completion;
use super::drawings::actions::ToggleDrawing;
use super::rails::OnRail;
use super::rich_rows::actions::{OpenLink, ToggleDetails, ToggleSpoilers};
use super::several_messages::MessageAct;
use super::status::StatusLine;
use super::switcher::Places;
use super::zoom::held_by;
use super::{PanelKind, Workspace};
use crate::accounts::Text;
use crate::actions::{self, RegionArg, Towards, appearance};
use crate::logs::FilterReloadGlobal;
use crate::palette::{Listing, Offer};
use crate::settings::SettingsGlobal;
use crate::stage::{ProfileRow, ProfileState};
use crate::theme::Wanted;
use crate::theme::library::{self, KYUBI};
use crate::views::ViewKind;

/// The setting [`Workspace::set_theme_mode`] writes.
const MODE_KEY: &str = "appearance.colours.mode";
/// The setting [`Workspace::select_theme`] writes.
const THEME_KEY: &str = "appearance.colours.theme";
/// The settings that hold the user's own colours.
const CUSTOM_KEYS: [&str; 4] = [
    "appearance.custom.light",
    "appearance.custom.dark",
    "appearance.custom.light_high_contrast",
    "appearance.custom.dark_high_contrast",
];
/// The setting [`Workspace::set_contrast`] writes.
const CONTRAST_KEY: &str = "appearance.colours.contrast";

/// The directions a tab or a group is moved in, in the catalogue's order.
const DIRECTIONS: [Towards; 4] = [Towards::Left, Towards::Down, Towards::Up, Towards::Right];

impl Workspace {
    /// `action` was run from the palette, which lists it first from now on
    /// (D334).
    pub(crate) fn ran_from_palette(&mut self, action: &dyn Action) {
        self.recent.ran(action);
    }

    /// What the palette can name now, to open on `listing` with `query`
    /// already typed, if one is given.
    pub(super) fn palette_offer(&self, query: Option<&str>, listing: Listing, cx: &App) -> Offer {
        let accounts = self
            .live_accounts()
            .into_iter()
            .filter_map(|i| Some((i, self.accounts.get(i)?)))
            .map(|(i, a)| (i + 1, Text::new(|reader| a.name(reader).to_owned())))
            .collect();
        let profiles = self.listed_profiles(cx);
        let profiles = profiles
            .into_iter()
            .filter(|row| row.state != ProfileState::Shown)
            .map(|row| (row.name, row.title))
            .collect();
        let panel = self.layout.focused_panel();
        // The account `verification::Open` finds without being told.
        let known = self
            .panel_account(panel)
            .or_else(|| self.manager_selection(panel.raw()));
        let spaces = self
            .accounts
            .get(self.nav.account)
            .into_iter()
            .flat_map(|a| a.strip.iter())
            .zip(1..)
            .filter(|(space, _)| self.nav.tab != Tab::Space(space.space))
            .map(|(space, nth)| (nth, space.name.clone()))
            .collect();
        let docks = [
            actions::Side::Left,
            actions::Side::Right,
            actions::Side::Bottom,
        ]
        .into_iter()
        .filter(|side| self.layout.root(Self::dock(*side)).is_some())
        .collect();
        let tabs = match self.layout.node(self.layout.focus()) {
            Some(NodeView::TabGroup { panels, active, .. }) => panels
                .iter()
                .enumerate()
                .filter(|(at, _)| *at != active)
                .map(|(at, panel)| {
                    let title = Text::new(|reader| self.title_for(reader, *panel));
                    (at + 1, title)
                })
                .collect(),
            _ => Vec::new(),
        };
        let row = self.focused_message().map(|(_, row)| row);
        let browsing = self.browses_an_account();
        let (mutable, muted) = self.quiet_offer();
        Offer {
            query: query.map(str::to_owned),
            tokens: self.tokens.clone(),
            listing,
            recent: self.recent.clone(),
            profiles,
            layouts: self.session.layouts.names(),
            themes: self.other_themes(cx),
            replaced: self.session.previous.is_some(),
            places: match listing {
                Listing::Places => self.places(),
                Listing::Forward => self.rooms_to_forward_to(),
                Listing::Actions => Places::default(),
            },
            accounts,
            over_tor: (0..self.accounts.len())
                .filter(|i| self.uses_tor(*i))
                .map(|i| i + 1)
                .collect(),
            with_exit: self.accounts_with_exits(cx),
            pausable: (0..self.accounts.len())
                .filter(|i| self.can_pause(*i))
                .map(|i| i + 1)
                .collect(),
            resting: (0..self.accounts.len())
                .filter(|i| self.rests(*i))
                .map(|i| i + 1)
                .collect(),
            browsed: self.nav.account + 1,
            account_known: known.is_some(),
            spaces,
            outside: self.nav.tab != Tab::Outside,
            direct: browsing && self.nav.tab != Tab::Direct,
            listed: browsing.then(|| self.nav_style()),
            docks,
            status_bar: self.status_bar.clone(),
            groups: self.layout.reading_order(Region::Centre).len(),
            tabs,
            moves: DIRECTIONS.map(|to| self.can_move(to)),
            group_moves: DIRECTIONS.map(|to| self.can_move_group(to)),
            regions: self.regions(|r| SidebarEdit::MovePanel(panel, r)),
            group_regions: self.regions(|r| SidebarEdit::MoveGroup(self.layout.focus(), r)),
            idle: self.idle(cx),
            room: self.room_in_view().is_some(),
            message: row.is_some(),
            mutable,
            everyone_counts: self.everyone_counts(),
            on_space: browsing && matches!(self.nav.tab, Tab::Space(_)),
            pinnable: self.pinnable().is_some(),
            space_steps: match self.nav.tab {
                Tab::Space(space) => self.steps(OnRail::Space(space)),
                Tab::Outside | Tab::Direct => [false; 2],
            },
            account_steps: self.steps(OnRail::Account(self.nav.account)),
            space_selected: self.panel_kind(self.layout.focused_panel())
                == PanelKind::View(ViewKind::Navigator)
                && self.nav_selected().is_some_and(|row| row.space),
            muted,
            muted_accounts: (0..self.accounts.len())
                .filter(|account| self.account_mute_holds(*account))
                .map(|account| account + 1)
                .collect(),
            reactions: row.map_or_else(Vec::new, |row| {
                let shown = row.reactions.iter();
                let names = shown.map(|r| self.reaction_of(panel.raw(), r).name);
                names.map(String::from).collect()
            }),
            buttons: self
                .focused_message()
                .map_or_else(Vec::new, |(at, row)| self.button_names(at, row)),
            quick_reactions: match self.messages_at(panel) {
                Some(at) if row.is_some() => self.quick_offers(at, cx),
                _ => Vec::new(),
            },
            failed_invite: self.focused_timeline().is_some_and(|(_, account, room)| {
                !self.failed_invites_snap(account, room).is_empty()
            }),
            own_settings: [false, true].map(|space| self.settings_room(space).is_some()),
        }
    }

    /// Whether the navigator browses an account, not one just removed.
    pub(super) fn browses_an_account(&self) -> bool {
        let account = self.accounts.get(self.nav.account);
        account.is_some_and(|m| !m.removed)
    }

    /// The regions other than its own that the focused panel or its group
    /// can move to, `ask` being the edit that moves it there.
    fn regions(&self, ask: impl Fn(Region) -> SidebarEdit) -> Vec<RegionArg> {
        let here = self.layout.region_of(self.layout.focus());
        [RegionArg::Right, RegionArg::Bottom, RegionArg::Centre]
            .into_iter()
            .filter(|to| {
                let to = Self::region(*to);
                here != Some(to) && self.allows(ask(to))
            })
            .collect()
    }

    /// Whether the core runs `edit`, which could end the navigator's
    /// sidebar (D94).
    fn allows(&self, edit: SidebarEdit) -> bool {
        self.layout.sidebar_answer(ViewKind::Navigator.key(), edit) != SidebarAnswer::Refused
    }

    /// Whether the focused group, in `region`, is in a split along `axis`.
    fn split_above(&self, region: Region, axis: Axis) -> bool {
        fn holds(layout: &Layout, at: NodeId, group: NodeId, axis: Axis, seen: bool) -> bool {
            match layout.node(at) {
                Some(NodeView::Split {
                    axis: along,
                    children,
                    ..
                }) => children
                    .iter()
                    .any(|child| holds(layout, *child, group, axis, seen || along == axis)),
                Some(NodeView::TabGroup { .. }) => at == group && seen,
                None => false,
            }
        }
        let root = self.layout.root(region);
        root.is_some_and(|root| holds(&self.layout, root, self.layout.focus(), axis, false))
    }

    /// The profiles there are, as the window's stage lists them; none in a
    /// workspace without one.
    fn listed_profiles(&self, cx: &App) -> Vec<ProfileRow> {
        self.stage()
            .and_then(|stage| stage.upgrade())
            .map_or_default(|stage| stage.read(cx).list(cx))
    }

    /// Whether the question about a link from outside waits for its answer.
    fn link_from_outside_waits(&self, cx: &App) -> bool {
        self.stage()
            .and_then(|stage| stage.upgrade())
            .is_some_and(|stage| stage.read(cx).link_question(cx).is_some())
    }

    /// The actions that would be refused, or would do nothing, if they ran
    /// now, for want of what is named with each. The palette leaves them
    /// out; their keys still say why.
    pub(super) fn idle(&self, cx: &App) -> Vec<&'static str> {
        let group = self.layout.focus();
        let panel = self.layout.focused_panel();
        let region = self.layout.region_of(group).unwrap_or(Region::Centre);
        let split = self.layout.reading_order(region).len() > 1;
        let (tabs, collapsed) = match self.layout.node(group) {
            Some(NodeView::TabGroup {
                panels, collapsed, ..
            }) => (panels.len(), collapsed),
            _ => (0, false),
        };
        let mut idle = Vec::new();
        let mut needs = |holds: bool, names: &[&'static str]| {
            if !holds {
                idle.extend_from_slice(names);
            }
        };

        let profiles = self.listed_profiles(cx);
        let connected = profiles
            .iter()
            .filter(|row| matches!(row.state, ProfileState::Shown | ProfileState::Background))
            .count();
        needs(
            self.stage().is_some(),
            &[
                "profile::OpenSwitcher",
                "profile::Create",
                "profile::Rename",
                "profile::Unload",
            ],
        );
        // The default one, which every Kyubi has, is not deleted.
        needs(
            profiles
                .iter()
                .any(|row| row.state == ProfileState::Shown && row.number != 0),
            &["profile::Delete"],
        );
        needs(connected > 1, &["profile::Next", "profile::Previous"]);
        let waits = profiles
            .iter()
            .any(|row| matches!(row.state, ProfileState::Waiting(_)));
        needs(waits, &["profile::ConnectNow"]);
        needs(
            self.link_from_outside_waits(cx),
            &["link_question::GoTo", "link_question::Dismiss"],
        );
        needs(
            self.stage().is_some() && self.account_to_move(None).is_some(),
            &["profile::MoveAccount"],
        );
        needs(self.browses_an_account(), &["navigator::OpenCreateJoin"]);
        needs(self.broadcast_run().is_some(), &["broadcast::Stop"]);
        needs(
            self.broadcast_unsent(),
            &["broadcast::RetryFailed", "broadcast::DismissFailed"],
        );
        needs(self.tor_gave_up(cx), &["tor::Restart"]);
        needs(self.has_message(), &["status_bar::Dismiss"]);
        let look = Wanted::of(self.window_profile(), cx);
        needs(!look.is_kyubis(), &["appearance::UseKyubiTheme"]);
        needs(look.has_own_colours(), &["appearance::RemoveOwnColours"]);
        needs(
            self.usual_order_offered(self.nav.tab),
            &["navigator::UseUsualOrder"],
        );
        needs(
            !self.lost_here(cx).is_empty(),
            &["workspace::DiscardUnreadRoomSettings"],
        );
        needs(
            !self.lost_own(cx).is_empty(),
            &["workspace::DiscardUnreadAccountSettings"],
        );
        let passphrase = crate::at_rest::has_passphrase(cx);
        needs(passphrase == Some(false), &["passphrase::Set"]);
        needs(
            passphrase == Some(true),
            &["app::Lock", "passphrase::Change", "passphrase::UseKeyring"],
        );
        needs(self.zooms(ZoomStep::In, cx), &["app::ZoomIn"]);
        needs(self.zooms(ZoomStep::Out, cx), &["app::ZoomOut"]);
        needs(self.zooms(ZoomStep::Reset, cx), &["app::ResetZoom"]);
        needs(
            self.notifier.opens(None).is_some(),
            &["notifications::Open"],
        );
        let line = self.inbox_line();
        needs(
            line.is_some(),
            &[
                "notifications::WriteSelected",
                "notifications::PreviewSelected",
                "notifications::SplitSelected",
            ],
        );
        needs(
            line.is_some_and(|line| self.inbox_marks(line)),
            &["notifications::MarkRead"],
        );
        needs(
            line.is_some_and(|line| self.inbox_marks(line) && self.reads_alone(line)),
            &["notifications::MarkReadAlone"],
        );
        needs(
            line.is_some_and(|line| !self.others_of(line).is_empty()),
            &["notifications::OpenAs"],
        );
        needs(
            line.is_some_and(|line| self.inbox_has_more(line)),
            &["notifications::ShowMore"],
        );
        needs(
            line.is_some_and(|line| self.inbox_has_older(line)),
            &["notifications::LookFurther"],
        );
        needs(self.can_check_rooms(), &["notifications::CheckRooms"]);
        needs(self.lists_bans(), &["notifications::ToggleBans"]);
        let asks = self
            .asker_in_inbox()
            .and_then(|(at, user)| self.request_of(at, user));
        needs(
            asks.is_some_and(|asks| asks.lets_in),
            &["notifications::LetIn"],
        );
        needs(
            asks.is_some_and(|asks| asks.turns_down),
            &["notifications::TurnDown"],
        );
        needs(
            asks.is_some_and(|asks| asks.bans),
            &["notifications::BanAsker"],
        );
        needs(self.inbox.can_mark(), &["notifications::MarkAllRead"]);
        let task = self.task_offers(None);
        let offers = |of: fn(&kyubi_core::tasks::Offers) -> bool| {
            task.as_ref().is_some_and(|(offers, _)| of(offers))
        };
        needs(offers(|o| o.hold || o.go_on), &["tasks::TogglePause"]);
        needs(offers(|o| o.end), &["tasks::Cancel"]);
        needs(offers(|o| o.again), &["tasks::TryAgain"]);
        needs(task.as_ref().is_some_and(|t| t.1), &["tasks::Clear"]);
        let row = self.tasks.selected_row().is_some();
        needs(
            row,
            &["tasks::OpenSelected", "tasks::Unfold", "tasks::Fold"],
        );
        let (pauses, goes_on, clears) = self.tasks.offered();
        needs(pauses || goes_on, &["tasks::TogglePauseAll"]);
        needs(clears, &["tasks::ClearFinished"]);
        needs(
            self.goes_to_background(panel.raw()),
            &["tasks::ToBackground"],
        );
        needs(
            self.privacy_can_act(),
            &["privacy::Fix", "privacy::Dismiss"],
        );
        needs(self.privacy_account().is_some(), &["privacy::Check"]);
        needs(self.theme_can_fix(), &["theme_editor::Fix"]);
        needs(self.theme_can_reset(), &["theme_editor::Reset"]);
        needs(
            self.theme_can_save(cx),
            &["theme_editor::Save", "theme_editor::SaveAsNew"],
        );
        needs(self.theme_unsaved() > 0, &["theme_editor::UndoAll"]);
        needs(self.theme_shown_own(cx), &["theme_editor::PutAside"]);
        needs(
            self.privacy_account()
                .is_some_and(|index| self.privacy.has_address(index)),
            &["privacy::ToggleAddress"],
        );
        needs(
            self.privacy_account()
                .is_some_and(|index| self.privacy.network(index).is_some()),
            &["privacy::MarkHomeNetwork"],
        );
        needs(
            self.manager_selection(panel.raw()).is_some(),
            &[
                "account_manager::RenameDevice",
                "account_manager::ForgetAccount",
                "account::Deactivate",
            ],
        );
        needs(
            (0..self.accounts.len()).any(|i| self.reroutes.left_stopped(i)),
            &["account::ConnectAsBefore"],
        );
        for (source, forget) in [
            (ExitSource::Mullvad, "vpn_exits::ForgetMullvad"),
            (ExitSource::Ivpn, "vpn_exits::ForgetIvpn"),
            (ExitSource::Own, "vpn_exits::ForgetOwn"),
        ] {
            needs(self.exits.facts(source).is_some(), &[forget]);
        }
        needs(
            self.may_fetch_exits(cx) == FetchLists::WhenAsked,
            &["vpn_exits::FetchMullvad", "vpn_exits::FetchIvpn"],
        );
        needs(
            self.relays_on_page(panel.raw(), cx).is_some(),
            &["account::ToggleCircuitAddresses"],
        );
        let devices = self.device_offers(panel.raw());
        needs(devices.rename, &["account_devices::Rename"]);
        needs(devices.sign_out, &["account_devices::SignOut"]);
        needs(devices.others, &["account_devices::SignOutOthers"]);
        needs(devices.by_page, &["account_devices::ManageOnPage"]);
        needs(devices.addresses, &["account_devices::ToggleAddresses"]);
        needs(
            devices.page,
            &["account_devices::OpenPage", "account_devices::CopyPage"],
        );
        let room = self.nav_selected();
        needs(
            room.is_some(),
            &[
                "navigator::Preview",
                "navigator::Write",
                "navigator::OpenRight",
                "navigator::OpenBelow",
            ],
        );
        needs(
            room.is_some_and(|row| row.space),
            &["navigator::ToggleFold", "navigator::MarkRoomsUnder"],
        );
        needs(
            !self.entry_keys().is_empty(),
            &[
                "navigator::Mark",
                "navigator::MarkNext",
                "navigator::MarkPrev",
            ],
        );
        let rooms = self.rooms_acted_on();
        needs(!rooms.is_empty(), &["navigator::OpenMarked"]);
        let of_account = rooms.iter().map(|room| (self.nav.account, *room));
        let of_account: Vec<_> = of_account.collect();
        needs(
            !self.unread_among(&of_account).is_empty(),
            &["navigator::ReadMarked"],
        );
        needs(
            self.selected_member(panel.raw()).is_some(),
            &["members::OpenChat", "members::RequestVerification"],
        );
        needs(self.may_renew_key(), &["verification::RenewRecoveryKey"]);
        needs(
            matches!(self.panel_kind(panel), PanelKind::Verification(account)
                if self.verification.replaced(account).is_some()),
            &["verification::NoteIdentity"],
        );
        needs(
            self.acts_on_anybody(panel.raw()),
            &[
                "members::Mark",
                "members::MarkNext",
                "members::MarkPrev",
                "members::LetIn",
                "members::SetRole",
                "members::Remove",
                "members::Ban",
                "members::Unban",
            ],
        );
        needs(
            self.focused_message()
                .is_some_and(|(_, row)| row.sender.is_some())
                || self.offers_ticked(MessageAct::Remove)
                || self.offers_ticked(MessageAct::Ban),
            &["timeline::RemoveSender", "timeline::BanSender"],
        );
        needs(
            self.room_acted_on().is_some(),
            &[
                "timeline::OpenMembers",
                "timeline::OpenRequests",
                "manage::Open",
                "invite::Open",
            ],
        );
        let several = self.several_offers();
        needs(several.review, &["several::Review"]);
        needs(several.edited, &["several::Discard"]);
        needs(several.undo, &["several::Undo"]);
        needs(several.lines, &["several::ShowRooms"]);
        needs(several.asking, &["several::GroupByRoom", "several::Make"]);
        needs(several.back, &["several::Back"]);
        needs(
            matches!(self.nav.tab, Tab::Space(_)),
            &[
                "timeline::OpenSpaceMembers",
                "manage::OpenSpace",
                "invite::OpenSpace",
                "navigator::MarkSpace",
                "navigator::MarkSpaceRooms",
            ],
        );
        let manage = self.manage_offers(cx);
        needs(manage.save, &["manage::Save", "manage::Discard"]);
        needs(manage.revert, &["manage::Revert"]);
        needs(manage.take_off, &["manage::TakeOff"]);
        needs(manage.picture, &["manage::SetPicture"]);
        needs(manage.resend, &["manage::ResendState"]);
        needs(manage.upgrade, &["manage::Upgrade"]);
        let history = self.history_offers();
        needs(history.toggle, &["manage::ToggleHistory"]);
        needs(history.older, &["manage::LoadOlder"]);
        needs(history.entry, &["manage::GoToEntry"]);
        let (newer, older) = self.leads_on();
        needs(newer, &["timeline::GoToNewRoom"]);
        needs(older, &["timeline::GoToOldRoom"]);
        needs(
            self.room_in_focus().is_some(),
            &["search::InRoom", "room_info::Open"],
        );
        needs(self.has_topic_to_show(), &["timeline::ShowTopic"]);
        needs(self.may_set_topic(), &["topic::Edit"]);
        needs(
            self.topic_with_spoilers(None).is_ok(),
            &["topic::ToggleSpoilers"],
        );
        let link = super::topic::actions::OpenLink::default();
        needs(self.find_topic_link(&link).is_ok(), &["topic::OpenLink"]);
        needs(!self.accounts.is_empty(), &["search::InAccount"]);
        needs(self.search_selected(panel.raw()), &["search::Open"]);
        needs(self.search_has_scopes(panel), &["search::ToggleScope"]);
        needs(
            self.search_has_others(panel.raw()),
            &["search::NextAccount"],
        );
        needs(self.several_accounts(), &["search::InAllAccounts"]);
        needs(self.search_can_load(panel.raw()), &["search::LoadOlder"]);
        needs(
            self.search_asks_depth(panel.raw()),
            &["search::NextDepth", "search::StartFetching"],
        );
        needs(self.info_has_address(panel), &["room_info::CopyAddress"]);
        needs(self.info_goes_on(panel), &["room_info::GoTo"]);
        needs(
            self.person_in_focus(),
            &["person::Open", "person::OpenRight"],
        );
        let (room, person) = self.map_offers();
        needs(room, &["network_map::ShowRoom"]);
        needs(person, &["network_map::ShowPerson"]);
        needs(self.may_share_with_somebody(), &["share_history::Open"]);
        needs(
            self.has_offered_history(),
            &["share_history::GetMessages", "share_history::NotNow"],
        );
        needs(
            self.has_lacking_keys(),
            &["share_history::ShareMissing", "share_history::KeepMissing"],
        );
        let person = self.person_offers();
        needs(person.other, &["person::Message", "person::Verify"]);
        needs(person.picture, &["person::ViewPicture"]);
        needs(person.banner, &["person::LoadBanner"]);
        needs(person.devices_askable, &["person::CheckDevices"]);
        needs(person.fields, &["person::ToggleFields"]);
        needs(person.many_devices, &["person::ToggleDevices"]);
        needs(person.many_rooms, &["person::ToggleRooms"]);
        needs(
            person.rooms,
            &["person::SelectNextRoom", "person::SelectPreviousRoom"],
        );
        needs(
            person.devices,
            &["person::SelectNextDevice", "person::SelectPreviousDevice"],
        );
        needs(person.blocks, &["person::BlockDevice"]);
        needs(person.blocks_all, &["person::BlockPerson"]);
        needs(person.asks_all, &["person::BlockForAll"]);
        needs(person.asks_others, &["person::BlockForOthers"]);
        needs(self.mutual_selected(), &["person::OpenRoom"]);
        needs(self.mutual_has_others(), &["person::NextAccount"]);
        let offered = self.membership_offers();
        needs(offered.accept, &["room::AcceptInvitation"]);
        needs(
            offered.decline,
            &["room::DeclineInvitation", "room::DeclineWithReason"],
        );
        needs(offered.withdraw, &["room::WithdrawRequest"]);
        needs(self.may_ask_again(), &["room::AskToJoin"]);
        needs(self.can_rejoin(), &["room::JoinAgain"]);
        needs(offered.leave, &["room::Leave"]);
        needs(self.preview_offered(cx), &["preview::Open"]);
        needs(self.preview_joinable(), &["preview::Join"]);
        needs(self.previewed().is_some(), &["preview::Reload"]);
        needs(self.preview_has_older(), &["preview::LoadOlder"]);
        needs(matches!(self.nav.tab, Tab::Space(_)), &["room::LeaveSpace"]);
        needs(self.pins_offered(), &["timeline::ShowPinned"]);
        needs(
            self.polls_offered(self.layout.focused_panel()),
            &["composer::TogglePoll"],
        );
        needs(
            self.pins_listed(),
            &["timeline::NextPinned", "timeline::PrevPinned"],
        );
        needs(self.pin_selected(), &["timeline::GoToPinned"]);

        needs(
            self.find_named(&OpenLink::default(), cx).map_or_else(
                || self.find_link(&OpenLink::default()).is_ok(),
                |named| named.is_ok(),
            ),
            &["timeline::OpenLink"],
        );
        needs(self.links_open_unasked(), &["link::AskAgain"]);
        needs(
            self.find_spoilers(&ToggleSpoilers::default(), cx).is_ok(),
            &["timeline::ToggleSpoilers"],
        );
        needs(
            self.find_details(&ToggleDetails::default()).is_ok(),
            &["timeline::ToggleDetails"],
        );
        needs(
            self.find_fold(&ToggleFold::default(), cx).is_ok(),
            &["timeline::ToggleFold"],
        );
        needs(
            self.find_drawings(&ToggleDrawing::default()).is_ok(),
            &["timeline::ToggleDrawing"],
        );
        needs(
            self.focused_message()
                .is_some_and(|(_, row)| matches!(row.thread, Some(RowThread::Reply { .. }))),
            &["timeline::SelectThreadRoot"],
        );
        needs(
            self.message_row(None, None)
                .is_ok_and(|found| self.row_at(found).is_some_and(|row| row.reply.is_some())),
            &["timeline::GoToReplied"],
        );
        let (edit, delete) = self.message_changes_offered();
        needs(self.focused_message().is_some(), &["timeline::CopyText"]);
        needs(
            self.focused_message()
                .is_some_and(|(_, row)| completion::may_mention(row)),
            &["timeline::MentionSender"],
        );
        needs(edit, &["timeline::EditMessage"]);
        needs(
            delete || self.offers_ticked(MessageAct::Delete),
            &["timeline::DeleteMessage"],
        );
        needs(self.has_editable(), &["composer::EditLast"]);
        needs(
            self.focused_message().is_some(),
            &["timeline::Mark", "timeline::MarkNext", "timeline::MarkPrev"],
        );
        needs(self.messages_ticked(panel.raw()), &["timeline::ClearMarks"]);
        needs(self.is_held(), &["timeline::SendAgain", "timeline::GiveUp"]);
        let (told, about_one) = self.identity_told();
        needs(told, &["timeline::AcceptIdentity"]);
        needs(about_one, &["timeline::VerifyIdentity"]);
        needs(self.identity_blocks(), &["timeline::BlockIdentity"]);
        needs(self.source_to_copy().is_some(), &["timeline::CopySource"]);
        let (redacted, others) = self.redaction_offered();
        needs(redacted, &["source::ToggleRealText"]);
        needs(others, &["source::ToggleMyAccounts"]);

        needs(self.log_account().is_some(), &["log::FilterFocusedAccount"]);
        needs(
            cx.has_global::<FilterReloadGlobal>(),
            &["log::EditSessionFilter", "log::ResetSessionFilter"],
        );

        needs(self.image_waits(), &["timeline::ShowImage"]);
        needs(self.may_play_selected(), &["timeline::PlayImage"]);
        needs(self.replied_failed(), &["timeline::LoadReplied"]);
        needs(self.key_can_be_looked_for(), &["timeline::LookForKey"]);
        let (file, opens) = self.media_offered();
        needs(file, &["media::Save"]);
        needs(opens, &["media::Open"]);
        needs(self.has_sound(), &["media::JumpInSound"]);
        let (sent, warned, tells) = self.file_facts_offered();
        needs(sent, &["media::ShowDetails"]);
        needs(warned, &["media::HideWarning"]);
        needs(tells, &["media::TellSender"]);
        needs(self.has_exposed(), &["media::ShowExposed"]);
        needs(
            self.photos_account().is_some(),
            &["media::CheckOlderPhotos"],
        );
        needs(self.checks_photos(), &["media::StopCheckingPhotos"]);
        needs(
            self.offers_forward() || self.offers_ticked(MessageAct::Forward),
            &["timeline::Forward"],
        );

        needs(self.preview_to_keep(None).is_some(), &["panel::KeepOpen"]);
        needs(
            self.may_pin(self.layout.focused_panel()),
            &["panel::TogglePin"],
        );
        // Refused in a dock (D160), which its own entry hides.
        needs(
            self.dock_of(group).is_none(),
            &[
                "tab_group::Close",
                "tab_group::CloseGroup",
                "tab_group::CloseOtherTabs",
                "tab_group::CloseOthers",
                "tab_group::Collapse",
                "tab_group::SplitDown",
                "tab_group::SplitOutDown",
                "tab_group::SplitOutRight",
                "tab_group::SplitRight",
            ],
        );
        needs(
            self.allows(SidebarEdit::Split(group)),
            &["tab_group::SplitDown", "tab_group::SplitRight"],
        );
        needs(
            tabs > 1 && self.allows(SidebarEdit::SplitOut(panel)),
            &["tab_group::SplitOutDown", "tab_group::SplitOutRight"],
        );
        needs(tabs > 1, &["tab_group::CloseOtherTabs"]);
        needs(self.has_tabs_to_list(), &["tab_group::ListTabs"]);
        needs(
            self.allows(SidebarEdit::Zoom(group)),
            &["tab_group::ToggleZoom"],
        );
        needs(
            split && !collapsed && self.allows(SidebarEdit::Collapse(group)),
            &["tab_group::Collapse"],
        );
        needs(collapsed, &["tab_group::Restore"]);
        needs(
            split,
            &[
                "tab_group::Merge",
                "tab_group::SwapNext",
                "tab_group::FlipAxis",
                "tab_group::RotateForward",
                "tab_group::RotateBack",
                "tab_group::Equalize",
                "tab_group::CloseOthers",
            ],
        );
        // A dock has a size of its own where the region has no split.
        needs(
            matches!(region, Region::Left | Region::Right)
                || self.split_above(region, Axis::Horizontal),
            &["tab_group::Wider", "tab_group::Narrower"],
        );
        needs(
            region == Region::Bottom || self.split_above(region, Axis::Vertical),
            &["tab_group::Taller", "tab_group::Shorter"],
        );
        let at = self.messages_at(panel);
        needs(
            at.is_some_and(|at| self.replies_at(at) && !self.reply_is_out(at)),
            &["composer::CancelReply"],
        );
        needs(
            at.is_some_and(|at| self.bell_at(at) != ReplyBell::Hidden && !self.reply_is_out(at)),
            &["composer::ToggleReplyBell"],
        );
        needs(
            at.is_some_and(|at| self.leads_to_answered(at)),
            &["composer::GoToReplied"],
        );
        idle
    }

    /// Shows the navigator, so that the account or the space chosen in it
    /// is seen to be: its dock if that is hidden, and the navigator itself
    /// if it was closed. Focus moves only to a navigator that is opened.
    pub(super) fn show_navigator(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.layout.find(ViewKind::Navigator.key()).is_none() {
            self.open_view(ViewKind::Navigator, window, cx);
        } else if self.layout.dock_visibility(Region::Left) == Visibility::Hidden {
            self.edit(window, cx, |l| {
                l.set_dock_visibility(Region::Left, Visibility::Shown)
            });
        }
    }

    /// `appearance::SetMode`: saves the theme mode in the settings file of
    /// the window's profile (D145), and draws in it. The
    /// status line says what was saved, since the mode chosen may already
    /// be the one in use, and says so if the file could not be written.
    pub(super) fn set_theme_mode(
        &mut self,
        mode: appearance::Mode,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (value, said) = match mode {
            appearance::Mode::System => ("system", "Using the system's light or dark theme"),
            appearance::Mode::Light => ("light", "Using the light theme"),
            appearance::Mode::Dark => ("dark", "Using the dark theme"),
        };
        self.save_look(&[(MODE_KEY, Some(value))], said, window, cx);
    }

    /// `appearance::SetContrast`: saves the themes' contrast in the settings
    /// file of the window's profile, and draws in it (D400).
    pub(super) fn set_contrast(
        &mut self,
        contrast: appearance::Contrast,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (value, said) = match contrast {
            appearance::Contrast::Normal => ("normal", "Using the theme of normal contrast"),
            appearance::Contrast::High => ("high", "Using the high-contrast theme"),
            appearance::Contrast::System => ("system", "Using the system's contrast"),
        };
        self.save_look(&[(CONTRAST_KEY, Some(value))], said, window, cx);
    }

    /// The themes that are not chosen, by id and by what they are called.
    fn other_themes(&self, cx: &App) -> Vec<(String, String)> {
        let wanted = Wanted::of(self.window_profile(), cx);
        let chosen = wanted.appearance.theme.as_str();
        let library = library::library();
        let others = library.listed().into_iter().filter(|t| t.id != chosen);
        others.map(|t| (t.id.clone(), t.name.clone())).collect()
    }

    /// `appearance::SelectTheme`: saves the theme in the settings file of the
    /// window's profile, draws in it, and says what is wrong with it (D880).
    pub(super) fn select_theme(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let library = library::library();
        let Some(theme) = library.named(id) else {
            self.status = Some(format!("Refused: there is no theme called {id}").into());
            cx.notify();
            return;
        };
        let said = format!("Using the theme {}", theme.name);
        if self.save_look(&[(THEME_KEY, Some(id))], said, window, cx) {
            self.tell_theme_troubles(&library, id);
            self.theme_was_chosen(window, cx);
        }
    }

    /// `appearance::UseKyubiTheme`: Kyubi's own theme, with no part from
    /// another. The user's own colours stay.
    pub(super) fn use_kyubi_theme(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let wanted = Wanted::of(self.window_profile(), cx);
        let said = if wanted.has_own_colours() {
            "Using Kyubi's own theme, with your own colours over it"
        } else {
            "Using Kyubi's own theme"
        };
        let mut look = vec![(THEME_KEY, Some(KYUBI))];
        look.extend(AppearanceFrom::GROUP.metas.iter().map(|m| (m.key, None)));
        self.save_look(&look, said, window, cx);
    }

    /// `appearance::RemoveOwnColours`: takes `appearance.custom` out of the
    /// settings file of the window's profile.
    pub(super) fn remove_own_colours(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let look = CUSTOM_KEYS.map(|key| (key, None));
        self.save_look(&look, "Your own colours are removed", window, cx);
    }

    /// `appearance::OpenThemesFolder`: opens `<config>/themes` in the
    /// system's file manager, with the schema that gives an editor
    /// completion beside it.
    pub(super) fn open_themes_folder(&mut self, cx: &mut Context<'_, Self>) {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            self.status = Some("Refused: no settings are loaded".into());
            cx.notify();
            return;
        };
        let config = settings.0.config_dir().to_path_buf();
        let themes = config.join(kyubi_settings::theme::THEMES_DIR);
        let made = std::fs::create_dir_all(&themes)
            .map_err(|e| e.to_string())
            .and_then(|()| {
                kyubi_settings::schema::write_theme_schema(&config).map_err(|e| e.to_string())
            });
        self.status = Some(match made {
            Ok(_) => {
                show_folder(&themes, cx);
                "Opened the folder of your themes".into()
            }
            Err(why) => {
                StatusLine::failed(format!("The folder of your themes was not made: {why}"))
            }
        });
        cx.notify();
    }

    /// `appearance::ReloadThemes`: reads the user's own themes again and
    /// draws in what they say now. A theme whose file has a mistake keeps
    /// the values it had.
    pub(super) fn reload_themes(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            self.status = Some("Refused: no settings are loaded".into());
            cx.notify();
            return;
        };
        library::load(settings.0.config_dir());
        crate::theme::live::assets_again(cx);
        self.themes_read(window, cx);
    }

    /// Draws in the user's own themes as they were just read, by the command
    /// or since a file of theirs was saved, and says so.
    pub(super) fn themes_read(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let library = library::library();
        self.status = Some("Read your themes again".into());
        self.apply_appearance(window, cx);
        let chosen = Wanted::of(self.window_profile(), cx).appearance.theme;
        self.tell_theme_troubles(&library, chosen.as_str());
        cx.notify();
    }

    /// Says in the status bar what is wrong with a theme, or what is hard to
    /// read in it: the first trouble, and how many more there are.
    fn tell_theme_troubles(&mut self, library: &library::Library, id: &str) {
        let troubles = library.troubles(id);
        let Some(first) = troubles.first() else {
            return;
        };
        let theme = library.named(id);
        let name = theme.map_or(id, |t| t.name.as_str());
        let what = if theme.is_some_and(library::Kept::is_sound) {
            "is hard to read"
        } else {
            "has a mistake"
        };
        let more = match troubles.len() - 1 {
            0 => String::new(),
            1 => " (and one more)".to_owned(),
            n => format!(" (and {n} more)"),
        };
        let line = format!("The theme {name} {what}, {first}{more}");
        self.status = Some(StatusLine::failed(line));
    }

    /// Says what is wrong with the way to the colours, once for each time it
    /// changes: a theme that is not there, or a circle (D881).
    pub(super) fn tell_theme_faults(&mut self, faults: Vec<library::Fault>) {
        if faults == self.theme_faults {
            return;
        }
        if !faults.is_empty() {
            let lines: Vec<&str> = faults.iter().map(|f| f.0.as_str()).collect();
            self.status = Some(StatusLine::failed(lines.join(". ")));
        }
        self.theme_faults = faults;
    }

    /// Saves settings of the look in the settings file of the window's
    /// profile, each its new value or `None` to take it out, unless something
    /// above the files holds one, and draws in them; the status line says
    /// `said`, or why it was not saved. Returns whether it was.
    pub(super) fn save_look(
        &mut self,
        look: &[(&str, Option<&str>)],
        said: impl Into<StatusLine>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !cx.has_global::<SettingsGlobal>() {
            self.status = Some("Refused: no settings are loaded".into());
            cx.notify();
            return false;
        }
        let settings = &cx.global::<SettingsGlobal>().0;
        let mut holders = look.iter();
        if let Some(holder) =
            holders.find_map(|(key, _)| held_by(settings, self.window_profile(), key))
        {
            self.status = Some(format!("Refused: {holder} holds the theme").into());
            cx.notify();
            return false;
        }
        let edits = look.iter().map(|(key, value)| SettingsEdit {
            target: Target::Profile(self.window_profile().to_owned()),
            condition: None,
            key: (*key).to_owned(),
            op: value.map_or(EditOp::Remove, |value| EditOp::Set(value.into())),
        });
        let edits: Vec<SettingsEdit> = edits.collect();
        let wrote = cx.update_global::<SettingsGlobal, _>(|settings, _| {
            edits.iter().try_for_each(|edit| settings.0.write(edit))
        });
        let saved = wrote.is_ok();
        let faults = self.theme_faults.clone();
        self.settings_written(window, cx);
        // A new fault of the theme has just been told in the status bar.
        let told = !self.theme_faults.is_empty() && self.theme_faults != faults;
        match wrote {
            Ok(()) if told => {}
            Ok(()) => self.status = Some(said.into()),
            Err(err) => {
                let line = format!("The theme was not saved: {err}");
                self.status = Some(StatusLine::failed(line));
            }
        }
        cx.notify();
        saved
    }
}

/// Shows a folder that Kyubi made in the system's file manager.
#[expect(
    clippy::disallowed_methods,
    reason = "a folder of Kyubi's own opens in the file manager, no address in a browser"
)]
fn show_folder(folder: &std::path::Path, cx: &App) {
    cx.open_with_system(folder);
}
