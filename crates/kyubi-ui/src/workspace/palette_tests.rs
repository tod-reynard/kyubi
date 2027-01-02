// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the command palette offers (D165): every action of kyubi's own is
//! in its catalogue or named here with the way to do the same, an action is
//! offered wherever a key runs it, and every entry offered does something
//! or says why not.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

use eyeball_im::VectorDiff;
use gpui::{
    BorrowAppContext as _, Entity, KeyBindingContextPredicate, TestAppContext, VisualTestContext,
    px,
};
use kyubi_core::appearance::ThemeMode;
use kyubi_core::layout::{OpenKind, Region, Visibility};
use kyubi_core::quiet::{PushRule, RoomPush};
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::avatars::Face;
use kyubi_matrix::account::quiet::{MessageNotifies, QuietCommand, RoomNotifies};
use kyubi_matrix::account::rows::{Reaction, RoomKey, SpaceTab, UserKey};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::edit::EditOp;
use kyubi_settings::groups::KeymapPreset;
use kyubi_settings::write::{Edit as SettingsEdit, Target};

use super::Workspace;
use super::drift_tests::{self, PRESETS};
use super::preset_tests::workspace_with;
use super::view_tests::workspace_in;
use super::walk_tests::{fill, record, settings};
use crate::accounts::navigator::BrowseAccount;
use crate::accounts::{FocusComposer, SelectNewestRow};
use crate::actions;
use crate::logs::{LogRing, LogRingGlobal};
use crate::palette::Listing;
use crate::palette::catalogue::ROWS;
use crate::settings::SettingsGlobal;

