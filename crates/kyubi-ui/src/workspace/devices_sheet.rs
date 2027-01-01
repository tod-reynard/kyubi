// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The devices an account is logged in on, in the account manager
//! ([D543](../../../../docs/architecture.md#decision-records)).
//!
//! The list takes the place of the account's page until `escape` goes back.
//! The homeserver is asked for it when the user opens it, presses Refresh
//! or has changed something in it, and never by itself. One device is
//! selected; it can be renamed, by the dialog this device's name has, and
//! signed out (`deed_dialog.rs`), as can all the others at once. An account
//! that was logged in with OAuth signs devices out on its homeserver's page
//! (`server_page.rs`).
//!
//! Where a device was last seen from is an IP address of the user's: it is
//! drawn only once they ask, and is in no snapshot, log or accessible text.

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
    prelude::FluentBuilder as _,
};
use kyubi_core::device_trust::DeviceTrust;
use kyubi_core::navigator::Step;
use kyubi_core::person::{FIELD_CHARS, text_cut};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::devices::{
    DeviceKey, DeviceList, DeviceMarks, DevicesCommand, ListedDevice, NoAnswer,
};
use tokio::sync::oneshot;

use super::labels::{system_zone, time_text};
use super::people::plain_name;
use super::questions::Answer;
use super::server_page::{PagePlace, ServerPage};
use super::staged::InPlace as _;
use super::{Workspace, device_mark, move_in};
use crate::a11y::Pressable as _;
use crate::accounts::Text;
use crate::assets::Icon;
use crate::theme::{Mark, mark_icon, scaled, spaced};

/// The list's actions.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument is a plain integer"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Select a device by its place in the list, from 1.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account_devices)]
    pub struct Select {
        /// Its place, from 1.
        pub place: usize,
    }

    gpui::actions!(
        account_devices,
        [
            /// Select the next device.
            SelectNext,
            /// Select the previous device.
            SelectPrev,
            /// Ask the homeserver for the devices again.
            Refresh,
            /// Show the IP address each device was last seen from, or hide
            /// them again (the default).
            ToggleAddresses,
            /// Rename the selected device.
            Rename,
            /// Ask whether to sign out the selected device.
            SignOut,
            /// Ask whether to sign out every device but this one.
            SignOutOthers,
            /// Ask for the homeserver's page that manages the devices, for
            /// an account that was logged in with OAuth.
            ManageOnPage,
            /// Open the homeserver's page in the system's browser.
            OpenPage,
            /// Copy the address of the homeserver's page, for a browser of
            /// your choice.
            CopyPage,
            /// Go back to the account's page.
            Close,
        ]
    );
}

/// One of the list's actions, as [`Workspace::devices_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DevicesAct {
    Move(Step),
    Refresh,
    ToggleAddresses,
    Rename,
    SignOut,
    SignOutOthers,
    ManageOnPage,
    OpenPage,
    CopyPage,
    Close,
}

/// One panel's list of an account's devices.
pub(super) struct DevicesSheet {
    /// The account, by its index in the window's accounts.
    pub(super) account: usize,
    /// The homeserver's last answer. It stays while it is asked again.
    pub(super) list: Option<DeviceList>,
    /// The number of the question that is out.
    asking: Option<u64>,
    /// The number of the last reading of who vouches for them.
    marking: Option<u64>,
    /// Whether an identity changed while the homeserver was being asked.
    moved: bool,
    /// Whether the last question had no answer.
    failed: bool,
    selected: Option<DeviceKey>,
    /// The device to select once the homeserver has answered, by its
    /// [`ListedDevice::number`].
    wanted: Option<u64>,
    /// Whether the addresses are drawn.
    addresses: bool,
    /// The homeserver's page, for an account that needs it.
    pub(super) page: ServerPage,
}

impl DevicesSheet {
    fn devices(&self) -> &[ListedDevice] {
        self.list.as_ref().map_or(&[], |list| &list.devices)
    }

    /// The selected device, while the list has it.
    pub(super) fn selection(&self) -> Option<&ListedDevice> {
        self.device_of(self.selected?)
    }

    /// The device of `key`, while the list has it.
    pub(super) fn device_of(&self, key: DeviceKey) -> Option<&ListedDevice> {
        self.devices().iter().find(|device| device.key == key)
    }

