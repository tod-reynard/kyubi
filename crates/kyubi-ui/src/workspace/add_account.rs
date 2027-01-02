// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The form that adds an account
//! ([accounts-and-crypto.md, Adding an account](../../../../docs/accounts-and-crypto.md#adding-an-account);
//! [ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views);
//! D310, D311). `add_account_view.rs` draws it.
//!
//! `account_manager::Add` (the navigator's `+`, and `a` in the account
//! manager) opens it in an account manager panel, and so does opening the
//! account manager while there is no account. It asks for the username,
//! which is the whole user ID (`@name:example.org`), a password, and how
//! the account connects: directly, over kyubi's own Tor, over a Tor the
//! user runs, or over a proxy. The core says which of these an account may
//! have, and the form offers no other (`Manager::offer`). The homeserver is
//! the one the username names, and the login must give that user
//! (`AddFailure::OtherUser`). A field for the homeserver's address is shown
//! on demand (`add_account::ToggleHomeserver`, `alt-h`) and after a try
//! that found no server.
//!
//! `tab` and `shift-tab` move between the fields, `enter` goes on to the
//! next one and from the password on logs in (`add_account::Submit`), and
//! `escape` closes the form, or stops the login that runs
//! (`add_account::Cancel`).
//!
//! `add_account::SubmitBrowser` (`alt-b`) logs in on a page of the
//! server's instead. kyubi never opens that page by itself: the form shows
//! its address, to be opened in the system's browser or copied into any
//! other, and takes the address the browser ended at, for one that cannot
//! reach kyubi. Under a Tor connection the page can only be copied (AA-7).
//! A server whose only such login is OAuth ends the try with a question,
//! since OAuth tells the server's operator that the user runs Kyubi;
//! `add_account::UseOAuth` (`ctrl-enter`) is the only thing that agrees,
//! and only for the very account and connection the question was about.
//!
//! Nothing is sent before one of these, discovery included. The password
//! leaves the field as the login starts, whatever comes of it. The form
//! logs nothing that was typed, the accessibility tree reads no value from
//! any field, and the snapshot tells lengths and no text. A password login
//! goes on when its form or panel is gone, while one that waits for the
//! browser stops with it. An outcome reaches only the form that sent it
//! ([`FormRef`]), never a later one in the same panel.

use std::collections::HashMap;
use std::sync::Arc;

use gpui::{AppContext as _, Context, Entity, Focusable as _, Role, Subscription, Window};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::add_account::{HeldAs, HopWarnings, Left, PageStep, held_as};
use kyubi_core::egress::{NetworkPolicy, PanelPolicy};
use kyubi_core::ids::UserId;
use kyubi_core::navigator::Step;
use kyubi_core::network::PolicySet;
use kyubi_matrix::account::actor::{AccountState, Events};
use kyubi_matrix::account::advice::Offer;
use kyubi_matrix::account::manager::{
    AddControl, AddFailed, AddFailure, AddNews, LoginBy, NewLogin, Started, left_name,
};
use kyubi_matrix::account::tor_service::{TorService, TorStatus};
use kyubi_matrix::storage;
use kyubi_matrix::storage::exits::{ExitMark, Seeker};

use super::exits::{FormExit, STILL_PICKING, lies_inside};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{AccountStart, Workspace, drain_events, link_opener, move_in, require_tor};
use crate::accounts::AccountsGlobal;
use crate::settings::SettingsGlobal;
use crate::views::ViewKind;

/// The form's actions, and the one that opens it.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument struct holds an enum"
    )]

    gpui::actions!(
        account_manager,
        [
            /// Add an account: opens the form for its username and password.
            Add,
        ]
    );
    gpui::actions!(
        add_account,
        [
            /// Go to the form's next field.
            NextField,
            /// Go to the form's previous field.
            PrevField,
            /// Show or hide the field for the homeserver's address, for a
            /// server that is not found by the name in the username.
            ToggleHomeserver,
            /// Choose the next of the connections the account may have.
            NextConnection,
            /// Log in with the password, and add the account.
            Submit,
            /// Log in on a page of the server's, in a browser of your
            /// choice, and add the account.
            SubmitBrowser,
            /// Log in through the browser with OAuth, which tells the
            /// server that you use Kyubi. Only after the form asked.
            UseOAuth,
            /// Open the login page in the system's browser.
            OpenPage,
            /// Copy the address of the login page, for a browser of your
            /// choice.
            CopyPage,
            /// Finish the login with the address the browser ended at. With
            /// none pasted, open the page, or copy its address where this
            /// account opens no pages.
            Answer,
            /// Stop the login, or close the form without adding an account.
            Cancel,
        ]
    );

    /// How a new account reaches its homeserver.
    #[derive(Clone, Copy, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema)]
    #[serde(rename_all = "kebab-case")]
    pub enum Connection {
        /// Directly.
        Direct,
        /// Over kyubi's own Tor.
        Tor,
        /// Over a Tor the user runs.
        TorExternal,
        /// Over a proxy.
        Proxy,
    }

    /// Choose how the new account connects.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = add_account)]
    pub struct UseConnection {
        /// The connection.
        pub connection: Connection,
    }

    gpui::actions!(
        tor,
        [
            /// Start kyubi's own Tor again. Every account that uses it
            /// reconnects.
            Restart,
        ]
    );
}

/// The connections in the order the form shows them.
pub(super) const CONNECTIONS: [NetworkPolicy; 4] = [
    NetworkPolicy::Direct,
    NetworkPolicy::Tor,
    NetworkPolicy::TorExternal,
    NetworkPolicy::Proxy,
];

/// A connection as snapshots and element ids name it.
pub(super) fn connection_name(policy: NetworkPolicy) -> &'static str {
    match policy {
        NetworkPolicy::Direct => "direct",
        NetworkPolicy::Tor => "tor",
        NetworkPolicy::TorExternal => "tor_external",
        NetworkPolicy::Proxy => "proxy",
    }
}

/// The argument of `add_account::UseConnection` for `policy`.
pub(super) fn connection_arg(policy: NetworkPolicy) -> actions::Connection {
    match policy {
        NetworkPolicy::Direct => actions::Connection::Direct,
        NetworkPolicy::Tor => actions::Connection::Tor,
        NetworkPolicy::TorExternal => actions::Connection::TorExternal,
        NetworkPolicy::Proxy => actions::Connection::Proxy,
    }
}