/// The actions the palette never offers. One with no name beside it is a
/// step of a list, a field, a dialog or of the focus, which every keymap
/// preset binds where it acts; the others are what the offered actions
/// beside them do.
const UNLISTED: &[(&str, &[&str])] = &[
    ("composer::UseSuggestion", &["composer::SuggestSpelling"]),
    ("dictionary::Save", &[]),
    ("dictionary::Close", &[]),
    ("profile::UnloadSelected", &["profile::Unload"]),
    ("profile::RenameSelected", &["profile::Rename"]),
    ("profile::DeleteSelected", &["profile::Delete"]),
    ("profile::ConfirmKeyLoss", &["profile::Delete"]),
    ("profile::ConnectSelectedNow", &["profile::ConnectNow"]),
    ("workspace::RenameLayout", &["workspace::OpenLayout"]),
    ("workspace::DeleteLayout", &["workspace::OpenLayout"]),
    ("layouts::SaveNew", &["workspace::SaveLayout"]),
    ("layouts::SaveOverSelected", &["workspace::OpenLayout"]),
    ("layouts::RenameSelected", &["workspace::OpenLayout"]),
    ("layouts::DeleteSelected", &["workspace::OpenLayout"]),
    ("layouts::ToggleRooms", &["workspace::SaveLayout"]),
    ("navigator::NextAccount", &["navigator::BrowseNthAccount"]),
    ("navigator::PrevAccount", &["navigator::BrowseNthAccount"]),
    ("navigator::BrowseAccount", &["navigator::BrowseNthAccount"]),
    (
        "navigator::MoveAccount",
        &["navigator::MoveAccountLeft", "navigator::MoveAccountRight"],
    ),
    (
        "navigator::MoveSpace",
        &["navigator::MoveSpaceUp", "navigator::MoveSpaceDown"],
    ),
    (
        "navigator::NextTab",
        &["navigator::ShowNthSpace", "navigator::ShowOutside"],
    ),
    (
        "navigator::PrevTab",
        &["navigator::ShowNthSpace", "navigator::ShowOutside"],
    ),
    (
        "navigator::ShowNthTab",
        &["navigator::ShowNthSpace", "navigator::ShowOutside"],
    ),
    ("navigator::ShowLastSpace", &["navigator::ShowNthSpace"]),
    ("navigator::NextSort", &["navigator::SetSort"]),
    ("navigator::ToggleRows", &["navigator::SetRows"]),
    // The window before the first one, which has no palette (D392).
    ("unlock::Submit", &[]),
    ("unlock::Quit", &[]),
    ("unlock::Back", &[]),
    ("unlock::AddKeyFile", &[]),
    ("unlock::ForgetKeyFiles", &[]),
    ("unlock::AddNewKeyFile", &[]),
    ("unlock::ForgetNewKeyFiles", &[]),
    ("unlock::StartOver", &[]),
    ("unlock::PageDown", &[]),
    ("unlock::PageUp", &[]),
    ("create_join::NextPage", &[]),
    ("create_join::PrevPage", &[]),
    ("create_join::ToggleEncryption", &[]),
    ("create_join::ToggleStateEncryption", &[]),
    ("create_join::Submit", &[]),
    ("create_join::Cancel", &[]),
    ("leave_room::Confirm", &[]),
    ("leave_room::Cancel", &[]),
    ("rooms::Confirm", &[]),
    ("rooms::Cancel", &[]),
    ("rooms::SelectNext", &[]),
    ("rooms::SelectPrev", &[]),
    ("rooms::Mark", &[]),
    ("reason::Focus", &[]),
    ("reason::Leave", &[]),
    ("notifications::SelectNext", &[]),
    ("notifications::SelectPrev", &[]),
    ("notifications::SelectFirst", &[]),
    ("notifications::SelectLast", &[]),
    ("notifications::OpenSelected", &[]),
    ("tasks::SelectNext", &[]),
    ("tasks::SelectPrev", &[]),
    ("tasks::SelectFirst", &[]),
    ("tasks::SelectLast", &[]),
    ("notifications::ConfirmMarkAll", &[]),
    ("notifications::CancelMarkAll", &[]),
    ("notifications::NextTab", &["notifications::SetTab"]),
    ("notifications::PrevTab", &["notifications::SetTab"]),
    ("notifications::NextFilter", &["notifications::SetFilter"]),
    ("notifications::PrevFilter", &["notifications::SetFilter"]),
    ("theme_editor::SelectNext", &[]),
    ("theme_editor::SelectPrev", &[]),
    ("theme_editor::SelectFirst", &[]),
    ("theme_editor::SelectLast", &[]),
    ("theme_editor::NextTab", &["theme_editor::ShowTab"]),
    ("theme_editor::PrevTab", &["theme_editor::ShowTab"]),
    // The keys themselves.
    ("theme_editor::Set", &["theme_editor::Edit"]),
    ("theme_editor::Adjust", &["theme_editor::Edit"]),
    ("theme_editor::NextSlider", &[]),
    ("theme_editor::PrevSlider", &[]),
    ("theme_editor::Apply", &[]),
    ("theme_editor::Cancel", &[]),
    ("privacy::SelectNext", &[]),
    ("privacy::SelectPrev", &[]),
    ("privacy::SelectFirst", &[]),
    ("privacy::SelectLast", &[]),
    ("privacy::NextFilter", &["privacy::SetFilter"]),
    ("privacy::PrevFilter", &["privacy::SetFilter"]),
    ("network_map::NextNumber", &[]),
    ("network_map::PrevNumber", &[]),
    ("network_map::LeaveNumbers", &[]),
    // The keys themselves.
    ("network_map::StepNumber", &["network_map::EditNumber"]),
    ("network_map::ApplyNumber", &[]),
    ("network_map::CancelNumber", &[]),
    (
        "network_map::ResetNumber",
        &["network_map::ResetLimits", "network_map::ResetForces"],
    ),
    ("network_map::FoundNext", &[]),
    ("network_map::FoundPrev", &[]),
    ("network_map::TakeFound", &[]),
    ("network_map::LeaveFind", &[]),
    ("network_map::StepNext", &[]),
    ("network_map::StepPrev", &[]),
    ("network_map::StepTowards", &[]),
    ("network_map::StepSpaceNext", &[]),
    ("network_map::StepSpacePrev", &[]),
    ("network_map::ClearSelection", &[]),
    ("network_map::CancelChooseAccount", &[]),
    ("network_map::CycleLabels", &["network_map::SetLabels"]),
    ("network_map::NextSizeMode", &["network_map::SetSizeMode"]),
    ("network_map::NextDirects", &["network_map::SetDirects"]),
    (
        "network_map::OpenSelectedAs",
        &["network_map::OpenSelected"],
    ),
    ("navigator::OpenNthRoom", &["navigator::FindRoom"]),
    ("navigator::OpenNextRoom", &["navigator::FindRoom"]),
    ("navigator::OpenPrevRoom", &["navigator::FindRoom"]),
    ("navigator::FocusFilter", &["navigator::FindRoom"]),
    ("timeline::React", &["timeline::PickReaction"]),
    ("tab_group::FocusNext", &["workspace::FocusGroup"]),
    ("tab_group::FocusPrev", &["workspace::FocusGroup"]),
    ("tab_group::FocusPreviousGroup", &["workspace::FocusGroup"]),
    (
        "tab_group::ToggleDockFocus",
        &["workspace::FocusDock", "workspace::OpenNavigator"],
    ),
    ("context_menu::SelectNext", &[]),
    ("context_menu::SelectPrev", &[]),
    ("context_menu::SelectLeft", &[]),
    ("context_menu::SelectRight", &[]),
    ("context_menu::Confirm", &[]),
    ("context_menu::Close", &[]),
    ("freeze_reports::SelectNext", &[]),
    ("freeze_reports::SelectPrev", &[]),
    ("freeze_reports::PageDown", &[]),
    ("freeze_reports::PageUp", &[]),
    ("freeze_reports::Copy", &[]),
    ("freeze_reports::Delete", &[]),
    ("freeze_reports::Confirm", &[]),
    ("freeze_reports::Close", &[]),
    ("quiet_dialog::SelectNext", &[]),
    ("quiet_dialog::SelectPrev", &[]),
    ("quiet_dialog::Confirm", &[]),
    ("quiet_dialog::Close", &[]),
    ("palette::Open", &[]),
    ("switcher::OpenTab", &[]),
    ("switcher::OpenRight", &[]),
    ("switcher::OpenBelow", &[]),
    ("forward::Tick", &[]),
    ("forward::TickBack", &[]),
    ("forward::Clear", &[]),
    ("forward::Send", &[]),
    ("palette::Close", &[]),
    ("palette::SelectNext", &[]),
    ("palette::SelectPrev", &[]),
    ("palette::Confirm", &[]),
    ("tab_group::FocusLeft", &["workspace::FocusGroup"]),
    ("tab_group::FocusDown", &["workspace::FocusGroup"]),
    ("tab_group::FocusUp", &["workspace::FocusGroup"]),
    ("tab_group::FocusRight", &["workspace::FocusGroup"]),
    ("tab_group::NextTab", &[]),
    ("tab_group::LastTab", &["tab_group::ActivateTab"]),
    ("tab_group::PrevTab", &[]),
    ("navigator::SelectNext", &[]),
    ("navigator::SelectPrev", &[]),
    ("navigator::Open", &[]),
    ("navigator::OpenTab", &[]),
    ("navigator::Expand", &[]),
    ("navigator::Collapse", &[]),
    ("navigator::ClearFilter", &[]),
    ("search::SelectNext", &[]),
    ("search::SelectPrev", &[]),
    ("search::ClearField", &[]),
    ("search::LeaveField", &[]),
    ("timeline::SelectNextRow", &[]),
    ("timeline::SelectPrevRow", &[]),
    ("timeline::HalfPageDown", &[]),
    ("timeline::HalfPageUp", &[]),
    ("timeline::PageDown", &[]),
    ("timeline::PageUp", &[]),
    ("composer::Send", &[]),
    ("composer::Leave", &[]),
    ("composer::Cancel", &[]),
    ("composer::Up", &[]),
    ("composer::Paste", &[]),
    ("composer::LeaveDown", &[]),
    ("composer::LeaveUp", &[]),
    ("composer::NextCompletion", &[]),
    ("composer::PrevCompletion", &[]),
    ("composer::Complete", &[]),
    ("composer::RunCommand", &["composer::StartCommand"]),
    ("composer::Accept", &[]),
    ("emoji_picker::SelectLeft", &[]),
    ("emoji_picker::SelectRight", &[]),
    ("emoji_picker::SelectUp", &[]),
    ("emoji_picker::SelectDown", &[]),
    ("emoji_picker::NextCategory", &[]),
    ("emoji_picker::PrevCategory", &[]),
    ("emoji_picker::NextTone", &[]),
    ("emoji_picker::ToggleStickers", &[]),
    ("emoji_picker::Take", &[]),
    ("emoji_picker::Close", &[]),
    ("event::SelectNextRow", &[]),
    ("event::SelectPrevRow", &[]),
    ("event::SelectOldestRow", &[]),
    ("event::SelectNewestRow", &[]),
    ("event::HalfPageDown", &[]),
    ("event::HalfPageUp", &[]),
    ("event::PageDown", &[]),
    ("event::PageUp", &[]),
    ("media_viewer::Previous", &[]),
    ("media_viewer::Next", &[]),
    ("media_viewer::ZoomIn", &[]),
    ("media_viewer::ZoomOut", &[]),
    ("media_viewer::Fit", &[]),
    ("media_viewer::ActualSize", &[]),
    ("media_viewer::ToggleSize", &[]),
    ("media_viewer::PanLeft", &[]),
    ("media_viewer::PanRight", &[]),
    ("media_viewer::PanUp", &[]),
    ("media_viewer::PanDown", &[]),
    ("media_viewer::PageUp", &[]),
    ("media_viewer::PageDown", &[]),
    ("media_viewer::HalfPageUp", &[]),
    ("media_viewer::HalfPageDown", &[]),
    ("media_viewer::Top", &[]),
    ("media_viewer::Bottom", &[]),
    ("media_viewer::CopyText", &[]),
    ("media_viewer::ToggleSource", &[]),
    ("media_viewer::Save", &[]),
    ("media_viewer::Retry", &[]),
    ("media_viewer::PlayPause", &[]),
    ("media_viewer::ShowDetails", &[]),
    ("media_viewer::Close", &[]),
    ("media_viewer::TogglePlay", &[]),
    ("media_viewer::JumpBack", &[]),
    ("media_viewer::JumpForward", &[]),
    ("media_viewer::JumpToTenth", &[]),
    ("media_viewer::ReturnFromJump", &[]),
    ("media_viewer::PreviousPicture", &[]),
    ("media_viewer::NextPicture", &[]),
    ("media_viewer::Louder", &[]),
    ("media_viewer::Quieter", &[]),
    ("media_viewer::ToggleMute", &[]),
    ("source::ScrollDown", &[]),
    ("source::ScrollUp", &[]),
    ("source::ScrollToTop", &[]),
    ("source::ScrollToBottom", &[]),
    ("message_text::Copy", &[]),
    ("message_text::Close", &[]),
    (
        "reactions::Close",
        &[
            "timeline::ShowReactions",
            "timeline::ShowEmoji",
            "timeline::ShowLinks",
            "timeline::ShowReaders",
            "navigator::ShowLatest",
        ],
    ),
    ("reactions::ScrollDown", &[]),
    ("reactions::ScrollUp", &[]),
    ("topic::Close", &["timeline::ShowTopic"]),
    ("topic::ScrollDown", &[]),
    ("topic::ScrollUp", &[]),
    ("pooled_row::Continue", &[]),
    ("pooled_row::Cancel", &[]),
    ("delete_message::Confirm", &[]),
    ("delete_message::Cancel", &[]),
    ("send_as::Confirm", &[]),
    ("send_as::Cancel", &[]),
    ("long_message::SendAsFile", &[]),
    ("long_message::SendAsMessage", &[]),
    ("long_message::ToggleRemember", &[]),
    ("paste::Confirm", &[]),
    ("paste::Cancel", &[]),
    ("link::Confirm", &[]),
    ("link::Copy", &[]),
    ("link::Cancel", &[]),
    ("link::OpenWith", &[]),
    ("link::NextBrowser", &[]),
    ("link::PrevBrowser", &[]),
    ("link::ToggleRemember", &[]),
    ("link::NextScope", &[]),
    ("link::ChooseAnother", &[]),
    ("delete_messages::Confirm", &[]),
    ("delete_messages::Cancel", &[]),
    ("delete_messages::StopReading", &[]),
    ("knock::Confirm", &[]),
    ("sharing_history::Confirm", &[]),
    ("sharing_history::Cancel", &[]),
    ("knock::Cancel", &[]),
    ("knock::FocusReason", &[]),
    ("knock::LeaveReason", &[]),
    ("moderate::Confirm", &[]),
    ("moderate::Cancel", &[]),
    ("moderate::FocusField", &[]),
    ("moderate::LeaveField", &[]),
    ("moderate::NextRole", &[]),
    ("moderate::PrevRole", &[]),
    ("moderate::WithoutHistory", &[]),
    ("moderate::ToggleSpaceRooms", &[]),
    ("moderate::NextDelete", &[]),
    ("moderate::PrevDelete", &[]),
    ("share_ahead::ToggleAll", &[]),
    ("share_ahead::ShowRooms", &[]),
    ("share_ahead::NextRoom", &[]),
    ("share_ahead::PrevRoom", &[]),
    ("share_ahead::NextChoice", &[]),
    ("share_ahead::PrevChoice", &[]),
    ("share_ahead::ToggleRoom", &[]),
    ("manage::SelectNext", &[]),
    ("manage::SelectPrev", &[]),
    ("manage::NextSection", &[]),
    ("manage::PrevSection", &[]),
    ("manage::NextValue", &[]),
    ("manage::PrevValue", &[]),
    ("manage::Edit", &[]),
    ("manage::LeaveField", &[]),
    ("manage::SetNumber", &[]),
    ("manage::AddAddress", &[]),
    ("manage::ShutOut", &[]),
    ("manage::LetIn", &[]),
    ("manage::Confirm", &[]),
    ("manage::Cancel", &[]),
    ("manage::NextVersion", &[]),
    ("manage::PrevVersion", &[]),
    ("manage::ToggleCreators", &[]),
    ("manage::ToggleInvite", &[]),
    ("manage::ToggleSpaces", &[]),
    ("several::SelectNext", &[]),
    ("several::SelectPrev", &[]),
    ("several::NextSection", &[]),
    ("several::PrevSection", &[]),
    ("several::NextValue", &[]),
    ("several::PrevValue", &[]),
    ("several::Write", &[]),
    ("several::Apply", &[]),
    ("several::LeaveField", &[]),
    ("several::Mark", &[]),
    ("members::SelectNext", &[]),
    ("members::SelectPrev", &[]),
    ("members::ClearFilter", &[]),
    ("members::LeaveFilter", &[]),
    ("members::LeaveSidebar", &[]),
    ("room::StartDm", &[]),
    ("room::CancelStartDm", &[]),
    ("invite_dialog::Send", &[]),
    ("invite_dialog::SelectNext", &[]),
    ("invite_dialog::SelectPrev", &[]),
    ("invite_dialog::Cancel", &[]),
    ("invite_dialog::NextField", &[]),
    ("report_dialog::Send", &[]),
    ("report_dialog::Cancel", &[]),
    ("broadcast::SelectNext", &[]),
    ("broadcast::SelectPrev", &[]),
    ("broadcast::Toggle", &[]),
    ("broadcast::ToggleBack", &[]),
    ("broadcast::Fold", &[]),
    ("broadcast::Unfold", &[]),
    ("broadcast::ToggleMatches", &[]),
    ("broadcast::Clear", &[]),
    ("broadcast::Send", &[]),
    ("broadcast::Cancel", &[]),
    ("broadcast::Confirm", &[]),
    ("broadcast::Decline", &[]),
    ("broadcast::CheckRelation", &[]),
    ("button_form::Next", &[]),
    ("button_form::Previous", &[]),
    ("button_form::NextChoice", &[]),
    ("button_form::PreviousChoice", &[]),
    ("button_form::Send", &[]),
    ("button_form::Cancel", &[]),
    ("poll_dialog::Next", &[]),
    ("poll_dialog::Previous", &[]),
    ("poll_dialog::RemoveAnswer", &[]),
    ("poll_dialog::MoveAnswerUp", &[]),
    ("poll_dialog::MoveAnswerDown", &[]),
    ("poll_dialog::ToggleSeveral", &[]),
    ("poll_dialog::MoreSelections", &[]),
    ("poll_dialog::FewerSelections", &[]),
    ("poll_dialog::ToggleDisclosed", &[]),
    ("poll_dialog::Send", &[]),
    ("poll_dialog::Cancel", &[]),
    ("poll_dialog::Discard", &[]),
    ("attachment_review::Send", &[]),
    ("attachment_review::SendToRooms", &[]),
    ("attachment_review::Cancel", &[]),
    ("attachment_review::NameByType", &[]),
    ("attachment_review::NameRandom", &[]),
    ("attachment_review::NameHash", &[]),
    ("attachment_review::NameOriginal", &[]),
    ("attachment_review::NextName", &[]),
    ("attachment_review::ToggleOriginalQuality", &[]),
    ("attachment_review::ConfirmFindings", &[]),
    ("attachment_review::MakeCopy", &[]),
    ("attachment_review::PlayPicture", &[]),
    ("attachment_review::ToggleReplyBell", &[]),
    ("attachment_review::NextControl", &[]),
    ("attachment_review::PrevControl", &[]),
    ("attachment_review::PressControl", &[]),
    ("account_manager::SelectNext", &[]),
    ("account_manager::SelectPrev", &[]),
    ("add_account::NextField", &[]),
    ("add_account::PrevField", &[]),
    ("add_account::ToggleHomeserver", &[]),
    ("add_account::NextConnection", &[]),
    ("add_account::Submit", &[]),
    ("add_account::SubmitBrowser", &[]),
    ("add_account::UseOAuth", &[]),
    ("add_account::OpenPage", &[]),
    ("add_account::CopyPage", &[]),
    ("add_account::Answer", &[]),
    ("add_account::Cancel", &[]),
    ("account_removal::Confirm", &[]),
    ("account_removal::ConfirmKeyLoss", &[]),
    ("account_removal::SetUpRecoveryFirst", &[]),
    ("account_removal::ExportKeysFirst", &[]),
    ("account_removal::Cancel", &[]),
    ("account::Edit", &["workspace::OpenAccountManager"]),
    ("account_manager::RemoveAccount", &["account::Remove"]),
    ("account_connection::NextConnection", &[]),
    ("account_connection::Submit", &[]),
    ("account_connection::Cancel", &[]),
    ("vpn_exits::PickMullvad", &[]),
    ("vpn_exits::PickIvpn", &[]),
    ("vpn_exits::PickOwn", &[]),
    ("vpn_exits::Close", &[]),
    ("account_devices::SelectNext", &[]),
    ("account_devices::SelectPrev", &[]),
    ("account_devices::Close", &[]),
    ("account_deed::Confirm", &[]),
    ("account_deed::SendPassword", &[]),
    ("account_deed::ToggleErase", &[]),
    ("account_deed::OpenPage", &[]),
    ("account_deed::CopyPage", &[]),
    ("account_deed::ForgetHere", &[]),
    ("account_deed::Cancel", &[]),
    ("device_rename::Continue", &[]),
    ("device_rename::Generate", &[]),
    ("device_rename::Submit", &[]),
    ("device_rename::SendAnyway", &[]),
    ("device_rename::RemoveName", &[]),
    ("device_rename::ConfirmRemoval", &[]),
    ("device_rename::Cancel", &[]),
    ("verification::SelectNext", &[]),
    ("verification::SelectPrev", &[]),
    ("verification::SubmitRecoveryKey", &[]),
    ("verification::CancelRecoveryKey", &[]),
    ("verification::SubmitKeyFile", &[]),
    ("verification::CancelKeyFile", &[]),
    ("verification::ConfirmQuestion", &[]),
    ("verification::CancelQuestion", &[]),
    ("verification::SubmitResetPassword", &[]),
    ("verification::ResetApproved", &[]),
    ("verification::RetryReset", &[]),
    ("verification::CancelReset", &[]),
    ("link_question::Next", &[]),
    ("link_question::Prev", &[]),
    ("link_question::Confirm", &[]),
    ("link_question::ScrollDown", &[]),
    ("link_question::ScrollUp", &[]),
    ("settings_editor::SelectNext", &[]),
    ("settings_editor::SelectPrev", &[]),
    ("settings_editor::SelectFirst", &[]),
    ("settings_editor::SelectLast", &[]),
    ("settings_editor::NextSection", &[]),
    ("settings_editor::PrevSection", &[]),
    ("settings_editor::LeaveSearch", &[]),
    ("settings_editor::ClearSearch", &[]),
    ("settings_editor::Edit", &[]),
    ("settings_editor::Apply", &[]),
    ("settings_editor::Cancel", &[]),
    ("room::ConfirmReset", &[]),
    ("room::CancelReset", &[]),
    ("log::SelectNext", &[]),
    ("log::SelectPrev", &[]),
    ("log::SelectFirst", &[]),
    ("log::ClearFilter", &[]),
    ("log::LeaveFilter", &[]),
    ("log::SortNextColumn", &["log::SortBy"]),
    ("log::ToggleDetail", &[]),
    ("log::NextField", &[]),
    ("log::PrevField", &[]),
    ("log::ApplySessionFilter", &[]),
    ("log::CancelSessionFilter", &[]),
];

