// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The form that changes how an account connects to its homeserver
//! ([D541](../../../../docs/architecture.md#decision-records)).
//!
//! It offers what an add would offer for this homeserver (`Offer`), with the
//! same words and warnings, and says what a change does to what the server
//! knows: going to Tor hides the address from then on and takes nothing
//! back, and leaving Tor shows it for good. `enter` connects that way
//! (`reroute.rs`); the account's tabs stay open.
//!
//! The addresses typed are identifiers: they are in no snapshot, log or
//! accessible text.

use gpui::{
    AnyElement, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, Subscription, Window,
};
use gpui_base::input::InputState;
use kyubi_core::add_account::HopWarnings;
use kyubi_core::egress::NetworkPolicy;
use kyubi_matrix::account::advice::Offer;
use kyubi_matrix::storage;
use kyubi_matrix::storage::exits::{ExitMark, Seeker};

use super::Workspace;
use super::account_page::over_tor;
use super::add_account::{
    self, CONNECTIONS, connection_arg, connection_name, connection_of, endpoint_typed, network,
    next_connection,
};
use super::add_account_view::{endpoint_label, hop_notes, route};
use super::exits::{FormExit, STILL_PICKING, lies_inside};
use super::questions::Answer;
use crate::accounts::{AccountModel, AccountsGlobal, Text};

/// The form's actions.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds an enum"
    )]

    use crate::workspace::add_account_actions::Connection;

    /// Choose how the account is to connect.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = account_connection)]
    pub struct UseConnection {
        /// The connection.
        pub connection: Connection,
    }

    gpui::actions!(
        account_connection,
        [
            /// Choose the next of the connections the account may have.
            NextConnection,
            /// Disconnect the account, and connect it the way the form
            /// says.
            Submit,
            /// Close the form and leave the connection as it is.
            Cancel,
        ]
    );
}

/// One of the form's actions, as [`Workspace::connection_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ConnectAct {
    Use(add_account::actions::Connection),
    Next,
    Submit,
    Cancel,
}

/// One panel's open form.
pub(super) struct ConnectionForm {
    /// The account, by its index in the window's accounts.
    pub(super) account: usize,
    offer: Offer,
    /// The connection chosen; one the offer allows.
    chosen: NetworkPolicy,
    /// The address of the user's own Tor, and what kyubi filled in there
    /// from the environment.
    socks: Entity<InputState>,
    filled: Option<String>,
    /// The address of a proxy.
    proxy: Entity<InputState>,
    /// The VPN exit the address of a proxy was filled in with.
    pub(super) exit: FormExit,
    /// Why nothing was changed at the last try.
    pub(super) problem: Option<SharedString>,
    /// What is drawn follows what is typed.
    _typed: [Subscription; 2],
}

impl ConnectionForm {
    /// The connection chosen.
    pub(super) const fn chosen(&self) -> NetworkPolicy {
        self.chosen
    }

    /// The field for the address `policy` connects through.
    pub(super) fn endpoint(&self, policy: NetworkPolicy) -> Option<&Entity<InputState>> {
        match policy {
            NetworkPolicy::TorExternal => Some(&self.socks),
            NetworkPolicy::Proxy => Some(&self.proxy),
            NetworkPolicy::Direct | NetworkPolicy::Tor => None,
        }
    }

    /// The address typed for the chosen connection.
    fn address(&self, cx: &gpui::App) -> Option<String> {
        let field = self.endpoint(self.chosen)?;
        Some(endpoint_typed(self.chosen, field, cx))
    }

    /// The VPN exit the form says now.
    fn exit(&self, cx: &gpui::App) -> Option<&ExitMark> {
        if self.chosen != NetworkPolicy::Proxy {
            return None;
        }
        self.exit.at(&self.address(cx)?)
    }

    fn warnings(&self, cx: &gpui::App) -> Option<HopWarnings> {
        if lies_inside(self.exit(cx)) {
            return None;
        }
        let address = self.address(cx)?;
        let unchanged =
            self.chosen == NetworkPolicy::TorExternal && self.filled.as_ref() == Some(&address);
        let accounts = cx.try_global::<AccountsGlobal>()?;
        accounts.0.hop_warnings(self.chosen, &address, unchanged)
    }

    /// The connection the form says, or what is missing for it.
    fn target(&self, cx: &gpui::App) -> Result<storage::NetworkPolicy, SharedString> {
        if self.exit.drawing() {
            return Err(STILL_PICKING.into());
        }
        let address = self.address(cx);
        if address.as_ref().is_some_and(String::is_empty) {
            return Err(add_account::Problem::Endpoint.text().into());
        }
        Ok(self
            .exit
            .named(network(self.chosen, address.unwrap_or_default())))
    }

    #[cfg(test)]
    pub(super) fn field(&self) -> Option<Entity<InputState>> {
        self.endpoint(self.chosen).cloned()
    }
}