/// The connection `add_account::UseConnection` names.
pub(super) fn connection_of(connection: actions::Connection) -> NetworkPolicy {
    match connection {
        actions::Connection::Direct => NetworkPolicy::Direct,
        actions::Connection::Tor => NetworkPolicy::Tor,
        actions::Connection::TorExternal => NetworkPolicy::TorExternal,
        actions::Connection::Proxy => NetworkPolicy::Proxy,
    }
}

/// Every connection, for a window that cannot connect at all.
pub(super) const fn offer_all(preselected: NetworkPolicy) -> Offer {
    Offer {
        allowed: PolicySet {
            tor: true,
            tor_external: true,
            proxy: true,
            direct: true,
        },
        preselected,
    }
}

/// The connection after `policy` of those `offer` allows.
pub(super) fn next_connection(policy: NetworkPolicy, offer: Offer) -> NetworkPolicy {
    CONNECTIONS
        .into_iter()
        .cycle()
        .skip_while(|c| *c != policy)
        .skip(1)
        .take(CONNECTIONS.len())
        .find(|c| offer.allows(*c))
        .unwrap_or(policy)
}

/// One of the form's actions, as [`Workspace::add_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AddAct {
    Next,
    Prev,
    ToggleHomeserver,
    NextConnection,
    Connect(actions::Connection),
    Submit,
    SubmitBrowser,
    UseOAuth,
    OpenPage,
    CopyPage,
    Answer,
    Cancel,
}

/// Why the form is still open after a try.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Problem {
    /// The username or the password is empty; nothing was sent.
    Empty,
    /// The username is no whole user ID; nothing was sent.
    Username,
    /// Neither the username nor the address field names a server; nothing
    /// was sent.
    Server,
    /// The address of the proxy or of the user's Tor is empty; nothing was
    /// sent.
    Endpoint,
    /// The login did not add an account.
    Failed(AddFailure),
}

impl Problem {
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Empty => "empty",
            Self::Username => "username",
            Self::Server => "server",
            Self::Endpoint => "endpoint",
            Self::Failed(failure) => failure.name(),
        }
    }

    pub(super) fn text(self) -> &'static str {
        match self {
            Self::Empty => "Fill in the username and the password.",
            Self::Username => "Enter the whole username, such as @name:example.org.",
            Self::Server => {
                "Enter the whole username, such as @name:example.org, or the homeserver's address."
            }
            Self::Endpoint => "Fill in the address this account connects through.",
            Self::Failed(failure) => failure_text(failure),
        }
    }
}

/// What the form says of a login that added no account.
fn failure_text(failure: AddFailure) -> &'static str {
    match failure {
        AddFailure::Address => {
            "That is not a homeserver: enter a server name such as example.org, or its https \
             address."
        }
        AddFailure::ProxyAddress => {
            "That address cannot be used. Your own Tor needs one such as \
             socks5h://127.0.0.1:9050, with its port; a proxy needs one that starts with \
             socks5h://, http:// or https://."
        }
        AddFailure::NotAllowed => {
            "That homeserver cannot be used: it needs an https address, and an onion service \
             needs Tor and an address without a dot after .onion."
        }
        AddFailure::TorDown => {
            "Tor did not start or did not connect, so nothing was sent. If this network blocks \
             Tor, add bridges in the setting network.tor.bridges."
        }
        AddFailure::NoServer => {
            "No Matrix homeserver was found there. If its address differs from the name in the \
             username, enter it as the homeserver address."
        }
        AddFailure::NotThrough => {
            "No Matrix homeserver answered through the address this account connects through. \
             Check that your proxy or Tor runs there, then the server's name."
        }
        AddFailure::NoSlidingSync => {
            "That homeserver does not support simplified sliding sync, which is needed to read \
             rooms."
        }
        AddFailure::TorRequired => {
            "The setting network.tor.required is on, and this account would not use Tor. Nothing \
             was sent."
        }
        AddFailure::Credentials => "The homeserver refused the username or the password.",
        AddFailure::TooManyTries => {
            "The homeserver wants a pause before another try. Wait a few minutes."
        }
        AddFailure::NoPasswordLogin => {
            "The homeserver did not take the login: it may not offer password login. Try logging \
             in with the browser."
        }
        AddFailure::NoBrowserLogin => {
            "The homeserver offers no login through the browser. Use the password."
        }
        AddFailure::NeedsOAuth => {
            "This server's only login through the browser is OAuth, and OAuth tells the server \
             that you use Kyubi. Few people do, so it marks you: whoever runs the server can pick \
             out the accounts that use Kyubi and guess which belong to one person. The server \
             can keep that for good. If it takes passwords, log in with the password: that does \
             not name Kyubi."
        }
        AddFailure::BrowserRefused => "The server's page did not let you in.",
        AddFailure::AnswerRefused => {
            "The homeserver no longer takes this answer from the browser: it was used already, or \
             is too old. Log in with the browser again."
        }
        AddFailure::Closed => "The homeserver has closed or locked this user's account.",
        AddFailure::Login => "The homeserver did not complete the login. Try again later.",
        AddFailure::NoAnswer => "No answer to the login came back.",
        AddFailure::OtherUser => {
            "The homeserver logged in another user than the one entered. No account was added."
        }
        AddFailure::NotKept => {
            "The homeserver accepted the login, but the account could not be set up here. The \
             log says which step failed."
        }
        AddFailure::ExitTaken => {
            "Another account has this VPN exit by now, or Kyubi could not find out. Pick another \
             exit."
        }
        AddFailure::Stopped => "The login was stopped.",
        AddFailure::Local => {
            "The account could not be set up on this computer. The log says which step failed."
        }
    }
}

/// What the form says of what a login left behind on the server.
pub(super) fn left_text(left: Left) -> Option<&'static str> {
    match left {
        Left::Nothing | Left::Kept => None,
        Left::Unknown => Some(
            "The homeserver may have accepted it all the same. Before another try, look in \
             another client for a new device of this user and sign it out.",
        ),
        Left::Device => Some(
            "The new device could not be signed out. Before another try, sign it out in another \
             client.",
        ),
    }
}

/// One form that was opened: what a login that is out keeps of it. Panel
/// numbers are given again after a layout change, and a form can be closed
/// and opened again in one panel, so the number alone is not enough.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct FormRef {
    panel: u64,
    id: u64,
}

/// What a login goes to and how, without its secret: what the user agreed
/// to when they agree to OAuth.
#[derive(Clone, PartialEq, Eq)]
struct Target {
    homeserver: String,
    user: String,
    network: storage::NetworkPolicy,
}