/// The actions the palette offers somewhere, by themselves or through one
/// that does the same.
pub(super) fn reached() -> impl Iterator<Item = &'static str> {
    let instead = UNLISTED.iter().filter(|(_, others)| !others.is_empty());
    let offered = ROWS.iter().map(|row| row.name);
    offered.chain(instead.map(|(name, _)| *name))
}

/// Each of kyubi's actions has one place: a row of the catalogue, a reason
/// in [`UNLISTED`], or an exception of the drift test's.
#[gpui::test]
fn every_action_is_offered_or_named_here(cx: &mut TestAppContext) {
    let (_, cx) = workspace_with(cx, KeymapPreset::Kyubi);
    let registered: BTreeSet<&'static str> = cx.update(|_, cx| {
        let names = cx.all_action_names().iter().copied();
        names.filter(|name| drift_tests::is_kyubis(name)).collect()
    });
    let mut places: BTreeMap<&str, usize> = BTreeMap::new();
    let offered = ROWS.iter().map(|row| row.name);
    let unlisted = UNLISTED.iter().map(|(name, _)| *name);
    let excepted = drift_tests::UNREACHED.iter().map(|(name, ..)| *name);
    for name in offered.chain(unlisted).chain(excepted) {
        *places.entry(name).or_default() += 1;
    }
    let without: Vec<_> = registered
        .iter()
        .filter(|name| !places.contains_key(**name))
        .collect();
    assert_eq!(without, Vec::<&&str>::new(), "actions with no place");
    let gone: Vec<_> = places
        .keys()
        .filter(|name| !registered.contains(**name))
        .collect();
    assert_eq!(gone, Vec::<&&str>::new(), "places of actions that are gone");
    let twice: Vec<_> = places.iter().filter(|(_, n)| **n > 1).collect();
    assert_eq!(
        twice,
        Vec::<(&&str, &usize)>::new(),
        "actions with two places"
    );
}

