// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The account manager's page of one account
//! ([D540](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#views)).
//!
//! The page of the selected account stands under the list. It has what can
//! be changed about the account in sections, each with a line that says
//! what it does: its connection (`connection_form.rs`, `reroute.rs`), its
//! devices (`devices_sheet.rs`), its encryption and its profile. What ends
//! something comes last and in two places: taking the account off this
//! computer (`removal.rs`), and, apart from it, deactivating it on its
//! homeserver (`deed_dialog.rs`). The two sound alike and differ in whether
//! the account still exists afterwards.
//!
//! The `account` actions name an account by its number, so that its menu on
//! the rail and in the status bar can offer them. Selecting an account asks
//! no server anything.

use std::collections::HashMap;

use gpui::{
    AnyElement, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::egress::NetworkPolicy;

use super::Workspace;
use super::account_manager::manager_actions as manager;
use super::connection_form::ConnectionForm;
use super::deed_dialog::{DeedDialog, Out};
use super::devices_sheet::DevicesSheet;
use super::exits::{what_it_hides, what_it_needs};
use super::questions::Answer;
use crate::theme::scaled;
use crate::views::ViewKind;

/// The actions on one account.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open the account manager at an account's page.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct Edit {
        /// The account, by its position on the rail from 1; none is the
        /// account manager's selected one or the focused panel's.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Change how an account connects to its homeserver: directly, over
    /// Tor, or over a proxy. Opens a form.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct Connection {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Reconnect an account that uses Tor through new circuits. Its
    /// homeserver still knows the account, and Tor keeps its entry guard.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct NewTorCircuit {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Reconnect an account that has a VPN exit through another exit of the
    /// same list, which no other account has.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct NewExit {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Show which Tor circuits an account's connections use, on its page in
    /// the account manager. Nobody is asked over the network.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct TorCircuit {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Connect an account the way it was connected before, after a change
    /// of its connection could not be saved and left it disconnected.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct ConnectAsBefore {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Pause an account: end its connection until you connect it again.
    /// Nothing is fetched or sent for it meanwhile, and nothing notifies.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct Pause {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Connect an account that is paused.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct Resume {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
    }

    /// Ask an account's homeserver for the account's devices, and show
    /// them.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct Devices {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
        /// The device to select, by its number.
        #[serde(default)]
        pub device: Option<u64>,
    }

    /// Ask whether to remove an account from Kyubi: sign its device out and
    /// delete what is stored here. The account itself stays on its
    /// homeserver.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = account)]
    pub struct Remove {
        /// The account, as in `account::Edit`.
        #[serde(default)]
        pub account: Option<usize>,
    }

    gpui::actions!(
        account,
        [
            /// Ask whether to deactivate the account selected in the
            /// account manager on its homeserver. That ends the account
            /// for good, everywhere.
            Deactivate,
            /// Show or hide the IP addresses and networks of the relays in
            /// the Tor circuits on the account manager's page.
            ToggleCircuitAddresses,
        ]
    );
}

/// What the account manager panels have open over an account's page.
#[derive(Default)]
pub(super) struct PageUi {
    /// Each panel's form for another connection, by `PanelId`.
    pub(super) connecting: HashMap<u64, ConnectionForm>,
    /// Each panel's list of devices.
    pub(super) devices: HashMap<u64, DevicesSheet>,
    /// Each panel's question about signing devices out or deactivating.
    pub(super) deeds: HashMap<u64, DeedDialog>,
    /// The deeds whose request may be out, by the number of their question,
    /// which may be closed by now: its panel can go.
    pub(super) out: HashMap<u64, Out>,
    /// The number of the last thing asked of an account's actor. An answer
    /// is for what waits for its number (B62).
    pub(super) asked: u64,
    /// Questions to an account's actor that are out.
    pub(super) pending: usize,
    /// The Tor circuits of the accounts whose page is on screen.
    pub(super) circuits: super::tor_circuit::Circuits,
}

impl PageUi {
    /// The number of the next thing asked.
    pub(super) fn ask(&mut self) -> u64 {
        self.asked += 1;
        self.asked
    }

    /// How many answers are waited for, for the idle signal. A question
    /// that waits for the user is not one.
    pub(super) fn waiting(&self) -> usize {
        self.pending + self.out.len()
    }