/// A form's login that is out.
pub(super) struct Sending {
    /// Its hold on the login, while there is one.
    control: Option<AddControl>,
    target: Target,
    /// Whether the user has stopped it: its outcome is still awaited.
    pub(super) stopping: bool,
    /// Whether the account stays now, so that nothing stops it any more.
    pub(super) kept: bool,
    /// The page to log in on, once the server gave one and until the
    /// browser's answer is there.
    pub(super) page: Option<LoginPage>,
}

/// The server's page a login waits for.
pub(super) struct LoginPage {
    /// Its address: for the browser, the clipboard and the form's text
    /// alone.
    pub(super) address: String,
    /// What may be done with it (AA-7).
    pub(super) step: PageStep,
    /// Whether what was pasted last was no answer to this login.
    pub(super) not_an_answer: bool,
}

/// One panel's open form.
pub(super) struct AddForm {
    /// Which of the window's forms it is.
    id: u64,
    pub(super) user: Entity<InputState>,
    /// The homeserver's address, while its field is shown.
    pub(super) homeserver: Option<Entity<InputState>>,
    pub(super) password: Entity<InputState>,
    /// The address of the user's own Tor, and what kyubi filled in there.
    socks: Entity<InputState>,
    filled: Option<String>,
    /// The address of a proxy.
    proxy: Entity<InputState>,
    /// The VPN exit that address was filled in with.
    pub(super) exit: FormExit,
    /// The address the browser ended at.
    pub(super) answer: Entity<InputState>,
    /// The connection the user picked; until then the preselected one.
    picked: Option<NetworkPolicy>,
    /// The login that is out.
    pub(super) sending: Option<Sending>,
    pub(super) problem: Option<Problem>,
    /// What the last try left on the server.
    pub(super) left: Left,
    /// What the question about OAuth was asked for.
    asked: Option<Target>,
    /// What is drawn follows what is typed.
    typed: Vec<Subscription>,
}

impl AddForm {
    /// Whether the form shows the server's page rather than its fields.
    pub(super) fn page(&self) -> Option<&LoginPage> {
        self.sending.as_ref()?.page.as_ref()
    }

    /// The field for the address `policy` connects through.
    pub(super) fn endpoint(&self, policy: NetworkPolicy) -> Option<&Entity<InputState>> {
        match policy {
            NetworkPolicy::TorExternal => Some(&self.socks),
            NetworkPolicy::Proxy => Some(&self.proxy),
            NetworkPolicy::Direct | NetworkPolicy::Tor => None,
        }
    }

    /// The fields shown while the connection is `policy`, top to bottom.
    fn fields(&self, policy: NetworkPolicy) -> Vec<&Entity<InputState>> {
        if self.page().is_some() {
            return vec![&self.answer];
        }
        std::iter::once(&self.user)
            .chain(&self.homeserver)
            .chain(std::iter::once(&self.password))
            .chain(self.endpoint(policy))
            .collect()
    }

    /// The address typed for `policy`.
    pub(super) fn endpoint_text(&self, policy: NetworkPolicy, cx: &gpui::App) -> String {
        self.endpoint(policy)
            .map_or_else(String::new, |field| endpoint_typed(policy, field, cx))
    }

    /// The VPN exit the form says while the connection is `policy`.
    pub(super) fn exit(&self, policy: NetworkPolicy, cx: &gpui::App) -> Option<&ExitMark> {
        if policy != NetworkPolicy::Proxy {
            return None;
        }
        self.exit.at(&self.endpoint_text(policy, cx))
    }

    /// The homeserver as it is typed so far: its address, or the server the
    /// username names.
    fn server(&self, cx: &gpui::App) -> Option<String> {
        self.homeserver
            .as_ref()
            .map(|field| typed(field, cx))
            .filter(|address| !address.is_empty())
            .or_else(|| server_of(&typed(&self.user, cx)))
    }

    /// Where a login with what is typed goes, or what is missing for it.
    fn target(&self, policy: NetworkPolicy, cx: &gpui::App) -> Result<Target, Problem> {
        let user = typed(&self.user, cx);
        if !user.is_empty() && server_of(&user).is_none() {
            return Err(Problem::Username);
        }
        let homeserver = self.server(cx).ok_or(Problem::Server)?;
        let endpoint = self.endpoint_text(policy, cx);
        if self.endpoint(policy).is_some() && endpoint.is_empty() {
            return Err(Problem::Endpoint);
        }
        Ok(Target {
            homeserver,
            user,
            network: self.exit.named(network(policy, endpoint)),
        })
    }
}

/// The address typed in `field` for `policy`. The only scheme the user's own
/// Tor takes is `socks5h`, so an address without one gets it.
pub(super) fn endpoint_typed(
    policy: NetworkPolicy,
    field: &Entity<InputState>,
    cx: &gpui::App,
) -> String {
    let typed = typed(field, cx);
    if policy == NetworkPolicy::TorExternal && !typed.is_empty() && !typed.contains("://") {
        format!("socks5h://{typed}")
    } else {
        typed
    }
}

/// `policy` with the address it connects through, as the registry has it.
pub(super) fn network(policy: NetworkPolicy, endpoint: String) -> storage::NetworkPolicy {
    match policy {
        NetworkPolicy::Direct => storage::NetworkPolicy::Direct,
        NetworkPolicy::Tor => storage::NetworkPolicy::Tor,
        NetworkPolicy::TorExternal => storage::NetworkPolicy::TorExternal {
            external_socks: endpoint,
        },
        NetworkPolicy::Proxy => storage::NetworkPolicy::proxy(endpoint),
    }
}

/// What `field` holds, without the spaces around it.
pub(super) fn typed(field: &Entity<InputState>, cx: &gpui::App) -> String {
    field.read(cx).value().trim().to_owned()
}

/// The field for the homeserver's address in panel `panel`'s form.
fn homeserver_field(
    panel: u64,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    field(
        ("Homeserver address", "https://matrix.example.org"),
        format!("kyubi.panel.account_manager.{panel}.add.homeserver"),
        false,
        window,
        cx,
    )
}

/// The account manager panels' forms.
#[derive(Default)]
pub(super) struct AddForms {
    /// The open forms, by `PanelId`.
    open: HashMap<u64, AddForm>,
    /// How many the window has opened: the last one's `id`.
    opened: u64,
}

impl AddForms {
    /// Panel `panel`'s form, while it is open.
    pub(super) fn get(&self, panel: u64) -> Option<&AddForm> {
        self.open.get(&panel)
    }