/// Actions that are not offered and that some presets leave out, each with
/// those presets and what they have instead (D1060).
const LEFT_OUT: &[(&str, &[KeymapPreset], &str)] = {
    const STANDARD: &[KeymapPreset] = &[KeymapPreset::Standard];
    const OTHERS: &[KeymapPreset] = &[KeymapPreset::Kyubi, KeymapPreset::Vim];
    &[
        ("timeline::HalfPageUp", STANDARD, "whole pages"),
        ("timeline::HalfPageDown", STANDARD, "whole pages"),
        ("event::HalfPageUp", STANDARD, "whole pages"),
        ("event::HalfPageDown", STANDARD, "whole pages"),
        ("media_viewer::HalfPageUp", STANDARD, "whole pages"),
        ("media_viewer::HalfPageDown", STANDARD, "whole pages"),
        ("composer::Leave", STANDARD, "up, and ctrl-up"),
        ("network_map::StepNext", STANDARD, "the arrows, by place"),
        ("network_map::StepPrev", STANDARD, "the arrows, by place"),
        ("composer::Cancel", OTHERS, "composer::Leave"),
        ("composer::Up", OTHERS, "composer::Leave, and k in Vim"),
        ("composer::Paste", OTHERS, "the field's paste, once in it"),
    ]
};

/// An action that is never offered is reached without the palette: every
/// preset binds it, or has something else for it, or the catalogue holds
/// what does the same.
#[test]
fn an_action_not_offered_is_reached_otherwise() {
    let mut problems = Vec::new();
    for (name, instead) in UNLISTED {
        for other in *instead {
            if !ROWS.iter().any(|row| row.name == *other) {
                problems.push(format!("{name}: {other} is not offered"));
            }
        }
        for preset in PRESETS {
            let mut bound = crate::keymap::defaults(preset).into_iter();
            let bound = bound.any(|d| d.action.name() == *name);
            let left_out = LEFT_OUT
                .iter()
                .any(|(left, presets, _)| left == name && presets.contains(&preset));
            if instead.is_empty() && bound == left_out {
                problems.push(format!("{name}: bound in {preset:?}: {bound}"));
            }
        }
    }
    assert_eq!(problems, Vec::<String>::new());
}

/// Actions that a key runs in more places than the palette offers them in:
/// the members where they are refused, and the plain copy where it copies
/// what is selected there, which an open palette takes the keys from.
const BOUND_WIDER: &[&str] = &["timeline::ToggleMembers", "timeline::CopyPlain"];

/// The media viewer closes as the palette opens, so the palette is never
/// asked what works in it.
const CLOSED_BY_PALETTE: &str = "MediaViewer && !Input && !link_asking";

/// Whether `when` holds in every context `context` does. GPUI's
/// `is_superset` never takes an alternative inside `context` apart, so a
/// binding of three panels would look wider than a row of the same three.
fn covers(when: &KeyBindingContextPredicate, context: &KeyBindingContextPredicate) -> bool {
    use KeyBindingContextPredicate::{And, Descendant, Or};
    if let Or(one, other) = context {
        return covers(when, one) && covers(when, other);
    }
    if let And(one, other) = when {
        return covers(one, context) && covers(other, context);
    }
    let by_part = match context {
        And(one, other) | Descendant(one, other) => covers(when, one) || covers(when, other),
        _ => false,
    };
    by_part || when.is_superset(context)
}

/// Wherever a key of a preset runs an offered action, the palette offers it
/// too: its predicate holds in every context the binding's does.
#[test]
fn an_action_is_offered_wherever_a_key_runs_it() {
    let mut problems = Vec::new();
    for row in ROWS {
        if row.when.is_empty() {
            continue;
        }
        let when = KeyBindingContextPredicate::parse(row.when).unwrap();
        for preset in PRESETS {
            for binding in crate::keymap::defaults(preset) {
                if binding.action.name() != row.name {
                    continue;
                }
                let context = binding.context;
                let covered = KeyBindingContextPredicate::parse(context)
                    .is_ok_and(|context| covers(&when, &context));
                let wider = context == CLOSED_BY_PALETTE
                    || context == "Workspace" && BOUND_WIDER.contains(&row.name);
                if !covered && !wider {
                    problems.push(format!("{}: bound in {context}", row.name));
                }
            }
        }
    }
    problems.dedup();
    assert_eq!(problems, Vec::<String>::new());
}

/// What the palette offers for a room's message and not for a thread's, and
/// why.
const ROOM_ONLY: [(&str, &str); 2] = [
    ("timeline::ToggleFold", "a thread holds messages alone"),
    (
        "timeline::SelectThreadRoot",
        "threads::SelectRoot, `g r` too",
    ),
];

/// What acts on a room's message acts on a thread's (D1436): the palette
/// offers it in both, and each preset that has a key for it in one has the
/// same key in the other, but for [`ROOM_ONLY`]. It would have found B1840.
#[test]
fn what_acts_on_a_rooms_message_acts_on_a_threads() {
    let eval = |when: &str, panel: &str| {
        let stack = ["Workspace", panel].map(|c| gpui::KeyContext::parse(c).unwrap());
        let when = KeyBindingContextPredicate::parse(when).unwrap();
        when.eval(&stack)
    };
    let mut problems = Vec::new();
    for row in ROWS
        .iter()
        .filter(|row| row.group == crate::palette::catalogue::MESSAGE)
    {
        if ROOM_ONLY.iter().any(|(name, _)| *name == row.name) {
            continue;
        }
        for state in ["", " ticked", " confirming"] {
            let [room, thread] = ["Timeline", "ThreadPanel"].map(|panel| format!("{panel}{state}"));
            if eval(row.when, &room) != eval(row.when, &thread) {
                problems.push(format!("{}: offered in one of {room}, {thread}", row.name));
            }
            for preset in PRESETS {
                let keys = |panel: &str| -> BTreeSet<&'static str> {
                    let bound = crate::keymap::defaults(preset).into_iter();
                    let here = bound.filter(|d| d.action.name() == row.name);
                    here.filter(|d| eval(d.context, panel))
                        .map(|d| d.keystrokes)
                        .collect()
                };
                let (in_room, in_thread) = (keys(&room), keys(&thread));
                if in_room != in_thread {
                    let name = row.name;
                    problems.push(format!("{name} in {preset:?}: {in_room:?}, {in_thread:?}"));
                }
            }
        }
    }
    assert_eq!(problems, Vec::<String>::new());
}

/// What the offered actions are chosen from, one state for each kind of
/// panel the catalogue has actions for.
#[derive(Clone, Copy, Debug)]
enum From {
    /// The window as it opens, with no account.
    NoAccount,
    /// A room open, its newest message selected.
    Message,
    /// The same of a thread.
    Thread,
    /// The composer.
    Composer,
    /// A room open with its member list focused.
    Members,
    /// What a room is set to.
    Manage,
    Navigator,
    SeveralRooms,
    Accounts,
    Settings,
    Log,
    /// One of two groups side by side, with two tabs.
    Split,
    /// The settings, moved to the right dock.
    Dock,
}

/// An account actor that counts what it is asked, and answers only what
/// notifies and what a room sets.
struct Counting {
    acct: AcctId,
    asked: Arc<AtomicUsize>,
}

impl AccountHandle for Counting {
    fn shared_room(&self, room: RoomKey) -> Option<u64> {
        Some(room.0)
    }