    fn offers(&self) -> DeviceOffers {
        let by_page = self.list.as_ref().is_some_and(|list| list.by_page);
        DeviceOffers {
            rename: self.selection().is_some(),
            sign_out: !by_page && self.selection().is_some_and(|device| !device.this),
            others: !by_page && self.others(),
            by_page,
            addresses: self.devices().iter().any(|d| d.address.is_some()),
            page: matches!(self.page, ServerPage::At { .. }),
        }
    }

    /// Whether the list has a device other than this one.
    fn others(&self) -> bool {
        self.devices().iter().any(|device| !device.this)
    }
}

/// What can be done with a list of devices as it is, for its buttons and the
/// palette.
#[derive(Clone, Copy, Debug, Default)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "one for each thing that can be done, independent of the others"
)]
pub(super) struct DeviceOffers {
    pub(super) rename: bool,
    pub(super) sign_out: bool,
    pub(super) others: bool,
    pub(super) by_page: bool,
    pub(super) addresses: bool,
    /// Whether the homeserver's page is there to open or copy.
    pub(super) page: bool,
}

/// An open list, without what identifies a device.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DevicesSnap {
    /// The account, by its position from 1.
    pub account: usize,
    /// `asking`, `listed` or `failed`.
    pub state: &'static str,
    /// Each device, in the order of the list.
    pub devices: Vec<DeviceSnap>,
    /// Whether devices are signed out on the homeserver's page.
    pub by_page: bool,
    /// Whether the addresses are drawn.
    pub addresses: bool,
    /// The homeserver's page, once it was asked for: `asking`, `none`,
    /// `failed`, or what may be done with it: `open`, `ask_first`,
    /// `show_only` or `refuse`.
    pub page: Option<&'static str>,
}

/// A device of an open list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeviceSnap {
    /// Its number, as `account::Devices` takes it.
    pub device: u64,
    /// Whether it is the one kyubi runs as.
    pub this: bool,
    /// Whether it is verified, where the client knows keys of it (D1300).
    pub verified: Option<bool>,
    /// Who vouches for it, where the client knows keys of it (D1300).
    pub trust: Option<&'static str>,
    /// Whether it is the selected one.
    pub selected: bool,
}

/// How the window calls a device: by its name, on one line and cut where the
/// core cuts a field of somebody's profile.
pub(super) fn device_name(device: &ListedDevice) -> String {
    let name: Vec<char> = device.name.as_deref().unwrap_or_default().chars().collect();
    let shown = text_cut(&name, FIELD_CHARS, 1);
    let mut name: String = name.iter().take(shown).collect();
    if shown < device.name.as_deref().map_or(0, |all| all.chars().count()) {
        name.push('…');
    }
    let name = plain_name(&name);
    let name = if device.name.is_none() {
        "Device without a name".to_owned()
    } else if name.is_empty() {
        "Device with a blank name".to_owned()
    } else {
        name
    };
    if device.this {
        format!("{name} (this device)")
    } else {
        name
    }
}

/// What a device's line says of its keys.
const fn trust_words(trust: Option<DeviceTrust>) -> &'static str {
    match trust {
        Some(trust) => device_mark::words(trust, true),
        None => "No encryption keys",
    }
}

impl Workspace {
    /// Whether account manager `panel` shows an account's devices, with no
    /// question over them: its key context then says `devices`.
    pub(super) fn listing_devices(&self, panel: u64) -> bool {
        self.account_page.devices.contains_key(&panel) && !self.manager_asks(panel)
    }

