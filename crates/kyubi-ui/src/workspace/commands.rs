// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the workspace tells the command palette when it opens (D165;
//! [ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#command-palette)):
//! which accounts, spaces, docks, tabs and reactions there are to offer
//! now. With it are the two steps that make a command's effect visible:
//! showing the navigator that an account or a space is chosen in, and
//! saving the theme mode the palette offers.

use gpui::{App, BorrowAppContext as _, Context, Window};
use kyubi_core::appearance::{ZoomStep, zoom_after};
use kyubi_core::layout::{
    Axis, Layout, NodeId, NodeView, Region, SidebarAnswer, SidebarEdit, Visibility,
};
use kyubi_matrix::account::actor::Tab;
use kyubi_matrix::account::rows::RowThread;
use kyubi_settings::edit::EditOp;
use kyubi_settings::write::{Edit as SettingsEdit, Target};

use super::Workspace;
use super::completion;
use super::rich_rows::actions::{OpenLink, ToggleDetails, ToggleSpoilers};
use super::status::StatusLine;
use super::switcher::Places;
use super::zoom::held_by;
use crate::accounts::Text;
use crate::actions::{self, RegionArg, Towards, appearance};
use crate::logs::FilterReloadGlobal;
use crate::palette::{Listing, Offer};
use crate::settings::SettingsGlobal;
use crate::stage::{ProfileRow, ProfileState};
use crate::views::ViewKind;

/// The setting [`Workspace::set_theme_mode`] writes.
const MODE_KEY: &str = "appearance.mode";
/// The setting [`Workspace::set_contrast`] writes.
const CONTRAST_KEY: &str = "appearance.contrast";

/// The directions a tab or a group is moved in, in the catalogue's order.
const DIRECTIONS: [Towards; 4] = [Towards::Left, Towards::Down, Towards::Up, Towards::Right];