    fn shared_user(&self, user: UserKey) -> Option<u64> {
        Some(user.0)
    }

    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        // "Does this notify?" opens nothing before it is answered.
        match command {
            Command::Quiet(QuietCommand::Message { done, .. }) => {
                let _answered = done.send(Some(MessageNotifies {
                    event: None,
                    own: false,
                    rule: PushRule::Notifies,
                    level: None,
                    everyone: None,
                }));
            }
            Command::Quiet(QuietCommand::Room { done, .. }) => {
                let _answered = done.send(Some(RoomNotifies {
                    push: RoomPush::Every,
                    level: None,
                    settings: None,
                }));
            }
            Command::ReportRoomSettings { done, .. } | Command::ChangeRoomSettings { done, .. } => {
                let _answered = done.send(Ok(()));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A window with focus where `from` says. Except for
/// [`From::NoAccount`] it has two accounts, the first with a space, three
/// rooms and messages in two of them.
fn window_at(
    from: From,
    cx: &mut TestAppContext,
) -> (Entity<Workspace>, Arc<AtomicUsize>, &mut VisualTestContext) {
    static CASE: AtomicU64 = AtomicU64::new(0);
    // Apart from the walk's own directories, which count from 1.
    let case = u64::MAX - CASE.fetch_add(1, Ordering::SeqCst);
    let ring = LogRing::default();
    for n in 1..=2 {
        ring.push(record(n));
    }
    cx.update(|cx| {
        cx.set_global(SettingsGlobal(settings(case)));
        cx.set_global(LogRingGlobal(ring));
    });
    let asked = Arc::new(AtomicUsize::new(0));
    let accounts = if matches!(from, From::NoAccount) {
        0
    } else {
        2
    };
    let handles = (0..accounts)
        .map(|_| {
            Arc::new(Counting {
                acct: AcctId::new_random(),
                asked: Arc::clone(&asked),
            }) as Arc<dyn AccountHandle>
        })
        .collect();
    let (workspace, cx) = workspace_in(cx, handles, KeymapPreset::Kyubi);
    workspace.update(cx, |ws, cx| {
        ws.spelling.system = b"en-US".to_vec();
        for account in &mut ws.accounts {
            fill(account);
            account.strip.push_back(SpaceTab {
                space: RoomKey(9),
                name: "Garden".to_owned(),
                face: Face::default(),
            });
            for row in account.timelines.values_mut().flat_map(|t| t.iter_mut()) {
                row.reactions.push(Reaction {
                    key: "\u{1f44d}".to_owned(),
                    count: 1,
                    own: false,
                    people: Vec::new(),
                    image: None,
                });
            }
        }
        cx.notify();
    });
    cx.run_until_parked();
    let room = matches!(
        from,
        From::Message | From::Thread | From::Composer | From::Members | From::Manage
    );
    if room {
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        });
        cx.run_until_parked();
        cx.dispatch_action(SelectNewestRow);
    }
    match from {
        From::NoAccount | From::Message => {}
        From::Thread => open_thread(&workspace, cx),
        From::Composer => cx.dispatch_action(FocusComposer),
        From::Members => cx.dispatch_action(super::members_actions::FocusMembers),
        From::Manage => cx.dispatch_action(super::manage_actions::Open),
        From::Navigator => cx.dispatch_action(actions::OpenNavigator),
        From::SeveralRooms => {
            cx.dispatch_action(actions::OpenNavigator);
            cx.run_until_parked();
            cx.dispatch_action(crate::accounts::navigator::MarkAll);
            cx.dispatch_action(super::manage_actions::Open);
        }
        From::Accounts => cx.dispatch_action(actions::OpenAccountManager),
        From::Settings => cx.dispatch_action(actions::OpenSettings),
        From::Log => cx.dispatch_action(actions::OpenLog),
        From::Split => {
            cx.dispatch_action(actions::OpenSettings);
            cx.run_until_parked();
            cx.dispatch_action(actions::SplitRight);
            cx.run_until_parked();
            cx.dispatch_action(actions::OpenAccountManager);
            cx.run_until_parked();
            cx.dispatch_action(actions::NewTab);
        }
        From::Dock => {
            cx.dispatch_action(actions::OpenSettings);
            cx.run_until_parked();
            let region = actions::RegionArg::Right;
            cx.dispatch_action(actions::MoveToRegion { region });
        }
    }
    cx.run_until_parked();
    (workspace, asked, cx)
}

/// Opens a thread with the open room's messages, the newest selected.
fn open_thread(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let (room, thread) = (RoomKey(1), ThreadKey(7));
    let newest = workspace.update_in(cx, |ws, window, cx| {
        let values = ws.accounts[0].timelines[&room].clone();
        let newest = values.iter().map(|row| row.key.0).max();
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, room, thread, window, cx);
        let diffs = vec![VectorDiff::Reset { values }];
        let event = ThreadEvent::Timeline {
            room,
            thread,
            diffs,
        };
        ws.threads.apply(0, event);
        cx.notify();
        newest
    });
    cx.run_until_parked();
    let row = newest.expect("the room has messages");
    cx.dispatch_action(super::threads::actions::SelectRow { row });
}

/// Opens the palette and gives its entries' IDs.
fn open_palette(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    cx.dispatch_action(actions::palette::Open);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let palette = workspace.read(cx).palette.as_ref();
        palette.expect("the palette is open").read(cx).shown_ids()
    })
}

/// Everything an action can change that the user sees, or asks an actor
/// for.
fn seen(workspace: &Entity<Workspace>, asked: &AtomicUsize, cx: &mut VisualTestContext) -> String {
    let asked = asked.load(Ordering::SeqCst);
    let prompted = cx.did_prompt_for_paths();
    cx.update(|window, cx| {
        let ws = workspace.read(cx);
        format!(
            "{:?} {:?} {:?} {:?} {} {asked} {prompted}",
            ws.snapshot(cx),
            ws.status,
            ws.notice,
            window.focused(cx),
            window.is_fullscreen(),
        )
    })
}

/// Refusals that say what the workspace knows only by trying, or that come
/// from the fixture.
const REFUSED: &[(&str, &str)] = &[
    ("workspace::ReopenClosed", "the core tells only by trying"),
    ("workspace::JumpBack", "the core tells only by trying"),
    ("workspace::JumpForward", "the core tells only by trying"),
    (
        "timeline::CopyPermalink",
        "the fixture's actor answers nothing",
    ),
    ("composer::PastePlain", "the fixture's clipboard is empty"),
    (
        "notifications::Levels.0",
        "the fixture has no report of a room's settings; `quiet_tests` has",
    ),
    (
        "notifications::SetRoomMentions.0",
        "the fixture has no report of a room's settings; `quiet_tests` has",
    ),
    (
        "account::Pause.0",
        "the fixture has no account manager; `pausing_tests` has",
    ),
    (
        "account::Pause.1",
        "the fixture has no account manager; `pausing_tests` has",
    ),
];

/// Entries that say or show nothing here, each with the reason.
const SILENT: &[(&str, &str)] = &[("app::Quit", "ends the program")];

/// Runs shard `shard` of `total` entries the palette offers at `from`, each in
/// a window of its own, and gives those after which nothing is different and
/// nothing is said, and those that are refused. Sharding keeps every single
/// test under ~15 s so nextest parallelizes cleanly across runners.
fn run_slice(from: From, shard: usize, total: usize) -> (Vec<String>, Vec<String>) {
    let mut app = TestAppContext::single();
    let ids = {
        let (workspace, _, cx) = window_at(from, &mut app);
        open_palette(&workspace, cx)
    };
    let (mut nothing, mut refused) = (Vec::new(), Vec::new());
    for (idx, id) in ids.into_iter().enumerate() {
        if idx % total != shard {
            continue;
        }
        if SILENT.iter().any(|(name, _)| id.ends_with(name)) {
            continue;
        }
        let mut app = TestAppContext::single();
        let (workspace, asked, cx) = window_at(from, &mut app);
        let before = seen(&workspace, &asked, cx);
        open_palette(&workspace, cx);
        let palette = cx.update(|_, cx| workspace.read(cx).palette.clone());
        let palette = palette.expect("the palette is open");
        let ran = palette.update_in(cx, |p, window, cx| p.run_id(&id, window, cx));
        assert!(ran, "{from:?}: {id} is offered again");
        cx.run_until_parked();
        let said = cx.update(|_, cx| {
            let status = workspace.read(cx).status.as_ref();
            status.map(|s| s.text().to_string())
        });
        if seen(&workspace, &asked, cx) == before {
            nothing.push(id);
        } else if let Some(said) = said.filter(|s| s.starts_with("Refused"))
            && !REFUSED.iter().any(|(name, _)| id.ends_with(name))
        {
            refused.push(format!("{id}: {said}"));
        }
    }
    (nothing, refused)
}