    /// Forgets what panels that are gone had open.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.connecting.retain(|raw, _| live.contains(raw));
        self.devices.retain(|raw, _| live.contains(raw));
        self.deeds.retain(|raw, _| live.contains(raw));
    }

    /// Account `index` left the window. What becomes of a request that is
    /// out is told all the same.
    pub(super) fn forget_account(&mut self, index: usize) {
        self.connecting.retain(|_, form| form.account != index);
        self.devices.retain(|_, sheet| sheet.account != index);
        self.deeds.retain(|_, deed| deed.account != index);
        self.circuits.forget_account(index);
    }

    /// The panels this keeps state for, by what it keeps, for the workspace
    /// walk's check that each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![
            (
                "PageUi.connecting",
                self.connecting.keys().copied().collect(),
            ),
            ("PageUi.devices", self.devices.keys().copied().collect()),
            ("PageUi.deeds", self.deeds.keys().copied().collect()),
        ]
    }
}

/// How the account is connected, in the present tense of its page.
const fn connected_words(policy: NetworkPolicy) -> &'static str {
    match policy {
        NetworkPolicy::Direct => {
            "Connected directly: its homeserver sees this computer's IP address."
        }
        NetworkPolicy::Tor => "Connected through Kyubi's own Tor.",
        NetworkPolicy::TorExternal => "Connected through the Tor you run.",
        NetworkPolicy::Proxy => {
            "Connected through a proxy: its homeserver sees the proxy's IP address."
        }
    }
}

/// How it is connected while it has an exit of its own (D1390).
const THROUGH_AN_EXIT: &str = "Connected through a VPN exit of its own.";

/// What the page says of new circuits (D542).
const NEW_CIRCUIT: &str = "A new circuit reaches the homeserver from another Tor exit. The \
     homeserver still knows the account, and Tor keeps the relay it enters through.";

/// What it says of an account that a change left stopped (AE-3).
const LEFT_STOPPED: &str = "This account is not connected: its new connection could not be saved. \
     Kyubi did not go back by itself, because the old connection shows an IP address. It is \
     used again when Kyubi starts next.";

/// What it says while kyubi's own Tor has given up (RS-5).
const NO_TOR: &str = "Kyubi's own Tor did not start, so this account is not connected. It does not \
     connect any other way.";

/// What it says of removing the account here.
const REMOVING: &str = "Signs this device out and deletes what Kyubi stored of the account. The \
     account itself stays on its homeserver, and you can add it again.";

/// What it says of deactivating.
const DEACTIVATING: &str = "Ends the account itself, for every device and app, and cannot be \
     undone. This is not needed to take it off this computer.";

/// Whether `policy` goes over Tor.
pub(super) const fn over_tor(policy: NetworkPolicy) -> bool {
    matches!(policy, NetworkPolicy::Tor | NetworkPolicy::TorExternal)
}

impl Workspace {
    /// The account an action means: the one it names by its number, or else
    /// the focused panel's (in the account manager the selected one), or
    /// else the only one there is.
    ///
    /// # Errors
    ///
    /// What to tell the user.
    pub(super) fn account_meant(&self, number: Option<usize>) -> Result<usize, SharedString> {
        let from = self.layout.focused_panel();
        let account = match number {
            Some(number) => number.checked_sub(1),
            None => self
                .panel_account(from)
                .or_else(|| self.manager_selection(from.raw()))
                .or_else(|| match self.live_accounts().as_slice() {
                    [only] => Some(*only),
                    _ => None,
                }),
        };
        let account = account
            .filter(|i| *i < self.accounts.len())
            .ok_or("Refused: select an account first, or open a panel of one")?;
        if self.accounts.get(account).is_none_or(|m| m.removed) {
            return Err("Refused: that account was removed".into());
        }
        Ok(account)
    }

    /// Whether account manager `panel` has a question or a form open that
    /// the user has to finish first. The list of devices is none.
    pub(super) fn manager_asks(&self, panel: u64) -> bool {
        self.removing(panel)
            || self.renaming(panel)
            || self.adding_account(panel)
            || self.account_page.connecting.contains_key(&panel)
            || self.account_page.deeds.contains_key(&panel)
    }