/// An open form, without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionSnap {
    /// The account it is about, by its position from 1.
    pub account: usize,
    /// The connection the account has: `direct`, `tor`, `tor_external` or
    /// `proxy`.
    pub now: &'static str,
    /// The chosen one.
    pub connection: &'static str,
    /// Those the account may have.
    pub connections: Vec<&'static str>,
    /// How many characters the address it connects through holds, while its
    /// field is shown.
    pub endpoint_chars: Option<usize>,
    /// What the form warns of about that address: `resolves_name` and
    /// `clear_hop`.
    pub warnings: Vec<&'static str>,
    /// Whether that address is a VPN exit picked from a list.
    pub exit: bool,
    /// Whether the last try changed nothing.
    pub problem: bool,
}

/// What a change from `from` to `to` does to what the homeserver knows, and
/// whether that is a warning.
const fn change_words(from: NetworkPolicy, to: NetworkPolicy) -> Option<(bool, &'static str)> {
    use NetworkPolicy::{Direct, Proxy, Tor, TorExternal};
    match (from, to) {
        (Direct, Direct) | (Proxy, Proxy) | (Tor | TorExternal, Tor | TorExternal) => None,
        (Tor | TorExternal, Direct) => Some((
            true,
            "This takes the account off Tor. Its homeserver sees this computer's IP address from \
             then on, and can tie it to everything the account did over Tor. That cannot be taken \
             back.",
        )),
        (Tor | TorExternal, Proxy) => Some((
            true,
            "This takes the account off Tor. Its homeserver sees the proxy's IP address from then \
             on, and whoever runs the proxy sees yours.",
        )),
        (Proxy, Direct) => Some((
            true,
            "Its homeserver sees this computer's IP address from then on, which the proxy has \
             hidden so far. That cannot be taken back.",
        )),
        (Direct | Proxy, _) => Some((
            false,
            "This hides the IP address its homeserver sees now, from then on. The homeserver \
             keeps what it has seen before, and still knows the account and this device.",
        )),
    }
}

impl Workspace {
    /// Whether account manager `panel` holds the form open: its key context
    /// then says `connecting`.
    pub(super) fn changing_connection(&self, panel: u64) -> bool {
        self.account_page.connecting.contains_key(&panel)
    }

    /// `account::Connection`: the page, with the form open at the connection
    /// the account has.
    pub(super) fn open_connection(
        &mut self,
        number: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((panel, account)) = self.open_page(number, window, cx) else {
            return;
        };
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let (acct, now) = (model.acct, model.policy);
        let default = self.default_connection(cx);
        let manager = cx.try_global::<AccountsGlobal>().map(|g| &g.0);
        // A window without an account manager connects nothing.
        let offer = manager.map_or_else(
            || Some(add_account::offer_all(now)),
            |m| m.offer_to(acct, default),
        );
        let network = manager.and_then(|m| m.network_of(acct));
        let suggested = manager.and_then(|m| m.suggested_socks());
        let Some(offer) = offer else {
            self.status = Some("Refused: the list of accounts could not be read".into());
            cx.notify();
            return;
        };
        let base = format!("kyubi.panel.account_manager.{panel}.connection");
        let mut make = |label, placeholder, name: &str| {
            add_account::field(
                (label, placeholder),
                format!("{base}.{name}"),
                false,
                window,
                cx,
            )
        };
        let socks = make("Address of your Tor", "socks5h://127.0.0.1:9050", "socks");
        let proxy = make(
            "Address of the proxy",
            "socks5h://proxy.example.org:1080",
            "proxy",
        );
        let exit = FormExit::new(Seeker::Account(acct), network.as_ref());
        let (own, through) = match network {
            Some(storage::NetworkPolicy::TorExternal { external_socks }) => {
                (Some(external_socks), None)
            }
            Some(storage::NetworkPolicy::Proxy { url, .. }) => (None, Some(url)),
            Some(storage::NetworkPolicy::Direct | storage::NetworkPolicy::Tor) | None => {
                (None, None)
            }
        };
        let filled = own.is_none().then_some(suggested).flatten();
        for (field, text) in [(&socks, own.or_else(|| filled.clone())), (&proxy, through)] {
            if let Some(text) = text {
                field.update(cx, |state, cx| state.set_value(text, window, cx));
            }
        }
        let typed = [&socks, &proxy].map(|field| Self::redraw_as_typed(field, cx));
        self.account_page.devices.remove(&panel);
        self.account_page.connecting.insert(
            panel,
            ConnectionForm {
                account,
                offer,
                chosen: if offer.allows(now) {
                    now
                } else {
                    offer.preselected
                },
                socks,
                filled,
                proxy,
                exit,
                problem: None,
                _typed: typed,
            },
        );
        self.read_exit_lists(window, cx);
        self.data_revision += 1;
        self.focus_connection(panel, window, cx);
        cx.notify();
    }

    /// Puts the keys into the address the chosen connection asks for, or on
    /// the panel.
    pub(super) fn focus_connection(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let field = self.account_page.connecting.get(&panel);
        let field = field.and_then(|form| form.endpoint(form.chosen));
        if let Some(field) = field {
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        } else {
            self.sync_focus(window, cx);
        }
    }