macro_rules! every_entry_does_something {
    ($($name:ident: $from:expr;)*) => {$(
        mod $name {
            use super::{From, run_slice};

            #[test]
            fn part_1() {
                let (nothing, refused) = run_slice($from, 0, 4);
                assert_eq!((nothing, refused), (Vec::new(), Vec::new()), "{:?} (1/4)", $from);
            }
            #[test]
            fn part_2() {
                let (nothing, refused) = run_slice($from, 1, 4);
                assert_eq!((nothing, refused), (Vec::new(), Vec::new()), "{:?} (2/4)", $from);
            }
            #[test]
            fn part_3() {
                let (nothing, refused) = run_slice($from, 2, 4);
                assert_eq!((nothing, refused), (Vec::new(), Vec::new()), "{:?} (3/4)", $from);
            }
            #[test]
            fn part_4() {
                let (nothing, refused) = run_slice($from, 3, 4);
                assert_eq!((nothing, refused), (Vec::new(), Vec::new()), "{:?} (4/4)", $from);
            }
        }
    )*};
}

every_entry_does_something! {
    every_entry_does_something_without_an_account: From::NoAccount;
    every_entry_does_something_from_a_message: From::Message;
    every_entry_does_something_from_a_thread: From::Thread;
    every_entry_does_something_from_the_composer: From::Composer;
    every_entry_does_something_from_the_members: From::Members;
    every_entry_does_something_from_the_manage_view: From::Manage;
    every_entry_does_something_from_the_navigator: From::Navigator;
    every_entry_does_something_from_several_rooms: From::SeveralRooms;
    every_entry_does_something_from_the_accounts: From::Accounts;
    every_entry_does_something_from_the_settings: From::Settings;
    every_entry_does_something_from_the_log: From::Log;
    every_entry_does_something_from_a_split: From::Split;
    every_entry_does_something_from_a_dock: From::Dock;
}

/// The entries' titles as the accessibility tree has them, in the
/// palette's order for `query`.
fn titles(workspace: &Entity<Workspace>, query: &str, cx: &mut VisualTestContext) -> Vec<String> {
    open_palette(workspace, cx);
    cx.simulate_input(query);
    cx.run_until_parked();
    let titles = cx.update(|_, cx| {
        let palette = workspace.read(cx).palette.as_ref();
        palette
            .expect("the palette is open")
            .read(cx)
            .shown_titles()
    });
    cx.dispatch_action(actions::palette::Close);
    cx.run_until_parked();
    titles
}

/// With nothing typed the list begins with what a newcomer looks for, in
/// plain words, wherever focus is; and a few letters find each.
#[gpui::test]
fn the_first_entries_are_the_ones_everyone_needs(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    let all = titles(&workspace, "", cx);
    let first: Vec<&str> = all.iter().take(11).map(String::as_str).collect();
    assert_eq!(
        first,
        [
            "Go to a room, a space or a view",
            "Open settings",
            "Open a new tab",
            "Create or join a room or space",
            "Open accounts",
            "Add an account",
            "Show or hide the navigator",
            "Turn do not disturb on or off",
            "Do not disturb for 30 minutes",
            "Do not disturb for an hour",
            "Do not disturb for 8 hours",
        ]
    );
    for (query, found) in [
        ("settings", "Open settings"),
        ("preferences", "Open settings"),
        ("dark", "Use the dark theme"),
        ("log out", "Open accounts"),
        ("reply", "Reply to the selected message"),
        ("quit", "Quit Kyubi"),
        ("open_settings", "Open settings"),
        ("OpenSettings", "Open settings"),
        ("workspace::OpenSettings", "Open settings"),
        ("open l", "Open the log"),
        ("close", "Close this tab"),
        // A slip of the finger.
        ("setings", "Open settings"),
    ] {
        let best = titles(&workspace, query, cx).into_iter().next();
        assert_eq!(best.unwrap_or_default(), found, "for {query:?}");
    }
}

/// The owner's report of 2026-12-23 (B550): `logs` listed two commands before
/// "Open the log", and eight after it that only had the letters. What is
/// listed has the word in its title, and then among the words that find it.
#[gpui::test]
fn a_word_lists_only_the_commands_that_have_it(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    assert_eq!(
        titles(&workspace, "logs", cx),
        [
            "Open the log",
            "Show or hide the log",
            "Hide the log button in the status bar",
            "Open accounts",
            "Add an account"
        ]
    );
    // Not each command whose action is `workspace::`.
    let found = titles(&workspace, "space", cx);
    assert!(found.contains(&"Create or join a room or space".to_owned()));
    assert!(!found.contains(&"Open the log".to_owned()), "{found:?}");
}

/// What a word is: white space and punctuation part words, an apostrophe does
/// not, and letters of any script, their marks and symbols stay.
#[test]
fn a_text_is_cut_into_words() {
    let words = |text: &str| -> Vec<String> {
        crate::palette::words_of(text)
            .into_iter()
            .map(|word| word.into_iter().filter_map(char::from_u32).collect())
            .collect()
    };
    for (text, cut) in [
        ("Open the log", vec!["open", "the", "log"]),
        ("  the room's\u{2019} own  ", vec!["the", "rooms", "own"]),
        (
            "tab_group::Close, 100 %",
            vec!["tab", "group", "close", "100"],
        ),
        ("\u{201c}Caf\u{e9}\u{201d}\u{2026}", vec!["caf\u{e9}"]),
        ("e\u{301}t\u{e9}", vec!["e\u{301}t\u{e9}"]),
        (
            "\u{96d1}\u{8ac7}\u{3001}\u{90e8}\u{5c4b}",
            vec!["\u{96d1}\u{8ac7}", "\u{90e8}\u{5c4b}"],
        ),
        (
            "React with \u{1f44d}\u{1f3fd}",
            vec!["react", "with", "\u{1f44d}\u{1f3fd}"],
        ),
        (" - ", vec![]),
    ] {
        assert_eq!(words(text), cut, "for {text:?}");
    }
}

/// Accounts, spaces and tabs are offered by name, and only those that are
/// not the one in view.
#[gpui::test]
fn what_can_be_gone_to_is_offered_by_name(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Split, cx);
    let all = titles(&workspace, "", cx);
    let named = |start: &str| -> Vec<&str> {
        let starting = all.iter().filter(|t| t.starts_with(start));
        starting.map(String::as_str).collect()
    };
    assert_eq!(named("Browse"), ["Browse the rooms of Account 2"]);
    assert_eq!(
        named("Show the"),
        [
            "Show the unread messages in the inbox",
            "Show the invitations in the inbox",
            "Show the space Garden",
            "Show the direct messages",
            "Show the reports of freezes and crashes",
        ]
    );
    assert_eq!(named("Go to group"), ["Go to group 1", "Go to group 2"]);
}

/// Choosing an account shows it: the navigator comes back where it was
/// hidden, and browses that account.
#[gpui::test]
fn browsing_an_account_shows_the_navigator(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    let side = actions::Side::Left;
    cx.dispatch_action(actions::ToggleDock { side });
    cx.run_until_parked();
    let seen = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            (ws.layout.dock_visibility(Region::Left), ws.nav.account)
        })
    };
    assert_eq!(seen(cx), (Visibility::Hidden, 0));
    cx.dispatch_action(BrowseAccount { account: 2 });
    cx.run_until_parked();
    assert_eq!(seen(cx), (Visibility::Shown, 1));
}

/// The theme entries save the mode and draw in it at once.
#[gpui::test]
fn a_theme_entry_saves_the_mode_and_draws_in_it(cx: &mut TestAppContext) {
    use actions::appearance::{Mode, SetMode};
    let (workspace, _, cx) = window_at(From::Message, cx);
    // Over a mode the window's profile has already (D145), which one saved
    // for all profiles would not change.
    cx.update(|_, cx| {
        cx.update_global::<SettingsGlobal, _>(|settings, _| {
            settings.0.write(&SettingsEdit {
                target: Target::Profile(kyubi_core::settings::DEFAULT_PROFILE.to_owned()),
                condition: None,
                key: "appearance.colours.mode".to_owned(),
                op: EditOp::Set("dark".into()),
            })
        })
        .expect("the profile's mode is written");
    });
    for (mode, drawn) in [
        (Mode::Light, ThemeMode::Light),
        (Mode::Dark, ThemeMode::Dark),
        (Mode::Light, ThemeMode::Light),
    ] {
        cx.dispatch_action(SetMode { mode });
        cx.run_until_parked();
        assert_eq!(cx.update(|_, cx| workspace.read(cx).mode), drawn);
    }
}