    /// `account::Edit`, and the start of every action that opens something
    /// on the page: the account manager at the page of the account that
    /// `number` means. Gives the panel and the account, and tells the user
    /// where it cannot.
    pub(super) fn open_page(
        &mut self,
        number: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<(u64, usize)> {
        let account = match self.account_meant(number) {
            Ok(account) => account,
            Err(why) => {
                self.status = Some(why.into());
                cx.notify();
                return None;
            }
        };
        if self.focused_manager().is_none() {
            self.open_in_preview(ViewKind::AccountManager.facts(), window, cx);
        }
        let panel = self.focused_manager()?;
        if self.manager_asks(panel) {
            self.status = Some("Refused: close the open dialog first (escape)".into());
            cx.notify();
            return None;
        }
        // What opens may have a field, which an open palette would keep the
        // keys from (B279).
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.exits.open.remove(&panel);
        self.select_in_manager(panel, account);
        self.data_revision += 1;
        cx.notify();
        Some((panel, account))
    }

    /// `account::NewTorCircuit` and `account::ConnectAsBefore`.
    pub(super) fn reconnect(
        &mut self,
        number: Option<usize>,
        as_before: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let done = self.account_meant(number).and_then(|account| {
            if as_before {
                self.start_stopped(account, cx)
            } else {
                self.reroute(account, None, cx)
            }
        });
        if let Err(why) = done {
            self.status = Some(why.into());
        }
        cx.notify();
    }

    /// `account::Remove`: the page, with the question about removing the
    /// account open. Nothing is removed by it.
    pub(super) fn ask_removal(
        &mut self,
        number: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.open_page(number, window, cx).is_some() {
            self.open_removal(kyubi_core::storage::RemovalKind::Remove, cx);
        }
    }

    /// Whether account `index` uses Tor, so that new circuits can be asked
    /// for (AE-2 decides when they are).
    pub(super) fn uses_tor(&self, index: usize) -> bool {
        self.accounts
            .get(index)
            .is_some_and(|a| !a.removed && over_tor(a.policy))
            && !self.reroutes.left_stopped(index)
    }

    /// The page of account manager `p`'s selected account.
    pub(super) fn render_account_page(&self, p: u64, cx: &gpui::App) -> Option<AnyElement> {
        use super::verification::actions as verification;

        let account = self.manager_selection(p)?;
        let model = self.accounts.get(account)?;
        let base = format!("kyubi.panel.account_manager.{p}.account");
        let connection = self.connection_section(p, &base, account, model.policy, cx);
        let devices = self.section(
            &base,
            "devices",
            "Devices",
            Some("Where the account is logged in. Its homeserver is asked when you open the list."),
            self.answers(
                p,
                &base,
                vec![
                    Answer::plain(
                        "devices",
                        "Show devices".to_owned(),
                        actions::Devices::default(),
                    ),
                    Answer::plain(
                        "rename",
                        "Rename this device".to_owned(),
                        manager::RenameDevice,
                    ),
                ],
                &[],
            ),
        );
        let encryption = self.section(
            &base,
            "encryption",
            "Encryption",
            None,
            self.answers(
                p,
                &base,
                vec![Answer::plain(
                    "verify",
                    "Verification and recovery".to_owned(),
                    verification::Open::default(),
                )],
                &[],
            ),
        );
        let profile = self.stage().is_some().then(|| {
            self.section(
                &base,
                "profile",
                "Profile",
                None,
                self.answers(
                    p,
                    &base,
                    vec![Answer::plain(
                        "move",
                        "Move to another profile".to_owned(),
                        crate::actions::profile::MoveAccount::default(),
                    )],
                    &[],
                ),
            )
        });
        let here = self.section(
            &base,
            "here",
            "Remove from Kyubi",
            Some(REMOVING),
            self.answers(
                p,
                &base,
                vec![
                    Answer::plain(
                        "remove",
                        "Sign out and remove".to_owned(),
                        manager::RemoveAccount,
                    ),
                    Answer::plain(
                        "forget",
                        "Remove without signing out".to_owned(),
                        manager::ForgetAccount,
                    ),
                ],
                &[],
            ),
        );
        let server = self.section(
            &base,
            "server",
            "Deactivate on the homeserver",
            Some(DEACTIVATING),
            self.answers(
                p,
                &base,
                vec![Answer::plain(
                    "deactivate",
                    "Deactivate the account…".to_owned(),
                    actions::Deactivate,
                )],
                &[],
            ),
        );
        let line = || {
            div()
                .h(gpui::px(1.))
                .w_full()
                .bg(self.tokens.divider)
                .flex_none()
        };
        Some(
            div()
                .flex()
                .flex_col()
                .gap(scaled(14.))
                .child(connection)
                .child(devices)
                .child(encryption)
                .children(profile)
                .child(line())
                .child(here)
                .child(line())
                .child(server)
                .into_any_element(),
        )
    }

    /// One section of the page: its heading, what it is about, and what can
    /// be done.
    pub(super) fn section(
        &self,
        base: &str,
        name: &'static str,
        heading: &'static str,
        says: Option<&'static str>,
        answers: gpui::Div,
    ) -> gpui::Div {
        div()
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .child(
                div()
                    .id(SharedString::from(format!("{base}-{name}")))
                    .role(Role::Heading)
                    .aria_label(heading)
                    .accessibility_id(format!("{base}.{name}.heading"))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .text_size(scaled(13.))
                    .child(heading),
            )
            .children(says.map(|text| {
                self.form_note(
                    format!("{base}-{name}-says"),
                    format!("{base}.{name}.says"),
                    Role::Paragraph,
                    text,
                )
                .into_any_element()
            }))
            .child(answers)
    }

    fn connection_section(
        &self,
        p: u64,
        base: &str,
        account: usize,
        policy: NetworkPolicy,
        cx: &gpui::App,
    ) -> gpui::Div {
        let no_tor = policy == NetworkPolicy::Tor && self.tor_gave_up(cx);
        let stopped = self.reroutes.left_stopped(account);
        let note = |name: &str, role, text: &'static str| {
            self.form_note(
                format!("{base}-connection-{name}"),
                format!("{base}.connection.{name}"),
                role,
                text,
            )
        };
        let mut answers = Vec::new();
        if stopped {
            answers.push(Answer::strong(
                "connect_as_before",
                "Connect as before".to_owned(),
                actions::ConnectAsBefore::default(),
            ));
        }
        if no_tor {
            answers.push(Answer::strong(
                "restart_tor",
                "Restart Tor".to_owned(),
                super::add_account::actions::Restart,
            ));
        }
        let rests = self.rest_words(account, cx);
        let at_rest = self.rests(account);
        if at_rest {
            answers.push(Answer::strong(
                "resume",
                "Connect".to_owned(),
                actions::Resume::default(),
            ));
        }
        // One that rests by the user's hand is paused again only to save it.
        if self.can_pause(account) && (!at_rest || self.rests.by_hand(account)) {
            answers.push(Answer::plain(
                "pause",
                "Pause".to_owned(),
                actions::Pause::default(),
            ));
        }
        answers.push(Answer::plain(
            "connection",
            "Change the connection".to_owned(),
            actions::Connection::default(),
        ));
        let circuits = self.uses_tor(account);
        if circuits {
            answers.push(Answer::plain(
                "new_circuit",
                "New Tor circuit".to_owned(),
                actions::NewTorCircuit::default(),
            ));
        }
        let exit = self.exit_of(account, cx);
        if exit.is_some() && !stopped {
            answers.push(Answer::plain(
                "new_exit",
                "New exit".to_owned(),
                actions::NewExit::default(),
            ));
        }
        answers.push(Answer::plain(
            "vpn_exits",
            "VPN exits…".to_owned(),
            super::exits_sheet::actions::Open,
        ));
        let state = if self.reroutes.runs(account) {
            note("state", Role::Status, "Reconnecting…")
        } else if stopped {
            note("state", Role::Alert, LEFT_STOPPED)
        } else if let Some(rests) = rests {
            note("state", Role::Status, rests)
        } else if no_tor {
            note("state", Role::Alert, NO_TOR)
        } else if exit.is_some() {
            note("state", Role::Paragraph, THROUGH_AN_EXIT)
        } else {
            note("state", Role::Paragraph, connected_words(policy))
        };
        let exit = exit.map(|mark| {
            [
                self.exit_line(&format!("{base}.connection"), &mark),
                note("exit_hides", Role::Note, what_it_hides(mark.list)),
                note("exit_needs_vpn", Role::Note, what_it_needs(mark.list)),
            ]
        });
        self.section(
            base,
            "connection",
            "Connection",
            None,
            div()
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .child(state)
                .children(exit.into_iter().flatten())
                .children(self.render_circuits(p, base, account, cx))
                .children(circuits.then(|| note("circuit", Role::Note, NEW_CIRCUIT)))
                .child(self.answers(p, base, answers, &[])),
        )
    }
}