    /// Carries out one of the form's actions on the focused panel's form.
    pub(super) fn connection_step(
        &mut self,
        act: ConnectAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let Some(form) = self.account_page.connecting.get_mut(&panel) else {
            return;
        };
        match act {
            ConnectAct::Next | ConnectAct::Use(_) => {
                let picked = match act {
                    ConnectAct::Use(connection) => connection_of(connection),
                    _ => next_connection(form.chosen, form.offer),
                };
                if form.offer.allows(picked) {
                    form.chosen = picked;
                    form.problem = None;
                    self.focus_connection(panel, window, cx);
                } else {
                    self.status = Some("Refused: this account cannot connect that way".into());
                }
            }
            ConnectAct::Submit => {
                let account = form.account;
                let done = form.target(cx).and_then(|to| {
                    self.reroute(account, Some(to.clone()), cx)?;
                    Ok(to)
                });
                match done {
                    Ok(to) => {
                        let form = self.account_page.connecting.remove(&panel);
                        if let Some(mut form) = form {
                            form.exit.hand_over(&to);
                        }
                        self.sync_focus(window, cx);
                    }
                    Err(why) => {
                        if let Some(form) = self.account_page.connecting.get_mut(&panel) {
                            form.problem = Some(why);
                        }
                    }
                }
            }
            ConnectAct::Cancel => {
                self.account_page.connecting.remove(&panel);
                self.sync_focus(window, cx);
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The panel's form, while it is open.
    pub(super) fn render_connection_form(&self, p: u64, cx: &gpui::App) -> Option<AnyElement> {
        let form = self.account_page.connecting.get(&p)?;
        let account = self.accounts.get(form.account)?;
        let base = format!("kyubi.panel.account_manager.{p}.connection");
        let title =
            Text::new(|reader| format!("How {} connects to its homeserver", account.name(reader)));
        let mut said = 0_usize;
        let mut note = |name: &str, role, text: SharedString| {
            said += 1;
            self.form_note(
                format!("{base}-note-{said}"),
                format!("{base}.{name}"),
                role,
                text,
            )
        };
        // A VPN exit says more of itself than any proxy.
        let way = form
            .exit(cx)
            .is_none()
            .then(|| note("route", Role::Paragraph, route(form.chosen).into()));
        let warnings: Vec<AnyElement> = hop_notes(form.warnings(cx))
            .map(|(name, text)| note(name, Role::Alert, text.into()))
            .collect();
        let change = change_words(account.policy, form.chosen).map(|(warns, text)| {
            let role = if warns { Role::Alert } else { Role::Note };
            note("change", role, text.into())
        });
        let problem = form
            .problem
            .clone()
            .map(|text| note("problem", Role::Alert, text));
        let submit = if over_tor(account.policy) && !over_tor(form.chosen) {
            "Connect without Tor"
        } else {
            "Connect this way"
        };
        let answers = vec![
            Answer::strong("submit", submit.to_owned(), actions::Submit),
            Answer::cancel(actions::Cancel),
        ];
        Some(
            self.question(Role::Dialog, &base, title.label)
                .key_context("AccountConnection")
                .child(super::navigator_view::id_wrap(
                    &title.drawn,
                    account.drawn_id().as_slice(),
                    &format!("{base}-text"),
                ))
                .child(self.connection_row(
                    p,
                    &base,
                    (form.offer, form.chosen),
                    |policy| {
                        Box::new(actions::UseConnection {
                            connection: connection_arg(policy),
                        })
                    },
                    || Box::new(actions::NextConnection),
                ))
                .children(form.endpoint(form.chosen).map(|field| {
                    self.add_field(endpoint_label(form.chosen), "AccountConnectionField", field)
                }))
                .children(way)
                .children(warnings)
                .children(
                    (form.chosen == NetworkPolicy::Proxy)
                        .then(|| {
                            let address = form.address(cx).unwrap_or_default();
                            self.render_exit_choice(p, &base, (&form.exit, &address))
                        })
                        .into_iter()
                        .flatten(),
                )
                .children(change)
                .children(problem)
                .child(self.answers(p, &base, answers, &[]))
                .into_any_element(),
        )
    }

    /// The form of account manager `p`, for the snapshot.
    pub(super) fn connection_snap(&self, p: u64, cx: &gpui::App) -> Option<ConnectionSnap> {
        let form = self.account_page.connecting.get(&p)?;
        Some(ConnectionSnap {
            account: form.account + 1,
            now: self
                .accounts
                .get(form.account)
                .map_or("", |a: &AccountModel| connection_name(a.policy)),
            connection: connection_name(form.chosen),
            connections: CONNECTIONS
                .into_iter()
                .filter(|policy| form.offer.allows(*policy))
                .map(connection_name)
                .collect(),
            endpoint_chars: form
                .endpoint(form.chosen)
                .map(|field| field.read(cx).value().chars().count()),
            warnings: hop_notes(form.warnings(cx)).map(|(name, _)| name).collect(),
            exit: form.exit(cx).is_some(),
            problem: form.problem.is_some(),
        })
    }
}
