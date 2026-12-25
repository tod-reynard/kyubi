// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account manager's selection and its device-rename dialog
//! ([ui-and-keyboard.md, device names](../../../../docs/ui-and-keyboard.md#views);
//! [D23](../../../../docs/architecture.md#decision-records);
//! [verification.md §5](../../../../docs/verification.md#5-device-name-generator)).
//!
//! `j` and `k` select an account (`account_manager::SelectNext`,
//! `SelectPrev`; `account_manager::Select` by position, which an entry's
//! accessibility Click dispatches); `r` (`account_manager::RenameDevice`) opens the dialog
//! for the selected account under the list. The dialog first shows the
//! spec's warning that device names are public, and takes no name until
//! the user goes on past it with `enter` (`device_rename::Continue`). Then
//! it has a field for the name: `alt-g` puts a neutral name from the
//! verified generator in it (`device_rename::Generate`), and `enter`
//! renames (`device_rename::Submit`). The rename goes through the
//! selected account's own actor, which checks the name against the
//! account's MXID localpart and server name and the machine's host and
//! user names with the core's `check_typed` before anything is sent. A
//! name that holds one of them comes back flagged with what it holds, and
//! the dialog says so; `ctrl-enter` (`device_rename::SendAnyway`) sends
//! that name as it is, and nothing else does. `escape` closes the dialog
//! (`device_rename::Cancel`).
//!
//! The name is text the user chose: it is never logged, and the snapshot
//! gives its length only.

use std::collections::HashMap;

use gpui::{
    AnyElement, AppContext as _, Context, Entity, Focusable as _, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window, div,
};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::device::{
    Avoided, RenameCommand, RenameError, offered_name, rename_reply,
};
use kyubi_matrix::account::devices::DeviceKey;

use super::add_account::AddSnap;
use super::connection_form::ConnectionSnap;
use super::deed_dialog::DeedSnap;
use super::devices_sheet::DevicesSnap;
use super::devices_sheet::device_name;
use super::questions::Answer;
use super::removal::RemovalSnap;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace, move_in};
use crate::accounts::Text;
use crate::theme::scaled;
use crate::views::ViewKind;

/// The account manager's actions.
pub mod manager_actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument is a plain integer"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Select an account of the focused account manager by its position,
    /// from 1, as in its `.entry.<n>` ID. What selecting an entry through
    /// the accessibility tree does.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account_manager)]
    pub struct Select {
        /// The account's position, from 1.
        pub account: usize,
    }

    gpui::actions!(
        account_manager,
        [
            /// Select the next account.
            SelectNext,
            /// Select the previous account.
            SelectPrev,
            /// Rename the selected account's device: opens a dialog that
            /// first says device names are public.
            RenameDevice,
            /// Remove the selected account: sign its device out and delete
            /// everything kyubi holds for it, after a dialog.
            RemoveAccount,
            /// Forget the selected account locally: delete everything kyubi
            /// holds for it and leave the device on the server, after a
            /// dialog. For a homeserver that is gone or unreachable.
            ForgetAccount,
        ]
    );
}

/// The rename dialog's actions.
pub mod rename_actions {
    gpui::actions!(
        device_rename,
        [
            /// Go on past the warning that device names are public, to the
            /// name.
            Continue,
            /// Put a neutral name from the verified generator in the field.
            Generate,
            /// Rename the device to the field's name. A name that holds the
            /// account's or the computer's name is not sent; the dialog
            /// asks.
            Submit,
            /// Rename the device to the name the dialog asked about, as it
            /// is.
            SendAnyway,
            /// Close the dialog without renaming.
            Cancel,
        ]
    );
}

/// The warning the dialog shows before it takes a name.
pub(super) const PUBLIC_WARNING: &str = "Device names are public: other users can see this \
     device's name, and your homeserver keeps it. Choose a name that does not say who you are \
     or which computer this is.";

/// Where a rename dialog is.
#[derive(Clone, PartialEq, Eq, Debug)]
enum Stage {
    /// The warning, before any name.
    Warning,
    /// The field, ready for a name.
    Naming,
    /// The actor flagged this name: it holds what [`Avoided`] names.
    Flagged(Avoided, String),
    /// A rename was asked for; its answer has not come.
    Sending,
}

impl Stage {
    fn name(&self) -> &'static str {
        match self {
            Stage::Warning => "warning",
            Stage::Naming => "naming",
            Stage::Flagged(..) => "flagged",
            Stage::Sending => "sending",
        }
    }
}

