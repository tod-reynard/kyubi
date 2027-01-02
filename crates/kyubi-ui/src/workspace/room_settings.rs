// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An account's own room settings (D146).
//!
//! `room::OpenSettings` opens the settings editor of one room or space: the
//! focused panel's, the one selected in the navigator, or the space whose
//! tab the navigator shows. The window knows rooms by key only, so what the
//! editor lists is a report the account's actor has the settings store make
//! (`Command::ReportRoomSettings`), made again whenever the settings change,
//! and a change goes to the actor too, which seals it
//! (`Command::ChangeRoomSettings`). `room::ResetSettings` takes away
//! everything the room sets of its own, once the question it puts in that
//! editor is answered with `room::ConfirmReset`.
//!
//! The settings are sealed, so the user cannot repair a file that could not
//! be read: the safest values apply to the account's rooms (D147), the
//! window says so, and `workspace::DiscardUnreadRoomSettings` starts again
//! without them. An account's own settings are sealed too (D620), and
//! `workspace::DiscardUnreadAccountSettings` does the same for those.

use std::collections::{BTreeMap, BTreeSet};

use gpui::{
    AnyElement, BorrowAppContext as _, Context, EntityId, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, StatefulInteractiveElement as _, Styled as _,
    Window, div,
};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::room_settings::{Discarded, RoomSettingsError};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::accounts::Lost;
use kyubi_settings::store::FileId;
use tokio::sync::oneshot;

use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, SettingsOf, Workspace};
use crate::settings::{RoomReports, SettingsGlobal};
use crate::settings_editor::{self, EditorState, Message, RoomWrite, STILL_SAVING, Subject};
use crate::text_edit::Whose;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};
use crate::views::ViewKind;

/// The actions on one room's or space's own settings (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold a bool"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open the settings of the focused panel's room, or of the room or
    /// space selected in the navigator.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = room)]
    pub struct OpenSettings {
        /// Of the space whose tab the navigator shows instead.
        #[serde(default)]
        pub space: bool,
    }

    /// Ask before taking away everything a room or a space sets of its own:
    /// the focused panel's, or the one selected in the navigator.
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = room)]
    pub struct ResetSettings {
        /// Of the space whose tab the navigator shows instead.
        #[serde(default)]
        pub space: bool,
    }

    gpui::actions!(
        room,
        [
            /// Answer the settings editor's question yes: the room uses its
            /// account's settings again.
            ConfirmReset,
            /// Answer the settings editor's question no: nothing changes.
            CancelReset,
        ]
    );
}

/// The question before a room or a space loses its own settings.
const RESET_ASK: &str = "Reset everything that is set for it alone? Other settings then decide, \
                         such as this account's. This cannot be undone.";

/// Said once a room or a space lost its own settings.
const RESET: &str = "Reset: nothing is set for it alone";

/// Said instead where an old plain table still names the room.
const RESET_IN_FILE: &str = "Reset. The account's settings file still sets some settings for it";

/// Said when an account's sealed room settings, or a part of them, are lost.
const LOST: &str = "An account's room settings could not all be read, so the safest values are \
                    in use. The command \u{201c}Discard unread room settings\u{201d} starts \
                    again without them.";

/// Said when nothing is known of an account's own settings.
const LOST_OWN: &str = "The settings of an account could not be read, so the safest values are in \
                        use. The command \u{201c}Discard unread account settings\u{201d} starts \
                        again without them.";

/// Said when an old plain file, which only the user can judge, is in the way.
const OLD_FILE: &str = "An account's old settings file cannot be read, so the safest values are \
                        in use. Repair or delete it: it is in Kyubi's configuration folder, \
                        under \u{201c}accounts\u{201d}.";

/// Said when an old plain file contradicts the sealed settings.
const DISAGREE: &str = "An account's old settings file says something else than its settings in \
                        Kyubi, so the safest values are in use. The command \u{201c}Discard \
                        unread account settings\u{201d} deletes the old file and keeps the \
                        settings in Kyubi.";

/// [`LOST_OWN`] and [`DISAGREE`] in the settings editor of that account, with
/// a button beside them.
const LOST_OWN_HERE: &str = "This account's settings could not be read, so the safest values are \
                             in use.";
const DISAGREE_HERE: &str = "This account's old settings file says something else than its \
                             settings in Kyubi, so the safest values are in use.";