impl Workspace {
    /// What the palette can name now, to open on `listing` with `query`
    /// already typed, if one is given.
    pub(super) fn palette_offer(&self, query: Option<&str>, listing: Listing, cx: &App) -> Offer {
        let accounts = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(_, a)| !a.removed)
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
            profiles,
            layouts: self.session.layouts.names(),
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
            on_space: browsing && matches!(self.nav.tab, Tab::Space(_)),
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
        needs(connected > 1, &["profile::Next", "profile::Previous"]);
        let waits = profiles
            .iter()
            .any(|row| matches!(row.state, ProfileState::Waiting(_)));
        needs(waits, &["profile::ConnectNow"]);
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
        let zooms = |step| zoom_after(self.zoom.get(), step) != self.zoom.get();
        let passphrase = crate::at_rest::has_passphrase(cx);
        needs(passphrase == Some(false), &["passphrase::Set"]);
        needs(
            passphrase == Some(true),
            &["app::Lock", "passphrase::Change", "passphrase::UseKeyring"],
        );
        needs(zooms(ZoomStep::In), &["app::ZoomIn"]);
        needs(zooms(ZoomStep::Out), &["app::ZoomOut"]);
        needs(zooms(ZoomStep::Reset), &["app::ResetZoom"]);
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
            line.is_some_and(|line| self.inbox_has_more(line)),
            &["notifications::ShowMore"],
        );
        needs(
            line.is_some_and(|line| self.inbox_has_older(line)),
            &["notifications::LookFurther"],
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
            &["navigator::ToggleFold"],
        );
        needs(
            self.selected_member(panel.raw()).is_some(),
            &["members::OpenChat", "members::RequestVerification"],
        );
        needs(self.may_renew_key(), &["verification::RenewRecoveryKey"]);
        needs(
            self.acts_on_anybody(panel.raw()),
            &[
                "members::Mark",
                "members::LetIn",
                "members::SetRole",
                "members::Remove",
                "members::Ban",
                "members::Unban",
            ],
        );
        needs(
            self.selected_row().is_some_and(|row| row.sender.is_some()),
            &["timeline::RemoveSender", "timeline::BanSender"],
        );
        needs(
            self.room_acted_on().is_some(),
            &[
                "timeline::OpenMembers",
                "timeline::OpenRequests",
                "manage::Open",
            ],
        );
        needs(
            matches!(self.nav.tab, Tab::Space(_)),
            &["timeline::OpenSpaceMembers", "manage::OpenSpace"],
        );
        let manage = self.manage_offers(cx);
        needs(manage.save, &["manage::Save", "manage::Discard"]);
        needs(manage.revert, &["manage::Revert"]);
        needs(manage.take_off, &["manage::TakeOff"]);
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
        needs(self.info_has_address(panel), &["room_info::CopyAddress"]);
        needs(
            self.person_in_focus(),
            &["person::Open", "person::OpenRight"],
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
        needs(matches!(self.nav.tab, Tab::Space(_)), &["room::LeaveSpace"]);
        needs(self.pins_offered(), &["timeline::ShowPinned"]);
        needs(
            self.pins_listed(),
            &["timeline::NextPinned", "timeline::PrevPinned"],
        );
        needs(self.pin_selected(), &["timeline::GoToPinned"]);

        needs(
            self.find_link(&OpenLink::default()).is_ok(),
            &["timeline::OpenLink"],
        );
        needs(
            self.find_spoilers(&ToggleSpoilers::default(), cx).is_ok(),
            &["timeline::ToggleSpoilers"],
        );
        needs(
            self.find_details(&ToggleDetails::default()).is_ok(),
            &["timeline::ToggleDetails"],
        );
        needs(
            self.selected_row()
                .is_some_and(|row| matches!(row.thread, Some(RowThread::Reply { .. }))),
            &["timeline::SelectThreadRoot"],
        );
        needs(
            self.selected_row().is_some_and(|row| row.reply.is_some()),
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
        needs(delete, &["timeline::DeleteMessage"]);
        needs(self.has_editable(), &["composer::EditLast"]);
        needs(self.is_held(), &["timeline::SendAgain", "timeline::GiveUp"]);
        needs(self.source_to_copy().is_some(), &["timeline::CopySource"]);

        needs(self.log_account().is_some(), &["log::FilterFocusedAccount"]);
        needs(
            cx.has_global::<FilterReloadGlobal>(),
            &["log::EditSessionFilter", "log::ResetSessionFilter"],
        );

        needs(self.image_waits(), &["timeline::ShowImage"]);
        needs(self.replied_failed(), &["timeline::LoadReplied"]);
        let (file, opens) = self.media_offered();
        needs(file, &["media::Save"]);
        needs(opens, &["media::Open"]);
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
        needs(self.offers_forward(), &["timeline::Forward"]);

        needs(self.preview_to_keep(None).is_some(), &["panel::KeepOpen"]);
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
        self.save_theme(MODE_KEY, value, said, window, cx);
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
        self.save_theme(CONTRAST_KEY, value, said, window, cx);
    }

    /// Saves `value` as the theme's setting `key` in the settings file of the
    /// window's profile, unless something above the files holds it, and draws
    /// in it; the status line says `said`, or why it was not saved.
    fn save_theme(
        &mut self,
        key: &str,
        value: &str,
        said: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !cx.has_global::<SettingsGlobal>() {
            self.status = Some("Refused: no settings are loaded".into());
            cx.notify();
            return;
        }
        let settings = &cx.global::<SettingsGlobal>().0;
        if let Some(holder) = held_by(settings, self.window_profile(), key) {
            self.status = Some(format!("Refused: {holder} holds the theme").into());
            cx.notify();
            return;
        }
        let edit = SettingsEdit {
            target: Target::Profile(self.window_profile().to_owned()),
            condition: None,
            key: key.to_owned(),
            op: EditOp::Set(value.into()),
        };
        let wrote = cx.update_global::<SettingsGlobal, _>(|settings, _| settings.0.write(&edit));
        self.status = Some(match wrote {
            Ok(()) => {
                self.settings_written(window, cx);
                said.into()
            }
            Err(err) => StatusLine::failed(format!("The theme was not saved: {err}")),
        });
        cx.notify();
    }
}