/// The palette offers the contrast that is not in use; it saves the setting
/// and the whole window is drawn in it, light or dark as before (D400).
#[gpui::test]
fn the_contrast_entry_saves_it_and_draws_in_it(cx: &mut TestAppContext) {
    use actions::appearance::{Contrast, SetContrast};
    let (workspace, _, cx) = window_at(From::Message, cx);
    let offered = |cx: &mut VisualTestContext| -> bool {
        let shown = open_palette(&workspace, cx);
        assert_eq!(
            shown
                .iter()
                .filter(|e| e.contains("appearance::SetContrast"))
                .count(),
            2,
            "one of the two, and the system's"
        );
        let high = cx.update(|_, cx| workspace.read(cx).tokens.high_contrast);
        cx.dispatch_action(actions::palette::Close);
        cx.run_until_parked();
        high
    };
    let before = cx.update(|_, cx| workspace.read(cx).mode);
    assert!(!offered(cx));
    for (contrast, high) in [(Contrast::High, true), (Contrast::Normal, false)] {
        cx.dispatch_action(SetContrast { contrast });
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            assert_eq!((ws.mode, ws.tokens.high_contrast), (before, high));
            let which_key = ws.which_key.read(cx);
            assert_eq!(which_key.tokens().surface, ws.tokens.surface);
        });
        assert_eq!(offered(cx), high);
    }
}

/// The palette offers the themes that are not chosen. One of them is saved
/// for the window's profile and drawn at once, under the user's own colours,
/// and the way back is offered with it (D880).
#[gpui::test]
fn a_theme_is_chosen_from_the_palette(cx: &mut TestAppContext) {
    use actions::appearance::{RemoveOwnColours, SelectTheme, UseKyubiTheme};
    use kyubi_core::rich_text::Rgb;
    use kyubi_settings::theme::Token;

    use crate::theme::library::{KYUBI, Wish, bundled};

    let (workspace, _, cx) = window_at(From::Message, cx);
    let offered = |cx: &mut VisualTestContext| -> Vec<String> {
        let ids = open_palette(&workspace, cx);
        cx.dispatch_action(actions::palette::Close);
        cx.run_until_parked();
        let ids = ids.into_iter();
        ids.filter_map(|id| Some(id.split_once("appearance::")?.1.to_owned()))
            .filter(|id| id.contains("Theme") || id.contains("Colours"))
            .collect()
    };
    let link = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| crate::theme::to_rgb(workspace.read(cx).tokens.link))
    };
    let said = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            workspace
                .read(cx)
                .status
                .as_ref()
                .map(|s| s.text().to_string())
        })
    };
    let look = cx.update(|_, cx| crate::theme::Look::from(workspace.read(cx).mode));
    let of = |theme: &str| {
        bundled()
            .colours(&Wish::only(theme), look)
            .0
            .of(Token::Link)
    };

    let themes = |ids: &[String]| ids.iter().filter(|id| id.contains("SelectTheme")).count();
    let before = offered(cx);
    assert_eq!(themes(&before), bundled().listed().len() - 1);
    assert!(!before.iter().any(|id| id.contains("UseKyubiTheme")));
    assert!(!before.iter().any(|id| id.contains("RemoveOwnColours")));

    let select = |theme: &str| SelectTheme {
        theme: theme.to_owned(),
    };
    cx.dispatch_action(select("nord"));
    cx.run_until_parked();
    assert_eq!(link(cx), of("nord"));
    assert_eq!(said(cx).as_deref(), Some("Using the theme Nord"));
    let after = offered(cx);
    assert_eq!(themes(&after), themes(&before));
    assert!(after.iter().any(|id| id.contains("UseKyubiTheme")));

    // The user's own colour is over it, in this look and in no other.
    let own = |mode: &str| SettingsEdit {
        target: Target::Profile(kyubi_core::settings::DEFAULT_PROFILE.to_owned()),
        condition: None,
        key: format!("appearance.custom.{mode}"),
        op: EditOp::Set(serde_json::json!({ "link": "#010203" })),
    };
    cx.update(|_, cx| {
        cx.update_global::<SettingsGlobal, _>(|settings, _| {
            settings.0.write(&own("light"))?;
            settings.0.write(&own("dark"))
        })
        .expect("the colours are written");
    });
    cx.dispatch_action(select("gruvbox"));
    cx.run_until_parked();
    let mine = Rgb {
        red: 1,
        green: 2,
        blue: 3,
    };
    assert_eq!(link(cx), mine);
    assert!(offered(cx).iter().any(|id| id.contains("RemoveOwnColours")));
    cx.dispatch_action(RemoveOwnColours);
    cx.run_until_parked();
    assert_eq!(link(cx), of("gruvbox"));

    cx.dispatch_action(select("not_there"));
    cx.run_until_parked();
    assert_eq!(
        said(cx).as_deref(),
        Some("Refused: there is no theme called not_there")
    );
    assert_eq!(link(cx), of("gruvbox"));
    cx.dispatch_action(UseKyubiTheme);
    cx.run_until_parked();
    assert_eq!(link(cx), of(KYUBI));
}

/// A theme that the settings name and that is not there is told once, and
/// the window is drawn in Kyubi's own colours (D881).
#[gpui::test]
fn a_theme_that_is_gone_is_told(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    let text = |cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            (crate::theme::to_rgb(ws.tokens.text), ws.mode)
        })
    };
    let (before, _) = text(cx);
    let write = |theme: &str| SettingsEdit {
        target: Target::Profile(kyubi_core::settings::DEFAULT_PROFILE.to_owned()),
        condition: None,
        key: "appearance.colours.theme".to_owned(),
        op: EditOp::Set(theme.into()),
    };
    cx.update(|_, cx| {
        cx.update_global::<SettingsGlobal, _>(|settings, _| settings.0.write(&write("gone")))
            .expect("the theme is written");
    });
    workspace.update_in(cx, Workspace::apply_appearance);
    cx.run_until_parked();
    let said = cx.update(|_, cx| {
        let status = workspace.read(cx).status.as_ref();
        status.map(|s| s.text().to_string())
    });
    assert_eq!(said.as_deref(), Some("There is no theme called gone"));
    assert_eq!(text(cx).0, before);
}

/// The overlay of pending keys opens when its delay is over, on the timer's
/// word alone (B346), and keeps the sequence from running out while it is
/// open; its hints go with the sequence.
#[gpui::test]
fn the_pending_keys_are_listed_when_the_delay_is_over(cx: &mut TestAppContext) {
    use std::time::Duration;
    let (workspace, _, cx) = window_at(From::Message, cx);
    let after = |ms: u64, cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).which_key.read(cx).hints())
    };
    assert_eq!(after(400, cx), None, "nothing is pending");
    cx.simulate_keystrokes("g");
    assert_eq!(after(299, cx), None, "too early");
    let hints = after(1, cx).expect("the hints");
    assert!(hints.iter().any(|(key, _)| key == "t"), "{hints:?}");
    assert!(hints.iter().all(|(_, label)| !label.is_empty()));
    assert_eq!(after(5000, cx), Some(hints), "the sequence waits");
    cx.simulate_keystrokes("escape");
    assert_eq!(after(0, cx), None, "the sequence ended");
}

/// The list of pending keys waits as long as `controls.keyboard.which_key_delay`
/// says, at 0 not at all (KT-10).
#[gpui::test]
fn the_pending_keys_wait_as_long_as_the_setting_says(cx: &mut TestAppContext) {
    use std::time::Duration;

    use kyubi_settings::groups::WhichKeyDelay;
    let (workspace, _, cx) = window_at(From::Message, cx);
    let set = |ms: u32, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            cx.update_global::<SettingsGlobal, _>(|settings, _| {
                settings.0.write(&SettingsEdit {
                    target: Target::Profile(kyubi_core::settings::DEFAULT_PROFILE.to_owned()),
                    condition: None,
                    key: "controls.keyboard.which_key_delay".to_owned(),
                    op: EditOp::Set(ms.into()),
                })
            })
            .expect("the delay is written");
        });
        workspace.update_in(cx, Workspace::apply_appearance);
    };
    let shown = |ms: u64, cx: &mut VisualTestContext| {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).which_key.read(cx).hints().is_some())
    };
    set(700, cx);
    cx.simulate_keystrokes("g");
    assert!(!shown(699, cx), "too early");
    assert!(shown(1, cx));
    cx.simulate_keystrokes("escape");
    set(0, cx);
    cx.simulate_keystrokes("g");
    assert!(shown(0, cx), "at once");
    let bounded = |ms: u32| WhichKeyDelay::try_from(ms).ok().map(WhichKeyDelay::get);
    assert_eq!((bounded(900), bounded(901)), (Some(900), None));
}