/// One panel's rename dialog.
struct RenameDialog {
    /// The account, by its index in the window's accounts.
    account: usize,
    /// Another device than this one, chosen in the account's list.
    device: Option<DeviceKey>,
    stage: Stage,
    /// The number of the rename it asked for last ([`ManagerUi::asked`]),
    /// 0 before the first.
    asked: u64,
    /// The field, made once the user goes on past the warning.
    name: Option<Entity<InputState>>,
}

/// The button that opens the form for a new account, which carries on
/// where there is `none` yet.
pub(super) fn add_button(none: bool) -> Answer {
    let text = "Add an account".to_owned();
    let open = super::add_account::actions::Add;
    if none {
        Answer::strong("add_account", text, open)
    } else {
        Answer::plain("add_account", text, open)
    }
}

/// The buttons for where the keys of every account are (D634): a passphrase
/// to set, or one to lock with, change or give up. None in a test session.
pub(super) fn key_buttons(cx: &gpui::App) -> Vec<Answer> {
    use crate::at_rest::actions::{Change, Set, UseKeyring};
    match crate::at_rest::has_passphrase(cx) {
        None => Vec::new(),
        Some(false) => vec![Answer::plain(
            "set_passphrase",
            "Protect Kyubi with a passphrase".to_owned(),
            Set,
        )],
        Some(true) => vec![
            Answer::plain("lock", "Lock Kyubi".to_owned(), crate::actions::Lock),
            Answer::plain(
                "change_passphrase",
                "Change the passphrase".to_owned(),
                Change,
            ),
            Answer::plain(
                "use_keyring",
                "Stop asking for the passphrase".to_owned(),
                UseKeyring,
            ),
        ],
    }
}

/// The account manager panels' state.
#[derive(Default)]
pub(super) struct ManagerUi {
    /// Each panel's selected account, by `PanelId`. A new panel begins with
    /// `last`.
    selected: HashMap<u64, Option<usize>>,
    /// The account last selected in the window. The settings take the
    /// account manager's place and the other way round (D205), so the
    /// selection outlives the panel it was made in.
    last: Option<usize>,
    /// Each panel's open rename dialog, by `PanelId`.
    dialogs: HashMap<u64, RenameDialog>,
    /// How many renames were asked for. An answer is for the dialog that
    /// waits for its number, and for no later one (B62).
    asked: u64,
    /// Renames in flight, for the idle signal.
    pub(super) pending: usize,
}

/// One of the dialog's actions, as [`Workspace::rename_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RenameAct {
    Continue,
    Generate,
    Submit,
    SendAnyway,
    Cancel,
}

/// What an account manager panel shows, for its snapshot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagerSnap {
    /// The selected account's position, from 1.
    pub selected: Option<usize>,
    /// The rename dialog, while it is open.
    pub rename: Option<RenameSnap>,
    /// The removal dialog, while it is open.
    pub removal: Option<RemovalSnap>,
    /// The form for a new account, while it is open.
    pub add: Option<AddSnap>,
    /// The form for another connection, while it is open.
    pub connection: Option<ConnectionSnap>,
    /// The list of the account's devices, while it is open.
    pub devices: Option<DevicesSnap>,
    /// The question about signing devices out or deactivating the account,
    /// while it is open.
    pub deed: Option<DeedSnap>,
    /// Whether the selected account is being reconnected.
    pub reconnecting: bool,
    /// Whether a change of its connection left it stopped.
    pub left_stopped: bool,
}

/// An open rename dialog, without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RenameSnap {
    /// The account it renames the device of, by its position from 1.
    pub account: usize,
    /// Whether it is another device than this one.
    pub other_device: bool,
    /// `warning`, `naming`, `flagged` or `sending`.
    pub stage: &'static str,
    /// How many characters the field holds.
    pub name_chars: usize,
    /// What a flagged name holds: `localpart`, `server_name`, `host_name`
    /// or `user_name`.
    pub flagged: Option<&'static str>,
}

impl ManagerUi {
    /// Selects `account` in `panel`.
    fn select(&mut self, panel: u64, account: Option<usize>) {
        self.selected.insert(panel, account);
        self.last = account;
    }
}

impl Workspace {
    /// The focused panel, when it is an account manager.
    pub(super) fn focused_manager(&self) -> Option<u64> {
        let panel = self.layout.focused_panel();
        matches!(
            self.panel_kind(panel),
            PanelKind::View(ViewKind::AccountManager)
        )
        .then_some(panel.raw())
    }