/// Said when plain settings of accounts that are not here were found.
const LEFT_UNKNOWN: &str = "Kyubi's configuration folder holds readable settings of accounts \
                            that are not in Kyubi, such as another computer's or a removed \
                            account's. If you do not need them, delete their folders under \
                            \u{201c}accounts\u{201d}.";

/// Said when an old plain file was a link, of which only the link went.
const LEFT_LINKED: &str = "An account's old settings file was a link. Kyubi took the settings \
                           over, but the file it led to is still there and can be read.";

/// What to say of an account's lost settings.
fn lost_own_text(why: Lost) -> &'static str {
    match why {
        Lost::NotOpened | Lost::InUse | Lost::Sealed => LOST_OWN,
        Lost::OldFile => OLD_FILE,
        Lost::Disagree => DISAGREE,
    }
}

/// The accounts, by `acct-id`, whose sealed room settings could not be read
/// in full.
fn lost(cx: &gpui::App) -> BTreeSet<String> {
    let Some(settings) = cx.try_global::<SettingsGlobal>() else {
        return BTreeSet::new();
    };
    let account = |id: &FileId| match id {
        FileId::Rooms(account) => Some(account.clone()),
        _ => None,
    };
    settings.0.unread_files().filter_map(account).collect()
}

/// The account's answer to a command on a room's settings.
pub(super) type Answer = oneshot::Receiver<Result<(), RoomSettingsError>>;

/// An answer as the editor says it.
pub(super) fn in_words(
    answer: Result<Result<(), RoomSettingsError>, oneshot::error::RecvError>,
) -> Result<(), String> {
    match answer {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(format!("Refused: {e}")),
        Err(_gone) => Err("Refused: the account is not connected".to_owned()),
    }
}

impl Workspace {
    /// The room or space a `room::` settings action is for: with `space`,
    /// the one whose tab the navigator shows.
    pub(super) fn settings_room(&self, space: bool) -> Option<(usize, RoomKey)> {
        let focused = self.layout.focused_panel();
        let account = self.nav.account;
        if space {
            return match self.nav.tab {
                Tab::Space(space) => Some((account, space)),
                _ => None,
            };
        }
        self.panel_room(focused).or_else(|| {
            (self.panel_kind(focused) == PanelKind::View(ViewKind::Navigator))
                .then(|| self.nav_selected())
                .flatten()
                .map(|row| (account, row.room))
        })
    }

    /// `room::OpenSettings`: opens the settings editor of a room or a space,
    /// and says whether it did.
    pub(super) fn open_room_settings(
        &mut self,
        space: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let ticked = if space { None } else { self.ticked_to_set() };
        let chosen = match ticked {
            Some((account, rooms)) => match rooms.as_slice() {
                [] => {
                    self.refuse("Refused: you are in none of the selected rooms", cx);
                    return false;
                }
                [room] => Some((account, *room)),
                _ => {
                    self.open_several(account, rooms, super::several::Side::Mine, window, cx);
                    return true;
                }
            },
            None => self.settings_room(space),
        };
        let Some((account, room)) = chosen else {
            self.refuse("Refused: select a room or a space first", cx);
            return false;
        };
        if self.accounts.get(account).is_none_or(|a| a.removed) {
            self.refuse("Refused: no such account", cx);
            return false;
        }
        let of = SettingsOf::Room(account, room);
        self.open_editor(of, window, cx);
        let opened = self.layout.focused_panel();
        self.panel_kind(opened) == PanelKind::Settings(of)
    }