    /// The form `form` names, while it is still open.
    fn get_mut(&mut self, form: FormRef) -> Option<&mut AddForm> {
        self.open.get_mut(&form.panel).filter(|f| f.id == form.id)
    }

    /// The VPN exit of panel `panel`'s form, while it is open.
    pub(super) fn exit_mut(&mut self, panel: u64) -> Option<&mut FormExit> {
        self.open.get_mut(&panel).map(|form| &mut form.exit)
    }

    /// How many logins wait for the user in the browser, not for a server.
    pub(super) fn waiting(&self) -> usize {
        self.open.values().filter(|f| f.page().is_some()).count()
    }
}

/// An open form, without its text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddSnap {
    /// How many characters the username field holds.
    pub user_chars: usize,
    /// How many characters the field for the homeserver's address holds,
    /// while it is shown.
    pub homeserver_chars: Option<usize>,
    /// Whether the password field holds anything.
    pub password: bool,
    /// The chosen connection: `direct`, `tor`, `tor_external` or `proxy`.
    pub connection: &'static str,
    /// The connections the account may have.
    pub connections: Vec<&'static str>,
    /// How many characters the address it connects through holds, while its
    /// field is shown.
    pub endpoint_chars: Option<usize>,
    /// What the form warns of about that address: `resolves_name` and
    /// `clear_hop`.
    pub warnings: Vec<&'static str>,
    /// Whether that address is a VPN exit picked from a list.
    pub exit: bool,
    /// Whether an account here is that user already: `here`, or `unknown`
    /// where an account's user cannot be read.
    pub signed_in: Option<&'static str>,
    /// Whether the login is out.
    pub sending: bool,
    /// Whether the user has stopped it.
    pub stopping: bool,
    /// What may be done with the login page, while the login waits for it:
    /// `open`, `ask_first`, `show_only` or `refuse`.
    pub page: Option<&'static str>,
    /// Whether what was pasted last was no answer to this login.
    pub not_an_answer: bool,
    /// Why the last try added no account.
    pub problem: Option<&'static str>,
    /// What the last try left on the server: `unknown` or `device`.
    pub left: Option<&'static str>,
}

/// A field of the form, named under the panel's `accessibility_id`. No
/// field's value is exposed: the username and the addresses are
/// identifiers.
pub(super) fn field(
    (label, placeholder): (&'static str, &'static str),
    id: String,
    masked: bool,
    window: &mut Window,
    cx: &mut Context<'_, Workspace>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx)
            .placeholder(placeholder)
            .masked(masked);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_accessibility_id(Some(id.into()))
                .with_value_exposed(false),
        );
        state
    })
}

/// The server part of a whole user ID, as the core splits it (ID-5), or
/// nothing when `user` is none.
fn server_of(user: &str) -> Option<String> {
    let id = UserId::parse(user).ok()?;
    id.as_str().get(id.colon() + 1..).map(str::to_owned)
}

/// What the status line says of a failed login.
fn failed_status(failed: &AddFailed) -> StatusLine {
    match failed.failure() {
        AddFailure::Stopped => "Login stopped".into(),
        AddFailure::NeedsOAuth => "The form asks about OAuth before it goes on".into(),
        AddFailure::TorDown => StatusLine::failed("Login failed: Tor did not connect"),
        AddFailure::OtherUser => StatusLine::failed(
            "Login refused: the homeserver logged in another user than the one entered",
        ),
        AddFailure::NotKept => StatusLine::failed(
            "The homeserver accepted the login, but the account could not be set up here",
        ),
        AddFailure::ExitTaken => {
            StatusLine::failed("Login refused: another account has this VPN exit")
        }
        _ => StatusLine::failed(format!("Login failed: {}", failed.error)),
    }
}

impl Workspace {
    /// `workspace::OpenAccountManager`: the account manager, and with no
    /// account to manage, its form. While the accounts of the registry are
    /// still being listed there may be some, so no form opens.
    pub(super) fn open_account_manager(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_in_preview(ViewKind::AccountManager.facts(), window, cx);
        if self.no_account() {
            self.open_add_form(window, cx);
        }
    }

    /// `account_manager::Add`: the account manager with its form open and
    /// the first field focused.
    pub(super) fn add_account(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_in_preview(ViewKind::AccountManager.facts(), window, cx);
        self.open_add_form(window, cx);
    }