/// Selects the entry `id` of the open palette and runs it.
fn run(workspace: &Entity<Workspace>, id: &str, cx: &mut VisualTestContext) {
    open_palette(workspace, cx);
    let palette = cx.update(|_, cx| workspace.read(cx).palette.clone());
    let palette = palette.expect("the palette is open");
    assert!(
        palette.update_in(cx, |p, window, cx| p.run_id(id, window, cx)),
        "{id} is offered"
    );
    cx.run_until_parked();
}

/// The palette's entries before anything is typed; it is closed again.
fn listed(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Vec<String> {
    let ids = open_palette(workspace, cx);
    cx.dispatch_action(actions::palette::Close);
    cx.run_until_parked();
    ids
}

const DARK: &str = "kyubi.palette.item.appearance::SetMode.0";
const LIGHT: &str = "kyubi.palette.item.appearance::SetMode.1";
const DO_NOT_DISTURB: &str = "kyubi.palette.item.notifications::DoNotDisturb.1";

/// What was run from the palette stands first in it, the latest ahead, each
/// with its own arguments and once, and the others keep their order (D334).
#[gpui::test]
fn what_was_run_lately_is_listed_first(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    let before = listed(&workspace, cx);
    run(&workspace, DARK, cx);
    run(&workspace, DO_NOT_DISTURB, cx);
    run(&workspace, LIGHT, cx);
    run(&workspace, DARK, cx);
    let after = listed(&workspace, cx);
    let first = [DARK, LIGHT, DO_NOT_DISTURB];
    assert_eq!(after[..3], first);
    // The commands said something, which can be dismissed since.
    let others = |ids: &[String]| {
        let others = ids
            .iter()
            .filter(|id| !first.contains(&id.as_str()) && !id.ends_with("::Dismiss"));
        others.cloned().collect::<Vec<_>>()
    };
    assert_eq!(others(&after), others(&before));
}

/// With something typed what fits better stands first, and of the entries
/// that fit equally well the one run lately (D334).
#[gpui::test]
fn a_recent_command_comes_first_only_among_equals(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    let place = |query: &str, title: &str, cx: &mut VisualTestContext| {
        let titles = titles(&workspace, query, cx);
        let at = titles.iter().position(|t| t == title);
        at.unwrap_or_else(|| panic!("{title:?} is found by {query:?}: {titles:?}"))
    };
    let (dark, light) = ("Use the dark theme", "Use the light theme");
    assert!(place("theme", dark, cx) < place("theme", light, cx));
    run(&workspace, LIGHT, cx);
    assert!(place("theme", light, cx) < place("theme", dark, cx));
    assert_eq!(place("dark theme", dark, cx), 0, "it fits better");
}

/// An entry that names an account or a tab by its place is not listed first:
/// the place can be another one's by then. Nor is what a key runs (D334).
#[gpui::test]
fn a_place_or_a_key_is_not_remembered(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    let before = listed(&workspace, cx);
    let account = "kyubi.palette.item.notifications::Mute.1";
    assert!(before.iter().any(|id| id == account), "{before:?}");
    run(&workspace, account, cx);
    cx.dispatch_action(actions::palette::Close);
    cx.dispatch_action(actions::appearance::SetMode {
        mode: actions::appearance::Mode::Dark,
    });
    cx.run_until_parked();
    assert_eq!(listed(&workspace, cx)[0], before[0]);
}

/// Every entry whose action has a number for an argument says that it names
/// something by its place, except those named here.
#[gpui::test]
fn entries_that_count_places_say_so(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Split, cx);
    open_palette(&workspace, cx);
    let (counted, mut unmarked) = cx.update(|_, cx| {
        let palette = workspace.read(cx).palette.as_ref();
        palette.expect("the palette is open").read(cx).counted(cx)
    });
    assert!(counted.contains(&"workspace::FocusGroup"), "{counted:?}");
    assert!(counted.contains(&"tab_group::ActivateTab"), "{counted:?}");
    // Minutes, and a layout by its name.
    unmarked.dedup();
    assert_eq!(
        unmarked,
        ["notifications::DoNotDisturb", "workspace::OpenLayout"]
    );
}

/// `appearance.colours.contrast` follows the system unless it names a contrast
/// (D401): a change of the system's draws the window again, and is nothing
/// to a window that asked for one itself.
#[gpui::test]
fn the_contrast_follows_the_system_until_one_is_chosen(cx: &mut TestAppContext) {
    use actions::appearance::{Contrast, SetContrast};
    use kyubi_core::appearance::OsContrast;
    let (workspace, _, cx) = window_at(From::Message, cx);
    let high = |says: OsContrast, cx: &mut VisualTestContext| {
        cx.update(|_, cx| crate::os_contrast::report(says, cx));
        cx.run_until_parked();
        cx.update(|_, cx| workspace.read(cx).tokens.high_contrast)
    };
    assert!(!high(OsContrast::Unknown, cx));
    assert!(high(OsContrast::High, cx));
    assert!(!high(OsContrast::Normal, cx));
    for (contrast, follows) in [
        (Contrast::Normal, false),
        (Contrast::High, false),
        (Contrast::System, true),
    ] {
        cx.dispatch_action(SetContrast { contrast });
        cx.run_until_parked();
        let (wanted, not_wanted) = (high(OsContrast::High, cx), high(OsContrast::Normal, cx));
        if follows {
            assert_eq!((wanted, not_wanted), (true, false));
        } else {
            let chosen = contrast == Contrast::High;
            assert_eq!((wanted, not_wanted), (chosen, chosen));
        }
    }
}

/// `up` from the first entry goes to the last one of the whole list, which
/// scrolls into view, and `enter` runs it.
#[gpui::test]
fn the_selection_goes_through_the_whole_list(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    let shown = open_palette(&workspace, cx);
    assert!(shown.len() > 40, "{} entries", shown.len());
    assert_eq!(
        shown.last().map(String::as_str),
        Some("kyubi.palette.item.workspace::ResetLayout")
    );
    cx.dispatch_action(actions::palette::SelectPrev);
    cx.run_until_parked();
    let (selected, scrolled) = cx.update(|_, cx| {
        let palette = workspace.read(cx).palette.as_ref();
        palette.expect("the palette is open").read(cx).position()
    });
    assert_eq!(selected, shown.len() - 1);
    assert!(scrolled, "the list scrolled");
    cx.dispatch_action(actions::palette::SelectNext);
    cx.dispatch_action(actions::palette::Confirm);
    cx.run_until_parked();
    let listing = cx.update(|_, cx| {
        let palette = workspace.read(cx).palette.as_ref()?;
        Some(palette.read(cx).listing())
    });
    assert!(listing == Some(Listing::Places), "the quick switcher");
}

/// The palette is as tall as the entries in view, however many it lists,
/// and stands inside a window too short for them (B116).
#[gpui::test]
fn the_palette_is_as_tall_as_what_it_shows(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Message, cx);
    let height = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        let palette = cx.debug_bounds("palette").expect("the palette is drawn");
        let window = cx.update(|window, _| window.viewport_size());
        assert!(
            palette.bottom() <= window.height,
            "{palette:?} in {window:?}"
        );
        palette.size.height
    };
    cx.simulate_resize(gpui::size(px(1200.), px(900.)));
    let shown = open_palette(&workspace, cx);
    assert!(shown.len() > 40, "{} entries", shown.len());
    let every = height(cx);
    assert!(every > px(12. * 28.) && every < px(14.5 * 28.), "{every:?}");
    // Nothing in the catalogue has these letters in this order.
    cx.simulate_input("qxq");
    let none = height(cx);
    assert!(none < px(4. * 28.), "{none:?}");
    cx.dispatch_action(actions::palette::Close);
    cx.simulate_resize(gpui::size(px(1200.), px(300.)));
    open_palette(&workspace, cx);
    height(cx);
}

/// A collapsed group that has focus again is offered back, and only then:
/// collapsing it is offered while it is not.
#[gpui::test]
fn a_collapsed_group_is_offered_back(cx: &mut TestAppContext) {
    let (workspace, _, cx) = window_at(From::Split, cx);
    let (collapse, restore) = ("Collapse this group", "Expand this group again");
    let has = |all: &[String], title: &str| all.iter().any(|t| t == title);
    let all = titles(&workspace, "", cx);
    assert!(has(&all, collapse) && !has(&all, restore), "{all:?}");
    let group = cx.update(|_, cx| workspace.read(cx).layout.focus());
    cx.dispatch_action(actions::Collapse);
    cx.run_until_parked();
    workspace.update_in(cx, |ws, window, cx| {
        ws.edit(window, cx, |l| l.focus_group(group));
    });
    cx.run_until_parked();
    let all = titles(&workspace, "", cx);
    assert!(has(&all, restore) && !has(&all, collapse), "{all:?}");
}