    /// Asks the account of settings editor `panel` for what the editor of a
    /// room lists, and draws it once it is there.
    pub(super) fn report_room(&mut self, panel: u64, of: SettingsOf, cx: &mut Context<'_, Self>) {
        let SettingsOf::Room(account, room) = of else {
            return;
        };
        let Some(asker) = self.editors.get(&panel).map(EditorState::id) else {
            return;
        };
        let answer = self.ask_room(account, |done| Command::ReportRoomSettings { room, done });
        cx.spawn(async move |this, cx| {
            let answer = in_words(answer.await);
            let _updated = this.update(cx, |ws, cx| {
                if let (Err(why), Some(editor)) = (answer, ws.asker(panel, asker)) {
                    editor.fail(None, why);
                }
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The editor that asked an account something, unless it closed since:
    /// its panel's number may be another editor's by now.
    fn asker(&mut self, panel: u64, asker: EntityId) -> Option<&mut EditorState> {
        self.editors.get_mut(&panel).filter(|e| e.id() == asker)
    }

    /// The settings changed: what the open editors of rooms list is asked
    /// for again.
    pub(super) fn report_rooms(&mut self, cx: &mut Context<'_, Self>) {
        for panel in self.layout.panels() {
            if let PanelKind::Settings(of) = self.panel_kind(panel)
                && self.editors.contains_key(&panel.raw())
            {
                self.report_room(panel.raw(), of, cx);
            }
        }
    }

    /// Drops the reports of rooms that no editor and no page for several
    /// rooms shows.
    pub(super) fn drop_reports(&self, cx: &mut Context<'_, Self>) {
        if !cx.has_global::<RoomReports>() {
            return;
        }
        let shown: Vec<(String, RoomKey)> = self
            .layout
            .panels()
            .into_iter()
            .filter(|panel| self.editors.contains_key(&panel.raw()))
            .filter_map(|panel| match self.panel_kind(panel) {
                PanelKind::Settings(SettingsOf::Room(a, room)) => {
                    self.accounts.get(a).map(|m| (m.acct.to_string(), room))
                }
                _ => None,
            })
            .collect();
        let several = |acct: &str, room| {
            let of = |m: &super::AccountModel| m.acct.to_string() == acct;
            let account = self.accounts.iter().position(of);
            account.is_some_and(|account| self.several.holds(account, room))
        };
        cx.global_mut::<RoomReports>().keep(|acct, room| {
            shown.iter().any(|(a, r)| a == acct && *r == room) || several(acct, room)
        });
    }

    /// Sends the account the command that `with` makes, whose answer comes
    /// back.
    pub(super) fn ask_room(
        &self,
        account: usize,
        with: impl FnOnce(oneshot::Sender<Result<(), RoomSettingsError>>) -> Command,
    ) -> Answer {
        let (done, answer) = oneshot::channel();
        if let Some(model) = self.accounts.get(account) {
            // An account that has stopped drops the sender, which the
            // answer says.
            let _stopped = model.handle.command(with(done));
        }
        answer
    }

    /// Has the account make a change to a room's own settings, for settings
    /// editor `panel`.
    pub(super) fn change_room(
        &mut self,
        panel: u64,
        account: usize,
        room: RoomKey,
        asked: RoomWrite,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let RoomWrite { change, saved } = asked;
        let changed = self.ask_room(account, |done| Command::ChangeRoomSettings {
            room,
            changes: vec![change],
            done,
        });
        self.once_changed(panel, (account, room), |_| saved, changed, window, cx);
    }

    /// Says how a change ended, once the editor lists what it did: `saved`
    /// is told whether the account's settings file still sets something for
    /// the room.
    fn once_changed(
        &self,
        panel: u64,
        (account, room): (usize, RoomKey),
        saved: impl FnOnce(bool) -> Message + 'static,
        changed: Answer,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(asker) = self.editors.get(&panel).map(EditorState::id) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = in_words(changed.await);
            let report = this.update(cx, |ws, _| {
                ws.ask_room(account, |done| Command::ReportRoomSettings { room, done })
            });
            if let Ok(report) = report {
                // A report that failed leaves the one before it, and the
                // change is made all the same.
                let _reported = report.await;
            }
            let _updated = this.in_place(cx, |ws, window, cx| {
                let subject = ws.subject(
                    SettingsOf::Room(account, room),
                    settings_editor::Tab::Itself,
                    cx,
                );
                let in_file = matches!(subject, Ok(Subject::Room(report)) if report.in_file());
                if let Some(editor) = ws.asker(panel, asker) {
                    editor.answered(saved(in_file), answer);
                    // The value field may have closed.
                    ws.sync_focus_from(panel, window, cx);
                }
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether settings editor `panel` asks before a room's own settings go.
    pub(super) fn asks_room_reset(&self, panel: u64) -> bool {
        self.editors.get(&panel).is_some_and(|e| e.resetting)
    }

    /// `room::ResetSettings`: opens the room's settings editor, which shows
    /// what would go, and asks there.
    pub(super) fn ask_room_reset(
        &mut self,
        space: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !self.open_room_settings(space, window, cx) {
            return;
        }
        let panel = self.layout.focused_panel().raw();
        if let Some(editor) = self.editors.get_mut(&panel) {
            editor.mode = settings_editor::Mode::Rows;
            editor.message = None;
            editor.resetting = true;
        }
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `room::ConfirmReset` and `room::CancelReset`: answers the focused
    /// settings editor's question.
    pub(super) fn answer_room_reset(
        &mut self,
        yes: bool,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let PanelKind::Settings(SettingsOf::Room(account, room)) = self.panel_kind(panel) else {
            return;
        };
        let Some(editor) = self.editors.get_mut(&panel.raw()) else {
            return;
        };
        if !std::mem::take(&mut editor.resetting) {
            return;
        }
        if yes && !editor.save() {
            editor.fail(None, STILL_SAVING);
        } else if yes {
            let saved = |in_file| Message {
                error: false,
                text: if in_file { RESET_IN_FILE } else { RESET }.to_owned(),
                key: None,
            };
            let reset = self.ask_room(account, |done| Command::ResetRoomSettings { room, done });
            self.once_changed(panel.raw(), (account, room), saved, reset, window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Settings editor `p`'s question, while it waits.
    pub(super) fn render_room_reset(&self, p: u64) -> Option<AnyElement> {
        if !self.asks_room_reset(p) {
            return None;
        }
        let t = &self.tokens;
        let id = format!("kyubi.panel.settings.{p}.reset");
        let yes = Box::new(actions::ConfirmReset);
        let no = Box::new(actions::CancelReset);
        Some(
            div()
                .id(gpui::SharedString::from(id.clone()))
                .role(Role::AlertDialog)
                .aria_label(RESET_ASK)
                .accessibility_id(id.clone())
                .m(scaled(11.))
                .px(scaled(11.))
                .py(spaced(8.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.border)
                .bg(t.overlay)
                .flex()
                .flex_col()
                .gap(scaled(8.))
                .child(RESET_ASK)
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(scaled(8.))
                        .child(self.text_button(p, format!("{id}.confirm"), "Reset", true, yes))
                        .child(self.text_button(p, format!("{id}.cancel"), "Cancel", false, no)),
                )
                .into_any_element(),
        )
    }

    /// What settings editor `p` of `of` says above settings that could not be
    /// read, each with the way to start again.
    pub(super) fn render_lost(&self, p: u64, of: SettingsOf, cx: &gpui::App) -> Vec<AnyElement> {
        let (acct, own) = match self.sealed_text(p, of) {
            Some(Whose::Account(acct)) => {
                let own = self.lost_own(cx).remove(&acct);
                (acct, own)
            }
            Some(Whose::Room(acct, _)) => (acct, None),
            None => return Vec::new(),
        };
        let mut bars = Vec::new();
        if let Some(why) = own {
            let start: Box<dyn gpui::Action> =
                Box::new(crate::actions::DiscardUnreadAccountSettings);
            let (text, button) = match why {
                Lost::NotOpened | Lost::InUse | Lost::Sealed => {
                    (LOST_OWN_HERE, Some(("Start again without them", start)))
                }
                Lost::OldFile => (OLD_FILE, None),
                Lost::Disagree => (DISAGREE_HERE, Some(("Delete the old settings file", start))),
            };
            bars.push(self.lost_bar(p, "own", text.to_owned(), button));
        }
        let rooms = self.lost_here(cx);
        if rooms.contains(&acct) {
            // The button starts again for each of them.
            let whose = match rooms.len() {
                1 => "this account".to_owned(),
                n => format!("{n} accounts, this one among them,"),
            };
            let text = format!(
                "The room settings of {whose} could not all be read, so the safest values are in \
                 use."
            );
            let start = Box::new(crate::actions::DiscardUnreadRoomSettings);
            let button = Some(("Start again without them", start as _));
            bars.push(self.lost_bar(p, "rooms", text, button));
        }
        bars
    }

    fn lost_bar(
        &self,
        p: u64,
        what: &str,
        text: String,
        button: Option<(&'static str, Box<dyn gpui::Action>)>,
    ) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.settings.{p}.lost.{what}");
        let button = button.map(|(label, action)| {
            div().flex().flex_row().child(self.text_button(
                p,
                format!("{id}.discard"),
                label,
                false,
                action,
            ))
        });
        div()
            .id(gpui::SharedString::from(id.clone()))
            .role(Role::Alert)
            .aria_label(text.clone())
            .accessibility_id(id)
            .flex_none()
            .m(scaled(11.))
            .px(scaled(11.))
            .py(scaled(8.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.danger)
            .bg(t.overlay)
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .child(text)
            .children(button)
            .into_any_element()
    }

    /// Those of [`lost`] that are this window's: another profile's are not
    /// mentioned here (D37).
    pub(super) fn lost_here(&self, cx: &gpui::App) -> BTreeSet<String> {
        let mut lost = lost(cx);
        lost.retain(|acct| {
            let mut live = self.accounts.iter().filter(|a| !a.removed);
            live.any(|a| a.acct.to_string() == *acct)
        });
        lost
    }

    /// The window's accounts of whose own settings nothing is known, and why.
    pub(super) fn lost_own(&self, cx: &gpui::App) -> BTreeMap<String, Lost> {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return BTreeMap::new();
        };
        let live = self.accounts.iter().filter(|a| !a.removed);
        let live: BTreeSet<_> = live.map(|a| a.acct.to_string()).collect();
        let known = settings.0.accounts().map(|(acct, _)| acct);
        known
            .filter(|acct| live.contains(*acct))
            .filter_map(|acct| Some((acct.to_owned(), settings.0.account_lost(acct)?)))
            .collect()
    }

    /// Says so when an account's own settings, or those of its rooms, turn
    /// out to be lost, once for each. Its actor reads those of the rooms
    /// after the window opened, so this runs whenever the settings change.
    pub(super) fn say_lost(&mut self, cx: &mut Context<'_, Self>) {
        let (rooms, own) = (self.lost_here(cx), self.lost_own(cx));
        let settings = cx.try_global::<SettingsGlobal>();
        let left = settings.map_or_default(|s| s.0.left_plain());
        let known = std::mem::replace(&mut self.left_plain, left);
        let lost_own = own
            .iter()
            .filter(|(acct, _)| !self.lost_accounts.contains_key(*acct));
        let texts: BTreeSet<&str> = lost_own.map(|(_, why)| lost_own_text(*why)).collect();
        let others = [
            (left.unknown > known.unknown, LEFT_UNKNOWN),
            (left.linked && !known.linked, LEFT_LINKED),
            (!rooms.is_subset(&self.lost_rooms), LOST),
        ];
        // The last one said stands first.
        for (new, text) in others
            .into_iter()
            .chain(texts.into_iter().map(|t| (true, t)))
        {
            if new {
                self.notice = Some(match self.notice.take() {
                    None => StatusLine::failed(text),
                    Some(said) if said.contains(text) => said,
                    Some(said) => StatusLine::failed(format!("{text} {said}")),
                });
                cx.notify();
            }
        }
        self.lost_rooms = rooms;
        self.lost_accounts = own;
    }

    /// `workspace::DiscardUnreadAccountSettings`: sets aside the settings of
    /// the window's accounts that could not be read, so that the profile's
    /// apply again, and deletes old plain files that contradict sealed ones.
    /// Settings that open when they are tried once more stay.
    pub(super) fn discard_lost_own(&mut self, cx: &mut Context<'_, Self>) {
        let lost = self.lost_own(cx);
        if lost.is_empty() {
            self.refuse("Refused: the settings of every account are read", cx);
            return;
        }
        let known = cx.update_global::<SettingsGlobal, _>(|settings, _| {
            lost.keys()
                .map(|acct| settings.0.discard_account(acct))
                .collect::<Vec<_>>()
        });
        self.status = Some(if known.iter().any(Result::is_err) {
            StatusLine::failed("The account settings could not be discarded")
        } else if known.iter().any(|known| matches!(known, Ok(false))) {
            StatusLine::failed(OLD_FILE)
        } else if lost.values().all(|why| *why == Lost::Disagree) {
            "The old settings file was deleted; the settings in Kyubi are in use".into()
        } else {
            "What could not be read of the account settings was set aside".into()
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// `workspace::DiscardUnreadRoomSettings`: sets the room settings that
    /// could not be read aside, for each account of the window, so that its
    /// rooms take the account's values again. Settings that can be read in
    /// full stay, and so do ones that open when they are tried once more.
    pub(super) fn discard_lost_rooms(&mut self, cx: &mut Context<'_, Self>) {
        let lost = lost(cx);
        let mut answers = Vec::new();
        let mut asked = 0_usize;
        for model in self.accounts.iter().filter(|a| !a.removed) {
            if !lost.contains(&model.acct.to_string()) {
                continue;
            }
            asked += 1;
            let (done, answer) = oneshot::channel();
            if model
                .handle
                .command(Command::DiscardRoomSettings { done })
                .is_ok()
            {
                answers.push(answer);
            }
        }
        if asked == 0 {
            self.refuse("Refused: no account's room settings are unread", cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut done = Vec::new();
            for answer in answers {
                if let Ok(Ok(discarded)) = answer.await {
                    done.push(discarded);
                }
            }
            let _updated = this.update(cx, |ws, cx| {
                ws.status = Some(if done.len() != asked {
                    StatusLine::failed("The room settings could not be discarded")
                } else if done.contains(&Discarded::SetAside) {
                    "Room settings discarded; rooms use their account's settings".into()
                } else {
                    "The room settings could be read this time and are in use again".into()
                });
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use gpui::{Entity, TestAppContext, VisualTestContext};
    use kyubi_matrix::account::actor::{AccountHandle, ActorGone};
    use kyubi_matrix::storage::AcctId;
    use kyubi_settings::accounts::{AccountVault as _, Held, MemoryVault, SealedText};
    use kyubi_settings::rooms::RoomsText;
    use kyubi_settings::schema::FileFormat;
    use kyubi_settings::store::{AccountInfo, Options, Settings};

    use super::super::preset_tests::account_one;
    use super::*;
    use crate::actions::{DiscardUnreadAccountSettings, DiscardUnreadRoomSettings};

    /// An actor that discards its room settings when told to.
    struct Discarding(AcctId, Discarded);

    impl AccountHandle for Discarding {
        fn acct(&self) -> AcctId {
            self.0
        }

        fn command(&self, command: Command) -> Result<(), ActorGone> {
            if let Command::DiscardRoomSettings { done } = command {
                let _gone = done.send(Ok(self.1));
            }
            Ok(())
        }

        fn busy(&self) -> usize {
            0
        }
    }

    fn give(cx: &mut VisualTestContext, account: &str, rooms: RoomsText) {
        cx.update(|_, cx| {
            cx.update_global::<SettingsGlobal, _>(|settings, _| {
                settings.0.set_rooms(account, rooms).expect("taken");
            });
        });
        cx.run_until_parked();
    }

    /// The notice and the status line.
    fn said(ws: &Entity<Workspace>, cx: &mut VisualTestContext) -> (String, String) {
        cx.run_until_parked();
        cx.update(|_, cx| {
            let ws = ws.read(cx);
            (
                ws.notice.as_deref().unwrap_or_default().to_owned(),
                ws.status
                    .as_ref()
                    .map_or_else(String::new, |s| s.text().to_string()),
            )
        })
    }

    #[gpui::test]
    fn lost_room_settings_are_said_and_discarded_when_asked(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("kyubi-lost-rooms-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the config directory");
        let settings = Settings::load(Options {
            config: dir.clone(),
            machine_policy: None,
            env: kyubi_core::network::EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: false,
                tor_socks_vars: false,
            },
            new_file_format: FileFormat::Jsonc,
        })
        .expect("the settings load")
        .with_memory_accounts();
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsGlobal(settings));
        });
        let (ws, cx) = cx.add_window_view(Workspace::new);
        let acct = AcctId::new_random();
        ws.update(cx, |ws, _| {
            let mut model = account_one();
            model.acct = acct;
            model.handle = Arc::new(Discarding(acct, Discarded::SetAside));
            ws.accounts.push(model);
        });
        let acct = acct.to_string();
        let before = said(&ws, cx).0;

        give(cx, &acct, RoomsText::Missing);
        assert_eq!(said(&ws, cx).0, before, "nothing is lost");
        cx.dispatch_action(DiscardUnreadRoomSettings);
        assert!(said(&ws, cx).1.starts_with("Refused"));

        let part = r#"{ "rooms": { "!r:example.org": { "privacy.activity.typing_notices": 3 } } }"#;
        give(cx, &acct, RoomsText::Text(part.to_owned()));
        let once = said(&ws, cx).0;
        assert!(once.starts_with(LOST));
        give(cx, &acct, RoomsText::Unread);
        assert_eq!(said(&ws, cx).0, once, "said once");
        cx.dispatch_action(DiscardUnreadRoomSettings);
        assert!(said(&ws, cx).1.starts_with("Room settings discarded"));

        ws.update(cx, |ws, _| {
            let id = ws.accounts[0].acct;
            ws.accounts[0].handle = Arc::new(Discarding(id, Discarded::ReadAgain));
        });
        cx.dispatch_action(DiscardUnreadRoomSettings);
        assert!(said(&ws, cx).1.contains("in use again"));
        let _removed = std::fs::remove_dir_all(&dir);
    }

    /// An account whose own settings do not open is spoken of once, takes
    /// none of the profile's looser values, and has its settings again once
    /// they are discarded.
    #[gpui::test]
    fn lost_account_settings_are_said_and_discarded_when_asked(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("kyubi-lost-own-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("the config directory");
        let mut settings = Settings::load(Options {
            config: dir.clone(),
            machine_policy: None,
            env: kyubi_core::network::EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: false,
                tor_socks_vars: false,
            },
            new_file_format: FileFormat::Jsonc,
        })
        .expect("the settings load");
        let vault = Arc::new(MemoryVault::default());
        settings
            .open_accounts(Arc::<MemoryVault>::clone(&vault))
            .expect("the vault opens");
        let acct = AcctId::new_random();
        let name = acct.to_string();
        settings.set_account(
            &name,
            AccountInfo {
                profile: "default".to_owned(),
                network: kyubi_core::egress::NetworkPolicy::Direct,
            },
        );
        cx.update(|cx| {
            gpui_component::init(cx);
            cx.set_global(SettingsGlobal(settings));
        });
        let (ws, cx) = cx.add_window_view(Workspace::new);
        ws.update(cx, |ws, _| {
            let mut model = account_one();
            model.acct = acct;
            ws.accounts.push(model);
        });
        let before = said(&ws, cx).0;
        cx.dispatch_action(DiscardUnreadAccountSettings);
        assert!(said(&ws, cx).1.starts_with("Refused"));

        vault.put(&name, Held::Unread);
        for _again in 0..2 {
            cx.update(|_, cx| {
                cx.update_global::<SettingsGlobal, _>(|settings, _| {
                    settings.0.refresh_accounts().expect("read again");
                });
            });
            let now = said(&ws, cx).0;
            assert!(now.starts_with(LOST_OWN), "{now}");
            assert_eq!(now.matches(LOST_OWN).count(), 1, "said once");
            assert!(now.ends_with(&before));
        }
        cx.dispatch_action(DiscardUnreadAccountSettings);
        assert!(said(&ws, cx).1.contains("set aside"));
        assert!(vault.read(&name) == Held::Missing);

        // An old plain file that does not parse is the user's to repair.
        let old = dir.join("accounts").join(&name);
        std::fs::create_dir_all(&old).expect("the old directory");
        std::fs::write(old.join("settings.jsonc"), "{ \"composer").expect("the old file");
        cx.update(|_, cx| {
            cx.update_global::<SettingsGlobal, _>(|settings, _| {
                settings.0.refresh_accounts().expect("read again");
            });
        });
        cx.dispatch_action(DiscardUnreadAccountSettings);
        assert_eq!(said(&ws, cx).1, OLD_FILE);
        assert!(old.join("settings.jsonc").exists());

        // One that contradicts what is sealed goes, and Kyubi's own stay.
        let sealed = Held::Text(SealedText::new(FileFormat::Jsonc, "{ /* sealed */ }"));
        vault.put(&name, sealed.clone());
        std::fs::write(old.join("settings.jsonc"), "{}").expect("the old file");
        let read = |cx: &mut VisualTestContext| {
            cx.update(|_, cx| {
                cx.update_global::<SettingsGlobal, _>(|settings, _| {
                    settings.0.refresh_accounts().expect("read again");
                });
            });
        };
        read(cx);
        cx.dispatch_action(DiscardUnreadAccountSettings);
        assert!(
            said(&ws, cx)
                .1
                .starts_with("The old settings file was deleted")
        );
        assert!(!old.exists() && vault.read(&name) == sealed);
        std::fs::create_dir_all(&old).expect("the old directory");
        std::fs::write(old.join("settings.jsonc"), "{}").expect("the old file");
        read(cx);
        assert!(said(&ws, cx).0.starts_with(DISAGREE));
        let _removed = std::fs::remove_dir_all(&dir);
    }
}