    /// `account::Devices`: the page with the account's devices, which the
    /// homeserver is asked for.
    pub(super) fn open_devices(
        &mut self,
        number: Option<usize>,
        device: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<u64> {
        let (panel, account) = self.open_page(number, window, cx)?;
        let sheet = self
            .account_page
            .devices
            .entry(panel)
            .or_insert_with(|| DevicesSheet {
                account,
                list: None,
                asking: None,
                marking: None,
                moved: false,
                failed: false,
                selected: None,
                wanted: None,
                addresses: false,
                page: ServerPage::default(),
            });
        sheet.wanted = None;
        if let Some(device) = device {
            sheet.selected = Some(DeviceKey(device));
        }
        self.ask_devices(panel, window, cx);
        self.sync_focus(window, cx);
        Some(panel)
    }

    /// The page with the account's devices, with the one of `number`
    /// ([`ListedDevice::number`]) selected once they are listed. None is
    /// where the homeserver no longer has it, which the window says: one that
    /// was not asked for stands beside "Sign out".
    pub(super) fn open_device(
        &mut self,
        account: Option<usize>,
        number: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // None where the page is held by an open question of another account's.
        let panel = self.open_devices(account, None, window, cx);
        if let Some(sheet) = panel.and_then(|panel| self.account_page.devices.get_mut(&panel)) {
            sheet.wanted = Some(number);
        }
    }

    /// Asks the homeserver for the devices panel `panel` lists. A question
    /// that is out already serves.
    pub(super) fn ask_devices(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(sheet) = self.account_page.devices.get_mut(&panel) else {
            return;
        };
        if sheet.asking.is_some() {
            return;
        }
        let account = sheet.account;
        let (done, answer) = oneshot::channel();
        let sent = self.accounts.get(account).is_some_and(|model| {
            let list = Command::Devices(DevicesCommand::List { done });
            model.handle.command(list).is_ok()
        });
        self.account_page.asked += 1;
        let asked = self.account_page.asked;
        sheet.failed = !sent;
        sheet.asking = sent.then_some(asked);
        self.data_revision += 1;
        cx.notify();
        if !sent {
            return;
        }
        self.account_page.pending += 1;
        cx.spawn_in(window, async move |this, cx| {
            let list = answer.await.unwrap_or(Err(NoAnswer));
            let _updated = this.in_place(cx, |this, _, cx| {
                this.account_page.pending = this.account_page.pending.saturating_sub(1);
                if this.devices_came(panel, asked, list) {
                    this.read_marks(panel, cx);
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// An identity of `account` changed, or whether its own device is
    /// verified: every list of its devices is marked anew (D1300). The
    /// account's own store says it, and the homeserver is asked nothing.
    pub(super) fn mark_devices(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let sheets = self.account_page.devices.iter_mut();
        let sheets = sheets.filter(|(_, sheet)| sheet.account == account);
        let mut listed = Vec::new();
        for (panel, sheet) in sheets {
            sheet.moved = sheet.asking.is_some();
            if sheet.list.is_some() {
                listed.push(*panel);
            }
        }
        for panel in listed {
            self.read_marks(panel, cx);
        }
    }

    fn read_marks(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(sheet) = self.account_page.devices.get_mut(&panel) else {
            return;
        };
        let (done, answer) = oneshot::channel();
        let sent = self.accounts.get(sheet.account).is_some_and(|model| {
            let marks = Command::Devices(DevicesCommand::Marks { done });
            model.handle.command(marks).is_ok()
        });
        if !sent {
            return;
        }
        self.account_page.asked += 1;
        let asked = self.account_page.asked;
        sheet.marking = Some(asked);
        self.account_page.pending += 1;
        cx.spawn(async move |this, cx| {
            let marks = answer.await;
            let _updated = this.update(cx, |this, cx| {
                this.account_page.pending = this.account_page.pending.saturating_sub(1);
                if let Ok(marks) = marks {
                    this.marks_came(panel, asked, &marks);
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    fn marks_came(&mut self, panel: u64, asked: u64, marks: &DeviceMarks) {
        let sheet = self.account_page.devices.get_mut(&panel);
        let Some(sheet) = sheet.filter(|sheet| sheet.marking == Some(asked)) else {
            return;
        };
        sheet.marking = None;
        if let Some(list) = &mut sheet.list {
            list.warnings = marks.warnings;
            for device in &mut list.devices {
                device.trust = marks.trust.get(&device.key).copied();
            }
        }
    }

    /// Takes the answer, and says whether its marks may be out of date.
    fn devices_came(&mut self, panel: u64, asked: u64, list: Result<DeviceList, NoAnswer>) -> bool {
        let sheet = self.account_page.devices.get_mut(&panel);
        let Some(sheet) = sheet.filter(|sheet| sheet.asking == Some(asked)) else {
            return false;
        };
        sheet.asking = None;
        // A reading of before the list is not laid over it.
        sheet.marking = None;
        let moved = std::mem::take(&mut sheet.moved) && list.is_ok();
        if let Ok(list) = list {
            sheet.list = Some(list);
            if let Some(number) = sheet.wanted.take() {
                let wanted = sheet.devices().iter().find(|d| d.number == number);
                sheet.selected = wanted.map(|device| device.key);
                if sheet.selected.is_none() {
                    self.status = Some("The homeserver no longer lists that device".into());
                }
            } else if sheet.selection().is_none() {
                sheet.selected = sheet.devices().first().map(|device| device.key);
            }
        } else {
            // What was listed before may be out of date by now, and is no
            // ground to sign something out.
            sheet.list = None;
            sheet.failed = true;
            sheet.wanted = None;
        }
        moved
    }

    /// Carries out one of the list's actions on the focused panel's list.
    pub(super) fn devices_step(
        &mut self,
        act: DevicesAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_manager().filter(|p| self.listing_devices(*p)) else {
            return;
        };
        let Some(sheet) = self.account_page.devices.get_mut(&panel) else {
            return;
        };
        match act {
            DevicesAct::Move(step) => {
                sheet.wanted = None;
                let at = sheet
                    .devices()
                    .iter()
                    .position(|device| Some(device.key) == sheet.selected);
                let to = move_in(at, sheet.devices().len(), step);
                sheet.selected = to
                    .and_then(|to| sheet.devices().get(to))
                    .map(|device| device.key);
            }
            DevicesAct::Refresh => {
                sheet.page = ServerPage::NotAsked;
                self.ask_devices(panel, window, cx);
                return;
            }
            DevicesAct::ToggleAddresses => sheet.addresses = !sheet.addresses,
            DevicesAct::Rename => {
                let device = sheet.selection().map(|device| (device.key, device.this));
                let account = sheet.account;
                if let Some((key, this)) = device {
                    self.open_rename_of(panel, account, (!this).then_some(key));
                } else {
                    self.status = Some("Refused: select a device first".into());
                }
            }
            DevicesAct::SignOut => {
                let Some(key) = sheet.selection().map(|device| device.key) else {
                    self.status = Some("Refused: select a device first".into());
                    cx.notify();
                    return;
                };
                self.ask_sign_out(panel, Some(key), window, cx);
                return;
            }
            DevicesAct::SignOutOthers => {
                self.ask_sign_out(panel, None, window, cx);
                return;
            }
            DevicesAct::ManageOnPage => {
                self.ask_server_page(panel, PagePlace::Devices, window, cx);
                return;
            }
            DevicesAct::OpenPage => {
                self.open_server_page(panel, PagePlace::Devices, cx);
                return;
            }
            DevicesAct::CopyPage => {
                self.copy_server_page(panel, PagePlace::Devices, cx);
                return;
            }
            DevicesAct::Close => {
                self.account_page.devices.remove(&panel);
                self.sync_focus(window, cx);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The panel's list of devices, while it is open.
    pub(super) fn render_devices(&self, p: u64, cx: &gpui::App) -> Option<AnyElement> {
        let sheet = self.account_page.devices.get(&p)?;
        let account = self.accounts.get(sheet.account)?;
        let base = format!("kyubi.panel.account_manager.{p}.devices");
        let title = Text::new(|reader| format!("Devices of {}", account.name(reader)));
        let state = if sheet.asking.is_some() {
            Some((Role::Status, "Asking the homeserver for the devices…"))
        } else if sheet.failed {
            Some((
                Role::Alert,
                "The homeserver did not answer. Refresh to ask again.",
            ))
        } else if sheet.list.is_some() && !sheet.others() {
            Some((
                Role::Paragraph,
                "This is the only device the account is logged in on.",
            ))
        } else {
            None
        };
        let state = state.map(|(role, text)| {
            self.form_note(format!("{base}-state"), format!("{base}.state"), role, text)
        });
        let total = sheet.devices().len();
        let rows = sheet
            .devices()
            .iter()
            .enumerate()
            .map(|(at, device)| self.device_row(p, &base, (at, total), device, sheet));
        let list = div()
            .id(SharedString::from(format!("{base}-list")))
            .role(Role::List)
            .aria_label("Devices")
            .accessibility_id(format!("{base}.list"))
            .flex()
            .flex_col()
            .children(rows);
        Some(
            div()
                .id(SharedString::from(base.clone()))
                .role(Role::Group)
                .aria_label(title.label)
                .accessibility_id(base.clone())
                .flex()
                .flex_col()
                .gap(scaled(10.))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(scaled(13.))
                        .child(super::navigator_view::id_wrap(
                            &title.drawn,
                            account.drawn_id().as_slice(),
                            &format!("{base}-text"),
                        )),
                )
                .children(state)
                .when(total > 0, |d| d.child(list))
                .child(self.answers(p, &base, Self::device_answers(sheet), &[]))
                .children(self.render_server_page(
                    p,
                    &base,
                    PagePlace::Devices,
                    Answer::plain("open_page", "Open in browser".to_owned(), actions::OpenPage),
                    Answer::plain("copy_page", "Copy link".to_owned(), actions::CopyPage),
                    cx,
                ))
                .into_any_element(),
        )
    }

    /// What can be done now with the devices panel `panel` lists.
    pub(super) fn device_offers(&self, panel: u64) -> DeviceOffers {
        self.account_page
            .devices
            .get(&panel)
            .map_or_else(DeviceOffers::default, DevicesSheet::offers)
    }

    /// The buttons under the list.
    fn device_answers(sheet: &DevicesSheet) -> Vec<Answer> {
        let can = sheet.offers();
        let addresses = if sheet.addresses {
            "Hide IP addresses"
        } else {
            "Show IP addresses"
        };
        [
            can.rename
                .then(|| Answer::plain("rename", "Rename".to_owned(), actions::Rename)),
            can.sign_out
                .then(|| Answer::plain("sign_out", "Sign out".to_owned(), actions::SignOut)),
            can.others.then(|| {
                Answer::plain(
                    "sign_out_others",
                    "Sign out all others".to_owned(),
                    actions::SignOutOthers,
                )
            }),
            can.by_page.then(|| {
                Answer::plain(
                    "manage_on_page",
                    "Sign out on the homeserver's page".to_owned(),
                    actions::ManageOnPage,
                )
            }),
            can.addresses.then(|| {
                Answer::plain("addresses", addresses.to_owned(), actions::ToggleAddresses)
            }),
            sheet
                .asking
                .is_none()
                .then(|| Answer::plain("refresh", "Refresh".to_owned(), actions::Refresh)),
            Some(Answer::plain("close", "Back".to_owned(), actions::Close)),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn device_row(
        &self,
        p: u64,
        base: &str,
        (at, total): (usize, usize),
        device: &ListedDevice,
        sheet: &DevicesSheet,
    ) -> AnyElement {
        let t = &self.tokens;
        let chosen = sheet.selected == Some(device.key);
        let keyed = chosen && self.listing_devices(p);
        let name = device_name(device);
        let words = trust_words(device.trust);
        let seen = device.seen.and_then(|at| time_text(at, &system_zone()));
        let seen = seen.map(|at| format!("Last seen {at}"));
        let address = device.address.clone().filter(|_| sheet.addresses);
        let label = match &seen {
            Some(seen) => format!("{name}: {words}. {seen}"),
            None => format!("{name}: {words}"),
        };
        // One whose keys the client does not know is not vouched for.
        let (mark, ink) = device
            .trust
            .map_or((Icon::ShieldWarning, Mark::Careful), device_mark::mark);
        let ground = if chosen {
            &[t.selection][..]
        } else {
            &t.grounds()
        };
        div()
            .id(SharedString::from(format!("{base}-device-{at}")))
            .role(Role::ListItem)
            .aria_label(label)
            .keys_on(keyed)
            .aria_position_in_set(at + 1)
            .aria_size_of_set(total)
            .px(scaled(8.))
            .py(spaced(6.))
            .rounded(crate::theme::RADIUS_CONTROL)
            .when(chosen, |d| d.bg(t.selection))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .selectable(
                format!("{base}.device.{}", at + 1),
                Some(p),
                Box::new(actions::Select { place: at + 1 }),
            )
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| device_mark::selector(at, (mark, ink)))
                    .child(mark_icon(t, mark, 15., ink, ground)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(scaled(12.5))
                            .child(crate::emoji::text(name)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap_x(scaled(10.))
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(words)
                            .children(seen)
                            .children(address.map(crate::emoji::text)),
                    ),
            )
            .into_any_element()
    }

    /// The list of account manager `p`, for the snapshot.
    pub(super) fn devices_snap(&self, p: u64, cx: &gpui::App) -> Option<DevicesSnap> {
        let sheet = self.account_page.devices.get(&p)?;
        Some(DevicesSnap {
            account: sheet.account + 1,
            state: if sheet.asking.is_some() {
                "asking"
            } else if sheet.failed {
                "failed"
            } else {
                "listed"
            },
            devices: sheet
                .devices()
                .iter()
                .map(|device| DeviceSnap {
                    device: device.key.0,
                    this: device.this,
                    verified: device.trust.map(|trust| trust == DeviceTrust::Verified),
                    trust: device.trust.map(device_mark::name),
                    selected: sheet.selected == Some(device.key),
                })
                .collect(),
            by_page: sheet.list.as_ref().is_some_and(|list| list.by_page),
            addresses: sheet.addresses,
            page: self.server_page_snap(p, PagePlace::Devices, cx),
        })
    }
}