    /// `account_manager::SelectNext`, `SelectPrev` and `Select`: moves the
    /// focused account manager's selection, as the core's `move_selection`
    /// says, among the accounts that are not removed. `Step::To` names an
    /// account by its index; a removed one is not selected.
    pub(super) fn step_manager(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let live = self.live_accounts();
        let at = self
            .manager
            .selected
            .get(&panel)
            .and_then(|i| live.iter().position(|l| Some(*l) == *i));
        let step = match step {
            Step::To(index) => {
                let Some(place) = usize::try_from(index)
                    .ok()
                    .and_then(|i| live.iter().position(|&l| l == i))
                    .and_then(|place| u32::try_from(place).ok())
                else {
                    self.status = Some("Refused: no such account".into());
                    cx.notify();
                    return;
                };
                Step::To(place)
            }
            other => other,
        };
        let to = move_in(at, live.len(), step).and_then(|place| live.get(place).copied());
        if let Some(to) = to {
            self.select_in_manager(panel, to);
        } else {
            self.manager.select(panel, None);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The account selected in account manager `panel`, while it exists
    /// and is not removed; an only account needs no selecting.
    pub(super) fn manager_selection(&self, panel: u64) -> Option<usize> {
        let chosen = self
            .manager
            .selected
            .get(&panel)
            .copied()
            .flatten()
            .filter(|&i| self.accounts.get(i).is_some_and(|a| !a.removed));
        chosen.or_else(|| match self.live_accounts().as_slice() {
            [only] => Some(*only),
            _ => None,
        })
    }

    /// Selects account `index` in account manager `panel`. The devices
    /// listed there go, if they are another account's.
    pub(super) fn select_in_manager(&mut self, panel: u64, index: usize) {
        self.manager.select(panel, Some(index));
        self.account_page
            .devices
            .retain(|at, sheet| *at != panel || sheet.account == index);
    }

    /// Account `index` was removed: no account manager selects it, and its
    /// rename dialogs close.
    pub(super) fn forget_manager_account(&mut self, index: usize) {
        let ManagerUi { selected, last, .. } = &mut self.manager;
        for selection in selected.values_mut().chain([last]) {
            selection.take_if(|i| *i == index);
        }
        self.manager.dialogs.retain(|_, d| d.account != index);
        self.account_page.forget_account(index);
    }

    /// `account_manager::RenameDevice`: opens the rename dialog for the
    /// focused account manager's selected account, at its warning. A dialog
    /// already open there stays as it is.
    pub(super) fn open_rename(&mut self, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let Some(account) = self.manager_selection(panel) else {
            self.status = Some("Refused: select an account first (j, k)".into());
            cx.notify();
            return;
        };
        self.open_rename_of(panel, account, None);
        cx.notify();
    }

    /// Opens panel `panel`'s rename dialog for a device of `account`, this
    /// one without `device`, unless something else is asked there.
    pub(super) fn open_rename_of(&mut self, panel: u64, account: usize, device: Option<DeviceKey>) {
        if self.manager_asks(panel) {
            return;
        }
        self.manager
            .dialogs
            .entry(panel)
            .or_insert_with(|| RenameDialog {
                account,
                device,
                stage: Stage::Warning,
                asked: 0,
                name: None,
            });
        self.data_revision += 1;
    }

    /// Carries out one of the dialog's actions on the focused panel's
    /// dialog.
    pub(super) fn rename_step(
        &mut self,
        act: RenameAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let Some(dialog) = self.manager.dialogs.get_mut(&panel) else {
            return;
        };
        match act {
            RenameAct::Continue => {
                // Past the warning, `enter` on the panel goes back to the
                // field.
                if let Some(field) = dialog.name.as_ref() {
                    let handle = field.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                    return;
                }
                let field = cx.new(|cx| {
                    let mut state = InputState::new(window, cx);
                    state.set_accessibility(
                        InputAccessibility::new(Some(Role::TextInput))
                            .with_label(Some("Device name".into()))
                            .with_accessibility_id(Some(
                                format!("kyubi.panel.account_manager.{panel}.rename.name").into(),
                            )),
                    );
                    state
                });
                let handle = field.read(cx).focus_handle(cx);
                dialog.name = Some(field);
                dialog.stage = Stage::Naming;
                window.focus(&handle, cx);
            }
            RenameAct::Generate => {
                if matches!(dialog.stage, Stage::Warning | Stage::Sending) {
                    return;
                }
                let Some(field) = dialog.name.clone() else {
                    return;
                };
                let name = offered_name();
                field.update(cx, |state, cx| state.set_value(name, window, cx));
                dialog.stage = Stage::Naming;
            }
            RenameAct::Submit | RenameAct::SendAnyway => {
                if matches!(dialog.stage, Stage::Warning | Stage::Sending) {
                    return;
                }
                let Some(field) = dialog.name.as_ref() else {
                    return;
                };
                let name = field.read(cx).value().to_string();
                // Only the name the dialog asked about, unchanged, goes as
                // it is.
                let confirmed = act == RenameAct::SendAnyway
                    && matches!(&dialog.stage, Stage::Flagged(_, asked) if *asked == name);
                let account = dialog.account;
                self.send_rename(panel, account, name, confirmed, window, cx);
                return;
            }
            RenameAct::Cancel => {
                self.manager.dialogs.remove(&panel);
                self.sync_focus(window, cx);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Asks account `account`'s actor to rename its device to `name`, and
    /// carries out the answer.
    fn send_rename(
        &mut self,
        panel: u64,
        account: usize,
        name: String,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account) else {
            self.status = Some("Refused: no such account".into());
            cx.notify();
            return;
        };
        let device = self.manager.dialogs.get(&panel).and_then(|d| d.device);
        let (done, answer) = rename_reply();
        let command = Command::RenameDevice(RenameCommand {
            device,
            name: name.clone(),
            confirmed,
            done,
        });
        if model.handle.command(command).is_err() {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        self.manager.asked += 1;
        let asked = self.manager.asked;
        if let Some(dialog) = self.manager.dialogs.get_mut(&panel) {
            dialog.stage = Stage::Sending;
            dialog.asked = asked;
        }
        self.manager.pending += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(RenameError::NoSession));
            let _updated = this.in_place(cx, |this, window, cx| {
                this.manager.pending = this.manager.pending.saturating_sub(1);
                this.renamed((panel, asked), name, outcome, window, cx);
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to a rename: closes the dialog once
    /// renamed, asks about a flagged name, and otherwise says why it
    /// failed, with the field kept.
    fn renamed(
        &mut self,
        (panel, asked): (u64, u64),
        name: String,
        outcome: Result<(), RenameError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The dialog may be gone, the panel's number another's, or another
        // dialog open in its place.
        let sending = |d: &&mut RenameDialog| d.asked == asked && matches!(d.stage, Stage::Sending);
        let dialog = self.manager.dialogs.get_mut(&panel).filter(sending);
        match outcome {
            Ok(()) => {
                if dialog.is_some() {
                    self.manager.dialogs.remove(&panel);
                    self.sync_focus_from(panel, window, cx);
                }
                self.notice = Some("Device renamed".into());
                // Its list, where one is open, has the name it had.
                self.ask_devices(panel, window, cx);
            }
            Err(RenameError::Flagged(holds)) => {
                if let Some(dialog) = dialog {
                    dialog.stage = Stage::Flagged(holds, name);
                }
            }
            Err(e) => {
                if let Some(dialog) = dialog {
                    dialog.stage = Stage::Naming;
                }
                self.status = Some(StatusLine::failed(format!("Device not renamed: {e}")));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether account manager `panel` holds its rename dialog open: its
    /// key context then says `renaming`.
    pub(super) fn renaming(&self, panel: u64) -> bool {
        self.manager.dialogs.contains_key(&panel)
    }

    /// The name field of account manager `panel`'s rename dialog, once the
    /// user went on past the warning.
    #[cfg(test)]
    pub(super) fn rename_field(&self, panel: u64) -> Option<Entity<InputState>> {
        self.manager.dialogs.get(&panel)?.name.clone()
    }

    /// Forgets the selections and dialogs of panels that are gone, and has a
    /// new account manager begin at the account last selected. `live` lists
    /// the open panels' raw IDs.
    pub(super) fn keep_manager(&mut self, live: &[u64]) {
        self.manager.selected.retain(|raw, _| live.contains(raw));
        self.manager.dialogs.retain(|raw, _| live.contains(raw));
        self.account_page.keep(live);
        for panel in self.layout.panels() {
            if self.panel_kind(panel) == PanelKind::View(ViewKind::AccountManager) {
                let last = self.manager.last;
                self.manager.selected.entry(panel.raw()).or_insert(last);
            }
        }
    }

    /// The panel's rename dialog, while it is open.
    pub(super) fn render_rename_dialog(&self, p: u64) -> Option<AnyElement> {
        use rename_actions::{Cancel, Continue, Generate, SendAnyway, Submit};

        let dialog = self.manager.dialogs.get(&p)?;
        let t = &self.tokens;
        let account = self.accounts.get(dialog.account);
        let sheet = self.account_page.devices.get(&p);
        let which = match dialog.device {
            Some(key) => sheet
                .and_then(|sheet| sheet.device_of(key))
                .map_or_else(|| "another device".to_owned(), device_name),
            None => "this device".to_owned(),
        };
        let title = Text::new(|reader| {
            let name = account.map_or("", |a| a.name(reader));
            format!("Rename {which} of {name}")
        });
        let base = format!("kyubi.panel.account_manager.{p}.rename");
        let flagged = match &dialog.stage {
            Stage::Flagged(holds, _) => Some(format!(
                "This name holds your {}. Change it, or use it anyway.",
                holds.text()
            )),
            _ => None,
        };
        let answers = match dialog.stage {
            Stage::Warning => vec![
                Answer::strong("continue", "Go on".to_owned(), Continue),
                Answer::cancel(Cancel),
            ],
            Stage::Naming => vec![
                Answer::strong("submit", "Rename".to_owned(), Submit),
                Answer::plain("generate", "Suggest a name".to_owned(), Generate),
                Answer::cancel(Cancel),
            ],
            Stage::Flagged(..) => vec![
                Answer::strong("submit", "Check it again".to_owned(), Submit),
                Answer::plain("anyway", "Use it anyway".to_owned(), SendAnyway),
                Answer::plain("generate", "Suggest a name".to_owned(), Generate),
                Answer::cancel(Cancel),
            ],
            Stage::Sending => vec![Answer::plain("cancel", "Close".to_owned(), Cancel)],
        };
        let ids = account.and_then(crate::accounts::AccountModel::drawn_id);
        Some(
            self.question(Role::Dialog, &base, title.label)
                .key_context("DeviceRename")
                .child(super::navigator_view::id_wrap(
                    &title.drawn,
                    ids.as_slice(),
                    &format!("{base}-text"),
                ))
                .child(
                    div()
                        .id(SharedString::from(format!("rename-warning-{p}")))
                        .role(Role::Paragraph)
                        .aria_label(PUBLIC_WARNING)
                        .accessibility_id(format!("{base}.warning"))
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child(PUBLIC_WARNING),
                )
                .children(
                    dialog
                        .name
                        .as_ref()
                        .map(|field| self.add_field("Device name", "DeviceRenameName", field)),
                )
                .children(flagged.map(|text| {
                    div()
                        .id(SharedString::from(format!("rename-flagged-{p}")))
                        .role(Role::Alert)
                        .aria_label(text.clone())
                        .accessibility_id(format!("{base}.flagged"))
                        .text_color(t.warning)
                        .child(text)
                }))
                .children(
                    (dialog.stage == Stage::Sending)
                        .then(|| self.question_note("Waiting for the homeserver…")),
                )
                .child(self.answers(p, &base, answers, &[]))
                .into_any_element(),
        )
    }

    /// Account manager `p`'s view model, for the snapshot.
    pub(super) fn manager_snap(&self, p: u64, cx: &gpui::App) -> ManagerSnap {
        let rename = self.manager.dialogs.get(&p).map(|dialog| RenameSnap {
            account: dialog.account + 1,
            other_device: dialog.device.is_some(),
            stage: dialog.stage.name(),
            name_chars: dialog
                .name
                .as_ref()
                .map_or(0, |f| f.read(cx).value().chars().count()),
            flagged: match &dialog.stage {
                Stage::Flagged(holds, _) => Some(holds.name()),
                _ => None,
            },
        });
        let selected = self.manager_selection(p);
        ManagerSnap {
            selected: selected.map(|i| i + 1),
            rename,
            removal: self.removal_snap(p),
            add: self.add_snap(p, cx),
            connection: self.connection_snap(p, cx),
            devices: self.devices_snap(p, cx),
            deed: self.deed_snap(p, cx),
            reconnecting: selected.is_some_and(|i| self.reroutes.runs(i)),
            left_stopped: selected.is_some_and(|i| self.reroutes.left_stopped(i)),
        }
    }
}

#[cfg(test)]
impl ManagerUi {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![
            (
                "ManagerUi.selected",
                self.selected.keys().copied().collect(),
            ),
            ("ManagerUi.dialogs", self.dialogs.keys().copied().collect()),
        ]
    }
}