    /// Opens the focused account manager's form and focuses it. One that is
    /// open already keeps what was typed.
    fn open_add_form(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        if self.manager_asks(panel) && !self.adding_account(panel) {
            self.status = Some("Refused: close the open dialog first (escape)".into());
            cx.notify();
            return;
        }
        // An open palette would keep the workspace from moving the keys on
        // from the form's field once the form's panel is covered or closed
        // (B279).
        if self.palette.is_some() {
            self.close_palette(window, cx);
        }
        self.account_page.devices.remove(&panel);
        self.exits.open.remove(&panel);
        if !self.adding.open.contains_key(&panel) {
            self.adding.opened += 1;
            let form = Self::new_add_form(self.adding.opened, panel, window, cx);
            self.adding.open.insert(panel, form);
            self.read_exit_lists(window, cx);
        }
        self.focus_add_field(panel, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// An empty form `id` for panel `panel`.
    fn new_add_form(
        id: u64,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> AddForm {
        let base = format!("kyubi.panel.account_manager.{panel}.add");
        let mut make = |label, placeholder, name: &str, masked| {
            field(
                (label, placeholder),
                format!("{base}.{name}"),
                masked,
                window,
                cx,
            )
        };
        let user = make("Username", "@name:example.org", "user", false);
        let password = make("Password", "", "password", true);
        let socks = make(
            "Address of your Tor",
            "socks5h://127.0.0.1:9050",
            "socks",
            false,
        );
        let proxy = make(
            "Address of the proxy",
            "socks5h://proxy.example.org:1080",
            "proxy",
            false,
        );
        let answer = make(
            "Address the browser ended at",
            "http://127.0.0.1:…",
            "answer",
            false,
        );
        let filled = cx
            .try_global::<AccountsGlobal>()
            .and_then(|accounts| accounts.0.suggested_socks());
        if let Some(address) = &filled {
            socks.update(cx, |state, cx| state.set_value(address, window, cx));
        }
        let typed = [&user, &socks, &proxy]
            .map(|field| Self::redraw_as_typed(field, cx))
            .into();
        AddForm {
            id,
            user,
            homeserver: None,
            password,
            socks,
            filled,
            proxy,
            exit: FormExit::new(Seeker::form(), None),
            answer,
            picked: None,
            sending: None,
            problem: None,
            left: Left::Nothing,
            asked: None,
            typed,
        }
    }

    /// The offered connections and the warnings follow what `field` holds.
    pub(super) fn redraw_as_typed(
        field: &Entity<InputState>,
        cx: &mut Context<'_, Self>,
    ) -> Subscription {
        cx.subscribe(field, |this, _, event: &InputEvent, cx| {
            if matches!(event, InputEvent::Change) {
                this.data_revision += 1;
                cx.notify();
            }
        })
    }

    /// Whether account manager `panel` holds its form open: its key context
    /// then says `adding`, and `login_page` once the server gave a page.
    pub(super) fn adding_account(&self, panel: u64) -> bool {
        self.adding.open.contains_key(&panel)
    }

    /// Whether `panel`'s form shows the server's login page.
    pub(super) fn login_page_shown(&self, panel: u64) -> bool {
        self.adding.get(panel).is_some_and(|f| f.page().is_some())
    }

    /// The connections `form` offers, and the chosen one: the user's pick
    /// while the core allows it, and else the preselected one.
    pub(super) fn connection(&self, form: &AddForm, cx: &gpui::App) -> (Offer, NetworkPolicy) {
        let default = self.default_connection(cx);
        let server = form.server(cx).unwrap_or_default();
        let offer = cx.try_global::<AccountsGlobal>().map_or(
            // A window without an account manager logs in nowhere.
            offer_all(default),
            |accounts| accounts.0.offer(self.window_profile(), &server, default),
        );
        let chosen = form
            .picked
            .filter(|picked| offer.allows(*picked))
            .unwrap_or(offer.preselected);
        (offer, chosen)
    }

    /// `network.connections.default_policy`; Tor where it cannot be read.
    pub(super) fn default_connection(&self, cx: &gpui::App) -> NetworkPolicy {
        use kyubi_settings::groups::{DefaultPolicy, Network};
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return NetworkPolicy::Direct;
        };
        let network = settings
            .0
            .stack(&kyubi_settings::store::Context::Window {
                profile: self.window_profile(),
            })
            .and_then(|stack| stack.group::<Network>());
        match network.map(|group| group.default_policy) {
            Ok(DefaultPolicy::Direct) => NetworkPolicy::Direct,
            Ok(DefaultPolicy::TorExternal) => NetworkPolicy::TorExternal,
            Ok(DefaultPolicy::Proxy) => NetworkPolicy::Proxy,
            Ok(DefaultPolicy::Tor) | Err(_) => NetworkPolicy::Tor,
        }
    }

    /// What the form warns of about the address `form` connects through.
    pub(super) fn endpoint_warnings(
        form: &AddForm,
        policy: NetworkPolicy,
        cx: &gpui::App,
    ) -> Option<HopWarnings> {
        if lies_inside(form.exit(policy, cx)) {
            return None;
        }
        let address = form.endpoint_text(policy, cx);
        let unchanged =
            policy == NetworkPolicy::TorExternal && form.filled.as_ref() == Some(&address);
        cx.try_global::<AccountsGlobal>()?
            .0
            .hop_warnings(policy, &address, unchanged)
    }

    /// Whether an account here is the user typed in `form` already (AA-6);
    /// nothing while no whole user ID is typed.
    pub(super) fn signed_in_as(&self, form: &AddForm, cx: &gpui::App) -> Option<HeldAs> {
        let user = typed(&form.user, cx);
        server_of(&user)?;
        let held: Vec<Option<String>> = self
            .accounts
            .iter()
            .filter(|account| !account.removed)
            .map(|account| account.user_id.clone())
            .collect();
        Some(held_as(&user, &held))
    }

    /// The question about OAuth stands only for what it was asked for.
    pub(super) fn shown_problem(
        form: &AddForm,
        policy: NetworkPolicy,
        cx: &gpui::App,
    ) -> Option<Problem> {
        form.problem.filter(|problem| {
            *problem != Problem::Failed(AddFailure::NeedsOAuth)
                || (form.asked.is_some() && form.target(policy, cx).ok() == form.asked)
        })
    }

    /// Focuses the first field of panel `panel`'s form.
    pub(super) fn focus_add_field(
        &self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(form) = self.adding.get(panel) else {
            return;
        };
        let (_, policy) = self.connection(form, cx);
        if let Some(field) = form.fields(policy).first() {
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// Carries out one of the form's actions on the focused panel's form.
    pub(super) fn add_step(
        &mut self,
        act: AddAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let Some(form) = self.adding.get(panel) else {
            return;
        };
        let (offer, policy) = self.connection(form, cx);
        // Of a login that is out, only its page and its end are left to act
        // on, and of a page only while there is one.
        let page = form.page().is_some();
        let refused = match act {
            AddAct::Next | AddAct::Prev | AddAct::Cancel => None,
            AddAct::OpenPage | AddAct::CopyPage | AddAct::Answer => {
                (!page).then_some("Refused: no login page is waiting")
            }
            AddAct::ToggleHomeserver
            | AddAct::NextConnection
            | AddAct::Connect(_)
            | AddAct::Submit
            | AddAct::SubmitBrowser
            | AddAct::UseOAuth => form
                .sending
                .is_some()
                .then_some("Refused: the login is running"),
        };
        if let Some(why) = refused {
            self.status = Some(why.into());
            cx.notify();
            return;
        }
        match act {
            AddAct::Next | AddAct::Prev => {
                self.move_add_field(panel, policy, act == AddAct::Next, window, cx);
                return;
            }
            AddAct::ToggleHomeserver => self.toggle_homeserver(panel, window, cx),
            AddAct::NextConnection => {
                self.pick_connection(panel, next_connection(policy, offer), offer, window, cx);
            }
            AddAct::Connect(connection) => {
                self.pick_connection(panel, connection_of(connection), offer, window, cx);
            }
            AddAct::Submit => self.submit_login(panel, policy, None, window, cx),
            AddAct::SubmitBrowser => self.submit_login(panel, policy, Some(false), window, cx),
            AddAct::UseOAuth => self.submit_login(panel, policy, Some(true), window, cx),
            AddAct::OpenPage => self.open_login_page(panel, cx),
            AddAct::CopyPage => self.copy_login_page(panel, cx),
            AddAct::Answer => self.answer_login(panel, window, cx),
            AddAct::Cancel => self.cancel_login(panel, window, cx),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `add_account::NextField` and `PrevField`.
    fn move_add_field(
        &self,
        panel: u64,
        policy: NetworkPolicy,
        on: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(form) = self.adding.get(panel) else {
            return;
        };
        let fields = form.fields(policy);
        let at = fields
            .iter()
            .position(|f| f.read(cx).focus_handle(cx).is_focused(window));
        let step = if on { Step::Next } else { Step::Prev };
        if let Some(field) = move_in(at, fields.len(), step).and_then(|i| fields.get(i)) {
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// `add_account::ToggleHomeserver`. Focus follows the field: into it as
    /// it appears, and to the username rather than nowhere as it goes.
    fn toggle_homeserver(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let hidden = self
            .adding
            .open
            .get_mut(&panel)
            .is_some_and(|form| form.homeserver.take().is_some());
        if !hidden {
            self.show_homeserver(panel, window, cx);
        }
        if let Some(form) = self.adding.get(panel) {
            let field = form.homeserver.as_ref().unwrap_or(&form.user);
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        }
    }

    /// Shows the field for the homeserver's address, unless it is shown.
    fn show_homeserver(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(form) = self.adding.open.get_mut(&panel) else {
            return;
        };
        if form.homeserver.is_none() {
            let field = homeserver_field(panel, window, cx);
            form.typed.push(Self::redraw_as_typed(&field, cx));
            form.homeserver = Some(field);
        }
    }

    /// Chooses `picked` where the core allows it. Focus goes to the address
    /// it asks for, and to the username when the field that had it goes.
    fn pick_connection(
        &mut self,
        panel: u64,
        picked: NetworkPolicy,
        offer: Offer,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !offer.allows(picked) {
            self.status = Some("Refused: this account cannot connect that way".into());
            return;
        }
        let Some(form) = self.adding.open.get_mut(&panel) else {
            return;
        };
        form.picked = Some(picked);
        let field = form.endpoint(picked).unwrap_or(&form.user);
        let handle = field.read(cx).focus_handle(cx);
        let left = [&form.socks, &form.proxy]
            .into_iter()
            .any(|field| field.read(cx).focus_handle(cx).is_focused(window));
        if form.endpoint(picked).is_some() || left {
            window.focus(&handle, cx);
        }
    }

    /// Sends the form: with its password, or for `oauth` through the
    /// browser, by OAuth only when the user has just agreed to it for what
    /// the form still holds (AA-11, D311).
    fn submit_login(
        &mut self,
        panel: u64,
        policy: NetworkPolicy,
        browser: Option<bool>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(form) = self.adding.open.get_mut(&panel) else {
            return;
        };
        if form.exit.drawing() {
            self.status = Some(STILL_PICKING.into());
            return;
        }
        let password = form.password.read(cx).value().to_string();
        let asked = form.asked.take();
        let empty = typed(&form.user, cx).is_empty() || password.is_empty();
        let target = if browser.is_none() && empty {
            Err(Problem::Empty)
        } else {
            form.target(policy, cx)
        };
        let target = match target {
            Ok(target) => target,
            Err(problem) => {
                form.problem = Some(problem);
                form.left = Left::Nothing;
                if problem == Problem::Server {
                    self.show_homeserver(panel, window, cx);
                }
                return;
            }
        };
        if browser == Some(true) && asked.as_ref() != Some(&target) {
            form.problem = None;
            self.status =
                Some("Refused: the form asks about OAuth first (log in with the browser)".into());
            return;
        }
        form.problem = None;
        form.left = Left::Nothing;
        let field = form.password.clone();
        let asked = FormRef { panel, id: form.id };
        let exit_of = form.exit.seeker();
        field.update(cx, |state, cx| state.set_value("", window, cx));
        let login = NewLogin {
            homeserver: target.homeserver.clone(),
            user: target.user.clone(),
            how: browser.map_or(LoginBy::Password(password), |oauth| LoginBy::Browser {
                oauth,
            }),
            profile: self.window_profile().to_owned(),
            network: target.network.clone(),
            exit_of: Some(exit_of),
        };
        let control = self.log_in(login, Some(asked), window, cx);
        if let Some(form) = self.adding.get_mut(asked) {
            form.sending = control.map(|control| Sending {
                control: Some(control),
                target,
                stopping: false,
                kept: false,
                page: None,
            });
        }
    }

    /// `add_account::Cancel`: stops the login that is out, whose outcome
    /// then says what it left, or closes the form.
    fn cancel_login(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(form) = self.adding.open.get_mut(&panel) else {
            return;
        };
        if let Some(sending) = &mut form.sending {
            if sending.kept {
                return;
            }
            sending.stopping = true;
            if let Some(control) = &sending.control {
                control.stop();
            }
            return;
        }
        let field = form.password.clone();
        field.update(cx, |state, cx| state.set_value("", window, cx));
        self.adding.open.remove(&panel);
        self.sync_focus(window, cx);
    }

    /// `add_account::OpenPage`: hands the login page to the system's
    /// browser, where the core lets this account (AA-7), asked again with
    /// `network.tor.required` as it stands, as for any link (LA-2, LA-6).
    fn open_login_page(&mut self, panel: u64, cx: &Context<'_, Self>) {
        let Some(sending) = self.adding.get(panel).and_then(|f| f.sending.as_ref()) else {
            return;
        };
        let Some(page) = &sending.page else {
            return;
        };
        let said = match page.step {
            PageStep::Open | PageStep::AskFirst => {
                let policy = self.login_policy(sending.target.network.kind(), cx);
                link_opener::open_in_browser(&page.address, policy, cx)
            }
            PageStep::ShowOnly { .. } | PageStep::Refuse => {
                Err("Refused: this account does not open pages in the browser; copy the link")
            }
        };
        self.status = Some(match said {
            Ok(()) => "Login page opened in the browser".into(),
            Err(why) => why.into(),
        });
    }

    /// What is known of the policy of an account that is not added yet.
    fn login_policy(&self, policy: NetworkPolicy, cx: &gpui::App) -> PanelPolicy {
        let network = cx.try_global::<SettingsGlobal>().and_then(|settings| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: self.window_profile(),
                })
                .and_then(|stack| stack.group::<kyubi_settings::groups::Tor>())
                .ok()
        });
        network.map_or(PanelPolicy::Unknown, |group| PanelPolicy::Known {
            policy,
            require_tor: group.required,
        })
    }

    /// `add_account::CopyPage`. The link names the homeserver and logs in
    /// nobody by itself: what answers it is sent to kyubi alone.
    fn copy_login_page(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(page) = self.adding.get(panel).and_then(AddForm::page) else {
            return;
        };
        if page.step == PageStep::Refuse {
            self.status = Some("Refused: that is no web page".into());
            return;
        }
        let address = page.address.clone();
        self.status = Some(StatusLine::copied(
            "Login link",
            crate::clipboard::copy(&address, None, cx),
        ));
    }

    /// `add_account::Answer`: gives the login the address that was pasted.
    fn answer_login(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(form) = self.adding.open.get_mut(&panel) else {
            return;
        };
        let field = form.answer.clone();
        let text = typed(&field, cx);
        let Some(sending) = &mut form.sending else {
            return;
        };
        let Some(page) = &mut sending.page else {
            return;
        };
        if text.is_empty() {
            match page.step {
                PageStep::Open | PageStep::AskFirst => self.open_login_page(panel, cx),
                PageStep::ShowOnly { .. } | PageStep::Refuse => self.copy_login_page(panel, cx),
            }
            return;
        }
        page.not_an_answer = false;
        if let Some(control) = &sending.control {
            control.answer(text);
        }
        // It holds the login's code: it leaves the field as the password does.
        field.update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// Runs a login through the account manager `kyubi` installed, then
    /// mirrors the new account and drains its events. `form` is the account
    /// manager's form that asked, which hears how it goes. The answer holds
    /// the login, or is nothing when none runs.
    pub(super) fn log_in(
        &mut self,
        login: NewLogin,
        form: Option<FormRef>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<AddControl> {
        let Some(manager) = cx.try_global::<AccountsGlobal>().map(|g| Arc::clone(&g.0)) else {
            self.status = Some("Refused: no account manager in this build".into());
            cx.notify();
            return None;
        };
        // The login is built with the profile's settings as they are now, not
        // as they were when the profile was activated.
        match crate::stage::profile_settings(&login.profile, cx) {
            Ok(Some(settings)) => manager.set_profile(&login.profile, settings.client),
            // Without a reader, as in tests, it keeps what it was told.
            Ok(None) => {}
            Err(why) => {
                self.status = Some(StatusLine::refused(format!("Refused: {why}")));
                cx.notify();
                return None;
            }
        }
        // One that is under way hears of it too, and so does this one if the
        // setting cannot be read.
        if require_tor::profile_requires_tor(&login.profile, cx) {
            manager.require_tor(&login.profile);
        }
        let kyubi_matrix::account::manager::AddRun {
            outcome,
            mut news,
            control,
        } = manager.add(login);
        self.pending_logins += 1;
        self.status = None;
        cx.notify();
        if let Some(form) = form {
            cx.spawn_in(window, async move |this, cx| {
                while let Some(told) = news.recv().await {
                    let shown = this.in_place(cx, |this, window, cx| {
                        this.login_news(form, told, window, cx);
                    });
                    if shown.is_err() {
                        return;
                    }
                }
            })
            .detach();
        }
        cx.spawn_in(window, async move |this, cx| {
            let result = outcome.await.unwrap_or_else(|_| Err(AddFailed::dropped()));
            let started = this.in_place(cx, |this, window, cx| {
                this.pending_logins = this.pending_logins.saturating_sub(1);
                this.data_revision += 1;
                cx.notify();
                match result {
                    Ok(started) => Some(this.login_added(started, form, window, cx)),
                    Err(failed) => {
                        if let Some(form) = form {
                            let (why, left) = (failed.failure(), failed.left);
                            this.account_not_added(form, why, left, window, cx);
                        }
                        this.status = Some(failed_status(&failed));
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
        Some(control)
    }

    /// Mirrors the account a login added, and tells its form.
    fn login_added(
        &mut self,
        started: Started,
        form: Option<FormRef>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> (usize, Events) {
        self.status = None;
        let index = self.account_started(
            AccountStart {
                acct: started.acct,
                user_id: started.user_id,
                handle: Arc::new(started.handle),
                added: started.added,
                profile: started.profile,
                homeserver: started.homeserver,
                network: started.network,
                state: AccountState::Starting,
            },
            cx,
        );
        if let Some(form) = form {
            self.account_added(form, index, window, cx);
        }
        (index, started.events)
    }

    /// What the login of `form` told it on the way.
    pub(super) fn login_news(
        &mut self,
        asked: FormRef,
        news: AddNews,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let in_form = self.in_add_fields(asked.panel, window, cx);
        let Some(sending) = self
            .adding
            .get_mut(asked)
            .and_then(|form| form.sending.as_mut())
        else {
            return;
        };
        match news {
            AddNews::Page { address, step } => {
                sending.page = Some(LoginPage {
                    address,
                    step,
                    not_an_answer: false,
                });
                if in_form {
                    self.focus_add_field(asked.panel, window, cx);
                }
            }
            AddNews::NotAnAnswer => {
                if let Some(page) = &mut sending.page {
                    page.not_an_answer = true;
                }
            }
            AddNews::Answered => {
                sending.page = None;
                if in_form {
                    self.focus_add_field(asked.panel, window, cx);
                }
            }
            AddNews::Kept => {
                sending.kept = true;
                sending.stopping = false;
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Whether focus is in one of the fields of `panel`'s form, shown or
    /// not: focus follows when the form shows other fields.
    fn in_add_fields(&self, panel: u64, window: &Window, cx: &gpui::App) -> bool {
        self.adding.get(panel).is_some_and(|form| {
            [
                &form.user,
                &form.password,
                &form.socks,
                &form.proxy,
                &form.answer,
            ]
            .into_iter()
            .chain(&form.homeserver)
            .any(|field| field.read(cx).focus_handle(cx).is_focused(window))
        })
    }

    /// The login of `form` added account `index`. While the form is still
    /// open, it closes, its account manager selects the account, the
    /// navigator browses it, and focus stays
    /// in the panel the form was in; otherwise the user has gone on to
    /// something else, and only the status line tells.
    pub(super) fn account_added(
        &mut self,
        form: FormRef,
        index: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.notice = Some("Account added".into());
        if self.adding.get_mut(form).is_none() {
            return;
        }
        self.adding.open.remove(&form.panel);
        self.select_in_manager(form.panel, index);
        self.browse_account(index, cx);
        if self.layout.focused_panel().raw() == form.panel {
            self.sync_focus(window, cx);
        }
    }

    /// The login of `form` added no account: the form says why and what the
    /// server may still hold, with all but the password kept, if it is
    /// still open. A login the user stopped has no reason to give. When no
    /// server was found it also shows the field for the server's address.
    /// Focus stays where it is, unless the login page went from under it.
    pub(super) fn account_not_added(
        &mut self,
        asked: FormRef,
        failure: AddFailure,
        left: Left,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(form) = self.adding.get_mut(asked) else {
            return;
        };
        let sent = form.sending.take();
        form.problem = (failure != AddFailure::Stopped).then_some(Problem::Failed(failure));
        form.left = left;
        let answer = form.answer.clone();
        if failure == AddFailure::NeedsOAuth {
            form.asked = sent.map(|sent| sent.target);
        }
        if failure == AddFailure::NoServer {
            self.show_homeserver(asked.panel, window, cx);
        }
        if answer.read(cx).focus_handle(cx).is_focused(window) {
            self.focus_add_field(asked.panel, window, cx);
        }
        answer.update(cx, |state, cx| state.set_value("", window, cx));
    }

    /// Forgets the forms of panels that are gone. `live` lists the open
    /// panels' raw IDs. A password login that is out goes on; one that
    /// waits for the browser stops, as nobody could answer it.
    pub(super) fn keep_add_forms(&mut self, live: &[u64]) {
        self.adding.open.retain(|raw, _| live.contains(raw));
    }

    /// The form of account manager `p`, for the snapshot.
    pub(super) fn add_snap(&self, p: u64, cx: &gpui::App) -> Option<AddSnap> {
        let form = self.adding.get(p)?;
        let chars = |field: &Entity<InputState>| field.read(cx).value().chars().count();
        let (offer, policy) = self.connection(form, cx);
        let warned = Self::endpoint_warnings(form, policy, cx);
        let warnings = [
            (warned.is_some_and(|w| w.resolves_name), "resolves_name"),
            (warned.is_some_and(|w| w.clear_hop), "clear_hop"),
        ];
        let page = form.page();
        Some(AddSnap {
            user_chars: chars(&form.user),
            homeserver_chars: form.homeserver.as_ref().map(chars),
            password: chars(&form.password) > 0,
            connection: connection_name(policy),
            connections: CONNECTIONS
                .into_iter()
                .filter(|c| offer.allows(*c))
                .map(connection_name)
                .collect(),
            endpoint_chars: form.endpoint(policy).map(chars),
            warnings: warnings
                .into_iter()
                .filter_map(|(warned, name)| warned.then_some(name))
                .collect(),
            exit: form.exit(policy, cx).is_some(),
            signed_in: match self.signed_in_as(form, cx) {
                Some(HeldAs::At(_)) => Some("here"),
                Some(HeldAs::CannotTell) => Some("unknown"),
                Some(HeldAs::NotHeld) | None => None,
            },
            sending: form.sending.is_some(),
            stopping: form.sending.as_ref().is_some_and(|s| s.stopping),
            page: page.map(|page| match page.step {
                PageStep::Open => "open",
                PageStep::AskFirst => "ask_first",
                PageStep::ShowOnly { .. } => "show_only",
                PageStep::Refuse => "refuse",
            }),
            not_an_answer: page.is_some_and(|page| page.not_an_answer),
            problem: Self::shown_problem(form, policy, cx).map(Problem::name),
            left: left_text(form.left).map(|_| left_name(form.left)),
        })
    }

    /// Draws the window again as the application's Tor changes.
    #[expect(
        clippy::unused_self,
        reason = "called on the window that draws the status"
    )]
    pub(super) fn watch_tor(
        &self,
        manager: &kyubi_matrix::account::manager::Manager,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(mut status) = manager.tor().map(TorService::status) else {
            return;
        };
        cx.spawn(async move |this, cx| {
            // It may have begun before this window.
            while this.update(cx, Self::tor_moved).is_ok() {
                if status.changed().await.is_err() {
                    return;
                }
                let _updated = this.update(cx, |_, cx| cx.notify());
            }
        })
        .detach();
    }

    /// `tor::Restart`.
    pub(super) fn restart_tor(&mut self, cx: &mut Context<'_, Self>) {
        self.status = Some(if self.tor_gave_up(cx) {
            if let Some(tor) = cx
                .try_global::<AccountsGlobal>()
                .and_then(|accounts| accounts.0.tor())
            {
                tor.restart();
            }
            "Tor restarts".into()
        } else {
            "Refused: no account uses Kyubi's own Tor now".into()
        });
        cx.notify();
    }

    /// Whether kyubi's own Tor has given up while an account needs it. Until
    /// then it starts again by itself (RS-5), and a restart does nothing.
    pub(super) fn tor_gave_up(&self, cx: &gpui::App) -> bool {
        matches!(self.tor_status(cx), Some(TorStatus::GaveUp { .. }))
    }

    /// How kyubi's own Tor is doing.
    #[cfg_attr(
        not(test),
        expect(
            clippy::unused_self,
            reason = "the window's view of the application's one helper"
        )
    )]
    pub(super) fn tor_status(&self, cx: &gpui::App) -> Option<TorStatus> {
        #[cfg(test)]
        if self.tor_for_tests.is_some() {
            return self.tor_for_tests.clone();
        }
        let tor = cx.try_global::<AccountsGlobal>()?.0.tor()?;
        tor.status().borrow().clone()
    }

    /// The fields of account manager `panel`'s form, for a view test.
    #[cfg(test)]
    pub(super) fn add_fields(&self, panel: u64, cx: &gpui::App) -> Option<Vec<Entity<InputState>>> {
        let form = self.adding.get(panel)?;
        let (_, policy) = self.connection(form, cx);
        Some(form.fields(policy).into_iter().cloned().collect())
    }

    /// Account manager `panel`'s form as a login that is out holds it, for
    /// a view test.
    #[cfg(test)]
    pub(super) fn add_sent(&mut self, panel: u64, cx: &gpui::App) -> Option<FormRef> {
        let form = self.adding.get(panel)?;
        let (_, policy) = self.connection(form, cx);
        let form = self.adding.open.get_mut(&panel)?;
        form.sending = Some(Sending {
            control: None,
            target: form.target(policy, cx).ok()?,
            stopping: false,
            kept: false,
            page: None,
        });
        Some(FormRef { panel, id: form.id })
    }
}

#[cfg(test)]
impl AddForms {
    /// The panels this keeps state for, by what it keeps, for the
    /// workspace walk's check that each names a live panel.
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![("AddForms.open", self.open.keys().copied().collect())]
    }
}
