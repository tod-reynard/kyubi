// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Adding an account
//! ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#adding-an-account),
//! D310): the login over the account's own route, by password or through
//! the browser, and the undoing of an add that stopped or failed.
//!
//! An add goes through the stages of [`Reached`], in this order: the store
//! key and directories are made (`Stores`), the one login request leaves
//! (`Sent`), the server accepts it (`Accepted`), the session is stored and
//! the registry entry written (`Recorded`), and the account publishes its
//! cross-signing identity (`Published`). From then on the account is kept,
//! whatever fails: its stores hold the only copy of its identity's keys.
//! What a stop may drop, what is undone and what is left behind at each
//! stage are the core's (`kyubi_core::add_account`, AA-1 to AA-4); this
//! file carries its answers out.
//!
//! A login through the browser waits for the user to come back from the
//! page. The answer comes to a listener on this machine's loopback address,
//! or as the address the user pastes: from another browser on another
//! machine, or from Tor Browser, which refuses loopback addresses.

use std::future::Future;
use std::sync::Arc;
use std::time::Duration;

use kyubi_core::add_account::{
    BrowserMethod, Left, PageStep, Reached, browser_method, left_behind, login_page, may_drop,
    same_user, undo,
};
use kyubi_core::egress::{NetworkPolicy as PolicyKind, Stage};
use kyubi_net::{LoopbackListener, SocksSlots};
use matrix_sdk::reqwest::Url;
use matrix_sdk::ruma::UserId;
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::{Client, ClientBuildError, SessionTokens};
use tokio::sync::{mpsc, oneshot, watch};
use tracing::Instrument as _;

use super::actor::{AccountEvent, ActorHandle, FactsTimer, Halt, StateCell, prepare};
use super::login::{self, Answer, BrowserKind, BrowserLogin, Offered};
use super::manager::{ClientSettings, Launch, Shared, launch};
use super::removal::RemovalPlaces;
use super::tor_service::AccountTor;
use super::{
    AccountDirs, BuildError, ClientSpec, LoginError, Versions, decide, may_stay_connected,
    resolved_homeserver, url_parts,
};
use crate::fault::{self, Cause, Fault};
use crate::log_events;
use crate::storage::exits::Seeker;
use crate::storage::{
    AcctId, Added, BookError, NetworkPolicy, SessionError, StoreError, StoreKey, StoredSession,
};

/// A login to run.
pub struct NewLogin {
    /// The server name or homeserver URL as the user typed it; the login
    /// resolves it (`.well-known` discovery).
    pub homeserver: String,
    /// The user name or full user ID; may be empty for a login through the
    /// browser. A login that gives another user than a full user ID names
    /// adds no account.
    pub user: String,
    /// How the user proves who they are.
    pub how: LoginBy,
    /// The profile of the window the login was started from, which the
    /// account joins (D37).
    pub profile: String,
    /// How the account reaches the network, from its first request on.
    pub network: NetworkPolicy,
    /// Whom the VPN exit `network` may be was drawn for. It is refused
    /// before the first request where somebody else has or holds it
    /// (D1390), and held for the account from then on.
    pub exit_of: Option<Seeker>,
}

/// How a login proves who the user is.
pub enum LoginBy {
    /// With this password; dropped once the login and the SDK's encryption
    /// setup, which answers the server's challenge with it, are over.
    Password(String),
    /// On a page of the server's, in a browser.
    Browser {
        /// Whether the user agreed to a login by OAuth, which tells the
        /// server that they use Kyubi (D311). Without it, a server that
        /// offers nothing else ends the login with
        /// [`AddError::NeedsOAuth`], and nothing has told it.
        oauth: bool,
    },
}

impl std::fmt::Debug for NewLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NewLogin").finish_non_exhaustive()
    }
}

/// A password login of a `direct` account.
pub struct PasswordLogin {
    /// As [`NewLogin::homeserver`].
    pub homeserver: String,
    /// As [`NewLogin::user`].
    pub user: String,
    /// The password.
    pub password: String,
    /// As [`NewLogin::profile`].
    pub profile: String,
}

impl From<PasswordLogin> for NewLogin {
    fn from(login: PasswordLogin) -> Self {
        Self {
            homeserver: login.homeserver,
            user: login.user,
            how: LoginBy::Password(login.password),
            profile: login.profile,
            network: NetworkPolicy::Direct,
            exit_of: None,
        }
    }
}

impl std::fmt::Debug for PasswordLogin {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PasswordLogin").finish_non_exhaustive()
    }
}

/// A newly added account. It runs, or its first event says why not: once
/// its identity may be published it is kept, and starts again with kyubi.
pub struct Started {
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// Its user ID, for the window to draw and nothing else (D92).
    pub user_id: Option<String>,
    /// The actor's handle.
    pub handle: ActorHandle,
    /// The actor's events, for the UI to drain.
    pub events: mpsc::UnboundedReceiver<AccountEvent>,
    /// The homeserver the account is on, as the registry records it (the
    /// URL resolved at login), for the automation endpoint's
    /// fixture-session check.
    pub homeserver: String,
    /// The label and order the registry gave it.
    pub added: Added,
    /// The profile it belongs to.
    pub profile: String,
    /// Its network policy, as the registry records it.
    pub network: NetworkPolicy,
}

/// Why an account was not added. Messages name the step only.
#[derive(Debug, thiserror::Error)]
pub enum AddError {
    /// The store key could not be made.
    #[error("the store key could not be created")]
    Key(#[source] StoreError),
    /// Login failed, or the core refused the homeserver.
    #[error("the login failed")]
    Login(#[source] LoginError),
    /// The core refused the account because `network.tor.required` is on and
    /// it would not use Tor (NP-4). Nothing was sent, or, when the setting
    /// came on during the login, nothing more.
    #[error("network.tor.required is on, and the new account would not use Tor")]
    TorRequired,
    /// The server logged in another user than the whole user ID that was
    /// typed.
    #[error("the server logged in another user than the one typed")]
    OtherUser,
    /// No homeserver answered through the user's proxy or own Tor.
    #[error("no homeserver answered through the address the account connects through")]
    NotThrough,
    /// The server offers no login through the browser.
    #[error("the server offers no login through the browser")]
    NoBrowserLogin,
    /// The server's only login through the browser is by OAuth, and the
    /// user has not agreed to it.
    #[error("the server offers only OAuth, which the user has not agreed to")]
    NeedsOAuth,
    /// The server's page answered that the user was not let in.
    #[error("the login was refused in the browser")]
    BrowserRefused,
    /// No port of the loopback address could be listened on.
    #[error("nothing could listen for the browser's answer")]
    Listen(#[source] std::io::Error),
    /// The user stopped the login.
    #[error("the login was stopped")]
    Stopped,
    /// The session could not be stored.
    #[error("the session could not be stored")]
    Session(#[source] SessionError),
    /// The account could not be recorded in the registry.
    #[error("the account could not be recorded in the registry")]
    Registry(#[source] BookError),
    /// The VPN exit it was to log in through is another account's, or who
    /// has it is not known.
    #[error("the VPN exit is not free")]
    Exit(#[source] BookError),
    /// The runtime dropped the task.
    #[error("the login task ended without an answer")]
    Dropped,
    /// The login's runtime could not be made.
    #[error("the login's threads could not be started")]
    Runtime(#[source] std::io::Error),
    /// The operating system's random source gave no seed or slot.
    #[error("no random seed for the account")]
    Seed,
}

/// Why an account was not added, as far as a person can act on it: what the
/// add-account form says. It names no server and no user. What the add left
/// behind is said beside it ([`AddFailed::left`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AddFailure {
    /// The homeserver is neither a server name nor a URL.
    Address,
    /// The proxy's address, or that of the user's own Tor, is missing, not
    /// a URL, or of a scheme the policy does not take (NP-3, NP-8).
    ProxyAddress,
    /// The core refused the homeserver (NP-1, NP-2): not `https`, or an
    /// onion service without Tor.
    NotAllowed,
    /// Tor did not start or connect.
    TorDown,
    /// No Matrix homeserver answered at that address.
    NoServer,
    /// None answered through the user's proxy or own Tor, either of which
    /// may be what does not work.
    NotThrough,
    /// The server offers no simplified sliding sync (D13).
    NoSlidingSync,
    /// `network.tor.required` is on (NP-4).
    TorRequired,
    /// The server refused the user name or the password.
    Credentials,
    /// The server asks to wait before another try.
    TooManyTries,
    /// The server takes no login of the kind asked for.
    NoPasswordLogin,
    /// The server offers no login through the browser.
    NoBrowserLogin,
    /// The server's only login through the browser is by OAuth, which the
    /// user has to agree to first (D311).
    NeedsOAuth,
    /// The server's page did not let the user in.
    BrowserRefused,
    /// The server refused what the browser brought back: it was used
    /// already, or is too old.
    AnswerRefused,
    /// The server closed or locked the user's account.
    Closed,
    /// The server answered that it did not complete the login, for another
    /// reason.
    Login,
    /// No answer to the login was read.
    NoAnswer,
    /// The server logged in another user than the one typed.
    OtherUser,
    /// The server accepted the login, and the account could not be kept
    /// here.
    NotKept,
    /// Another account has the VPN exit by now, or that is not known.
    ExitTaken,
    /// The user stopped the login.
    Stopped,
    /// This computer could not set the account up.
    Local,
}

impl AddFailure {
    /// The failure's name, for the semantic snapshot and the log.
    #[must_use]
    pub fn name(self) -> &'static str {
        match self {
            Self::Address => "address",
            Self::ProxyAddress => "proxy_address",
            Self::NotAllowed => "not_allowed",
            Self::TorDown => "tor_down",
            Self::NoServer => "no_server",
            Self::NotThrough => "not_through",
            Self::NoSlidingSync => "no_sliding_sync",
            Self::TorRequired => "tor_required",
            Self::Credentials => "credentials",
            Self::TooManyTries => "too_many_tries",
            Self::NoPasswordLogin => "no_password_login",
            Self::NoBrowserLogin => "no_browser_login",
            Self::NeedsOAuth => "needs_oauth",
            Self::BrowserRefused => "browser_refused",
            Self::AnswerRefused => "answer_refused",
            Self::Closed => "closed",
            Self::Login => "login",
            Self::NoAnswer => "no_answer",
            Self::OtherUser => "other_user",
            Self::NotKept => "not_kept",
            Self::ExitTaken => "exit_taken",
            Self::Stopped => "stopped",
            Self::Local => "local",
        }
    }

    /// Converts the server's error code for a refused login (Client-Server
    /// API, `POST /_matrix/client/v3/login`). `broken` says the server
    /// answered with its own fault (a 5xx status), whatever its code.
    fn from_code(kind: Option<&ErrorKind>, broken: bool) -> Self {
        match kind {
            _ if broken => Self::Login,
            Some(ErrorKind::Forbidden) => Self::Credentials,
            Some(ErrorKind::LimitExceeded(_)) => Self::TooManyTries,
            Some(ErrorKind::Unrecognized | ErrorKind::Unknown) => Self::NoPasswordLogin,
            Some(ErrorKind::UserDeactivated | ErrorKind::UserLocked) => Self::Closed,
            _ => Self::Login,
        }
    }
}

/// The name of what an add left behind, for the semantic snapshot and the
/// log.
#[must_use]
pub fn left_name(left: Left) -> &'static str {
    match left {
        Left::Nothing => "nothing",
        Left::Unknown => "unknown",
        Left::Device => "device",
        Left::Kept => "kept",
    }
}

impl AddError {
    /// What the failure comes to, for the form.
    #[must_use]
    pub fn failure(&self) -> AddFailure {
        match self {
            Self::TorRequired => AddFailure::TorRequired,
            Self::Login(LoginError::Build(error)) => match error {
                BuildError::BadUrl("proxy") => AddFailure::ProxyAddress,
                BuildError::BadUrl(_) => AddFailure::Address,
                BuildError::Refused(r) if r.proxy_missing || r.proxy_scheme || r.proxy_port => {
                    AddFailure::ProxyAddress
                }
                BuildError::Refused(_) | BuildError::Denied => AddFailure::NotAllowed,
                BuildError::Tor(_) => AddFailure::TorDown,
                BuildError::Unsupported => AddFailure::NoSlidingSync,
                // The stores are opened before the server is asked.
                BuildError::Http(_)
                | BuildError::Databases(_)
                | BuildError::DatabaseShut
                | BuildError::Build(ClientBuildError::SqliteStore(_)) => AddFailure::Local,
                BuildError::Versions(_) | BuildError::Build(_) => AddFailure::NoServer,
            },
            Self::Login(LoginError::Rejected(error)) => {
                error
                    .as_client_api_error()
                    .map_or(AddFailure::NoAnswer, |answer| {
                        AddFailure::from_code(
                            answer.error_kind(),
                            answer.status_code.is_server_error(),
                        )
                    })
            }
            Self::Login(LoginError::GrantRejected(error)) => {
                match error.as_client_api_error() {
                    Some(answer) => match AddFailure::from_code(
                        answer.error_kind(),
                        answer.status_code.is_server_error(),
                    ) {
                        AddFailure::Credentials => AddFailure::AnswerRefused,
                        // The server took this kind of login a moment ago.
                        AddFailure::NoPasswordLogin => AddFailure::Login,
                        failure => failure,
                    },
                    // An OAuth server's refusal is no Matrix error.
                    None if login::refused_with(error).is_some() => AddFailure::AnswerRefused,
                    None => AddFailure::NoAnswer,
                }
            }
            Self::Login(LoginError::Offers | LoginError::Page) => AddFailure::Login,
            Self::Login(LoginError::OtherUser { .. }) | Self::OtherUser => AddFailure::OtherUser,
            Self::Login(
                LoginError::Accepted(_) | LoginError::NoSession | LoginError::Restore(_),
            )
            | Self::Session(_)
            | Self::Registry(_) => AddFailure::NotKept,
            Self::Exit(_) => AddFailure::ExitTaken,
            Self::NotThrough => AddFailure::NotThrough,
            Self::NoBrowserLogin => AddFailure::NoBrowserLogin,
            Self::NeedsOAuth => AddFailure::NeedsOAuth,
            Self::BrowserRefused => AddFailure::BrowserRefused,
            Self::Stopped => AddFailure::Stopped,
            // A dropped task may have been past the login or not.
            Self::Dropped | Self::Login(LoginError::TimedOut) => AddFailure::NoAnswer,
            Self::Key(_) | Self::Seed | Self::Listen(_) | Self::Runtime(_) => AddFailure::Local,
        }
    }

    /// The step that failed, for the log.
    fn step(&self) -> &'static str {
        match self {
            Self::Key(_) => "key",
            Self::Login(LoginError::Build(_)) | Self::NotThrough => "client",
            Self::Login(
                LoginError::Rejected(_) | LoginError::GrantRejected(_) | LoginError::TimedOut,
            ) => "login",
            Self::Login(LoginError::OtherUser { .. }) | Self::OtherUser => "user",
            Self::Login(LoginError::Offers) | Self::NoBrowserLogin | Self::NeedsOAuth => "offers",
            Self::Login(LoginError::Page) | Self::BrowserRefused | Self::Listen(_) => "browser",
            Self::TorRequired => "require_tor",
            Self::Stopped => "stopped",
            Self::Login(_) | Self::Session(_) => "session",
            Self::Registry(_) => "registry",
            Self::Exit(_) => "exit",
            Self::Dropped => "task",
            Self::Runtime(_) => "runtime",
            Self::Seed => "seed",
        }
    }
}

impl From<LoginError> for AddError {
    fn from(error: LoginError) -> Self {
        if tor_required(&error) {
            Self::TorRequired
        } else {
            Self::Login(error)
        }
    }
}

impl From<BuildError> for AddError {
    fn from(error: BuildError) -> Self {
        LoginError::Build(error).into()
    }
}

/// Whether the core refused the account by `network.tor.required` (NP-4).
pub(super) fn tor_required(error: &LoginError) -> bool {
    matches!(error, LoginError::Build(BuildError::Refused(r)) if r.require_tor)
}

/// An add that added no account: why, and what it left behind.
#[derive(Debug, thiserror::Error)]
#[error("the account was not added")]
pub struct AddFailed {
    /// Why.
    #[source]
    pub error: AddError,
    /// Whether the server holds a new device of the user's, or may.
    pub left: Left,
}

impl AddFailed {
    /// [`AddError::failure`].
    #[must_use]
    pub fn failure(&self) -> AddFailure {
        self.error.failure()
    }

    /// The answer of a task that ended without one: it may have been past
    /// the login or not.
    #[must_use]
    pub fn dropped() -> Self {
        Self {
            error: AddError::Dropped,
            left: Left::Unknown,
        }
    }
}

/// What a running add tells the form.
pub enum AddNews {
    /// The page to log in on is ready, and the add waits for its answer.
    Page {
        /// Its address, for the browser and the clipboard alone: it names
        /// the server, and the answer to it logs in.
        address: String,
        /// What may be done with it (AA-7).
        step: PageStep,
    },
    /// The text given to [`AddControl::answer`] is no answer to this login;
    /// the add goes on waiting.
    NotAnAnswer,
    /// The browser's answer is there, and the add goes on without the page.
    Answered,
    /// The account stays from here on, and a stop does nothing any more
    /// (AA-2).
    Kept,
}

impl std::fmt::Debug for AddNews {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Page { .. } => "Page(..)",
            Self::NotAnAnswer => "NotAnAnswer",
            Self::Answered => "Answered",
            Self::Kept => "Kept",
        })
    }
}

/// The form's hold on a running add.
///
/// Dropping it stops an add that waits for the browser, whose answer nobody
/// could give any more. A password login goes on.
#[derive(Debug)]
pub struct AddControl {
    stop: watch::Sender<bool>,
    answers: mpsc::UnboundedSender<String>,
}

impl AddControl {
    /// Stops the add: at once while no login has been sent, and else after
    /// its answer, by undoing what it did. An add that has published the
    /// account's identity is no longer stopped (AA-1, AA-2).
    pub fn stop(&self) {
        self.stop.send_replace(true);
    }

    /// Gives the add the address the browser ended at.
    pub fn answer(&self, text: String) {
        // An add that has its answer reads no other.
        let _sent = self.answers.send(text);
    }
}

/// A running add.
#[derive(Debug)]
pub struct AddRun {
    /// How it ended.
    pub outcome: oneshot::Receiver<Result<Started, AddFailed>>,
    /// What it tells the form on the way.
    pub news: mpsc::UnboundedReceiver<AddNews>,
    /// Stops it, and answers for the browser.
    pub control: AddControl,
}

impl std::fmt::Debug for Started {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Started")
            .field("acct", &self.acct)
            .finish_non_exhaustive()
    }
}

/// Starts an add on `runtime`.
pub(super) fn start(runtime: &tokio::runtime::Handle, login: NewLogin, shared: Shared) -> AddRun {
    let (outcome, answered) = oneshot::channel();
    let (tell, news) = mpsc::unbounded_channel();
    let (stop, stopped) = watch::channel(false);
    let (answers, given) = mpsc::unbounded_channel();
    runtime.spawn(async move {
        let Some(result) = add(login, shared, stopped, given, tell).await else {
            return;
        };
        if let Err(failed) = &result {
            let Cause { why, status, code } = fault::cause(&failed.error);
            tracing::warn!(
                name: log_events::ACCOUNT_ADD_FAILED,
                step = failed.error.step(),
                failure = failed.failure().name(),
                left = left_name(failed.left),
                why,
                status,
                code
            );
        }
        // A closed window has no reader; the account runs or is undone all
        // the same.
        let _answered = outcome.send(result);
    });
    AddRun {
        outcome: answered,
        news,
        control: AddControl { stop, answers },
    }
}

/// "Require Tor" turned on during an add (NP-4, D322): the profile's signal
/// for an account that does not use Tor, and none for one that does.
#[derive(Clone)]
struct TorRequired(Option<Halt>);

impl TorRequired {
    /// Runs `work`, which may send something, unless the setting is on or
    /// comes on: that drops `work` where it stands, whatever it has sent.
    async fn unless<F: Future>(&self, work: F) -> Result<F::Output, AddError> {
        match &self.0 {
            Some(halt) => halt.unless(work).await.ok_or(AddError::TorRequired),
            None => Ok(work.await),
        }
    }

    fn check(&self) -> Result<(), AddError> {
        if self.0.as_ref().is_some_and(Halt::given) {
            Err(AddError::TorRequired)
        } else {
            Ok(())
        }
    }
}

/// What ends an add before it is through.
struct Stop {
    /// The user's stop.
    pressed: watch::Receiver<bool>,
    /// Whether the form's going away stops the add too: that of a login
    /// through the browser.
    with_form: bool,
    tor_required: TorRequired,
}

impl Stop {
    /// Runs one step of an add that has reached `reached`. While the core
    /// lets a stop drop the add, a stop ends the step; otherwise the step is
    /// waited for, and a stop that came meanwhile ends the add after it.
    /// "Require Tor" ends the step in either case.
    async fn over<T, E>(
        &mut self,
        reached: Reached,
        step: impl Future<Output = Result<T, E>>,
    ) -> Result<T, AddError>
    where
        AddError: From<E>,
    {
        let tor_required = self.tor_required.clone();
        let done = if may_drop(reached) {
            tokio::select! {
                biased;
                () = self.comes() => return Err(AddError::Stopped),
                done = tor_required.unless(step) => done,
            }
        } else {
            tor_required.unless(step).await
        }??;
        self.check()?;
        Ok(done)
    }

    /// Whether a stop has come.
    fn check(&self) -> Result<(), AddError> {
        self.tor_required.check()?;
        if *self.pressed.borrow() {
            Err(AddError::Stopped)
        } else {
            Ok(())
        }
    }

    /// Ends when a stop comes.
    async fn comes(&mut self) {
        let gone = self.pressed.wait_for(|pressed| *pressed).await.is_err();
        if gone && !self.with_form {
            std::future::pending::<()>().await;
        }
    }
}

/// An add on its way: what it made so far, for the undoing.
struct Adding {
    shared: Shared,
    settings: ClientSettings,
    acct: AcctId,
    dirs: AccountDirs,
    /// How far it got.
    reached: Reached,
    /// The onboarding client, once built.
    client: Option<Client>,
    /// The status the server refused the login with (AA-3).
    refusal: Option<u16>,
    tor: Option<AccountTor>,
    tor_required: TorRequired,
}

/// Adds an account. None when the add was dropped where it stood, as kyubi
/// quits.
async fn add(
    login: NewLogin,
    shared: Shared,
    stopped: watch::Receiver<bool>,
    answers: mpsc::UnboundedReceiver<String>,
    news: mpsc::UnboundedSender<AddNews>,
) -> Option<Result<Started, AddFailed>> {
    let acct = AcctId::new_random();
    // Taken before the setting is read, so that no change falls between.
    let tor_required = TorRequired(
        (!may_stay_connected(login.network.kind(), true))
            .then(|| shared.tor_required(&login.profile)),
    );
    let mut adding = Adding {
        settings: shared.profile_settings(&login.profile),
        acct,
        dirs: AccountDirs::new(&shared.data, &shared.cache, acct),
        shared,
        reached: Reached::Nothing,
        client: None,
        refusal: None,
        tor: None,
        tor_required: tor_required.clone(),
    };
    let stop = Stop {
        pressed: stopped,
        with_form: matches!(login.how, LoginBy::Browser { .. }),
        tor_required,
    };
    // The add's client lives on a runtime of its own (D233), which ends
    // before the account starts on another, or before anything is undone:
    // the SDK's own tasks hold the client, and send and write by it.
    let runtime = match adding.shared.runtimes.start(adding.acct) {
        Ok(runtime) => runtime,
        Err(error) => {
            return Some(Err(AddFailed {
                error: AddError::Runtime(error),
                left: adding.undo(false).await,
            }));
        }
    };
    let ran = runtime.handle().spawn(
        async move {
            let ran = Box::pin(adding.run(login, stop, answers, news)).await;
            let signed_out = ran.is_err() && adding.sign_out().await;
            (adding, ran, signed_out)
        }
        .in_current_span(),
    );
    let (adding, ran, signed_out) = ran.await.ok()?;
    runtime.end().await;
    Some(match ran {
        Ok(kept) => Ok(kept.start(adding).await),
        Err(error) => Err(AddFailed {
            error,
            left: adding.undo(signed_out).await,
        }),
    })
}

/// An account that is recorded and has published its identity: what it is
/// started with.
struct Kept {
    key: Arc<StoreKey>,
    slots: SocksSlots,
    session: StoredSession,
    /// The tokens in `session`.
    tokens: Option<SessionTokens>,
    facts_timer: FactsTimer,
    user_id: String,
    homeserver: String,
    added: Added,
    profile: String,
    network: NetworkPolicy,
}

impl Adding {
    /// Runs the add until the account is kept.
    async fn run(
        &mut self,
        login: NewLogin,
        mut stop: Stop,
        answers: mpsc::UnboundedReceiver<String>,
        news: mpsc::UnboundedSender<AddNews>,
    ) -> Result<Kept, AddError> {
        let NewLogin {
            homeserver: typed,
            user,
            how,
            profile,
            network,
            exit_of,
        } = login;
        // Before the first request goes through it.
        let book = Arc::clone(&self.shared.book);
        let (acct, exit) = (self.acct, network.clone());
        tokio::task::spawn_blocking(move || book.claim_exit(acct, exit_of, &exit))
            .await
            .map_err(|_join| AddError::Dropped)?
            .map_err(AddError::Exit)?;
        // Drawn first, so a failed draw leaves nothing behind.
        let facts_timer = FactsTimer::draw().map_err(|_no_seed| AddError::Seed)?;
        // A `tor-external` account's slots, in memory only.
        let slots = SocksSlots::random().map_err(|_no_seed| AddError::Seed)?;
        let known = self.shared.known_servers.clone();
        let tell = move |host: &str| {
            if let Some(hook) = &known {
                hook(host);
            }
        };
        if let Ok(typed) = UserId::parse(&user) {
            tell(typed.server_name().host());
        }

        // The key is waited for, whatever stops the add: its thread would
        // write it to the secret store after the undoing.
        self.reached = Reached::Stores;
        let store = Arc::clone(&self.shared.store);
        let key = tokio::task::spawn_blocking(move || StoreKey::create(store.as_ref(), acct))
            .await
            .map_err(|_join| AddError::Dropped)?
            .map_err(AddError::Key)?;
        let key = Arc::new(key);
        stop.check()?;

        let settings = self.settings;
        let shared = self.shared.clone();
        let dirs = self.dirs.clone();
        let spec = ClientSpec {
            homeserver: &typed,
            network: &network,
            stage: Stage::Onboarding,
            env: shared.env,
            harness: &shared.harness,
            dirs: &dirs,
            store_key: &key,
            socks: Some(&slots),
            tor: None,
            ipv4_only: settings.ipv4_only,
            require_tor: settings.require_tor,
            detect_environment: shared.detect_environment,
            key_exchange: settings.key_exchange,
            backup_download: settings.backup_download,
            receive_from: settings.receive_from,
            send_to: settings.send_to,
            threading: settings.threading,
            versions: Versions::Discover,
        };
        // Before the helper is started for it (NP-5).
        super::may_start(&spec)?;
        if network == NetworkPolicy::Tor {
            let service = shared.tor.as_ref().ok_or(BuildError::Tor(None))?;
            self.tor = Some(service.lease(true).map_err(|_no_seed| AddError::Seed)?);
        }
        let spec = ClientSpec {
            tor: self.tor.as_ref().map(AccountTor::lease),
            ..spec
        };
        let client = stop
            .over(
                self.reached,
                Box::pin(async {
                    if let Some(tor) = spec.tor {
                        tor.trying().await;
                    }
                    login::onboard(&spec, &tell).await
                }),
            )
            .await
            .map_err(|error| self.on_the_way(error, network.kind()))?;
        self.client = Some(client.clone());

        // The one login request.
        let password = match how {
            LoginBy::Password(password) => {
                self.reached = Reached::Sent;
                let sent = login::password(&client, &user, &password);
                let answer = Box::pin(stop.tor_required.unless(sent)).await?;
                self.answered(answer)?;
                Some(password)
            }
            LoginBy::Browser { oauth } => {
                let grant = self
                    .browser(&client, &spec, oauth, &mut stop, answers, &news, &tell)
                    .await?;
                self.reached = Reached::Sent;
                let sent = grant.0.finish(&client, grant.1, shared.answer_limit);
                let answer = Box::pin(stop.tor_required.unless(sent)).await?;
                self.answered(answer)?;
                None
            }
        };
        let (Some(session), Some(given)) = (login::stored_session(&client), client.user_id())
        else {
            return Err(LoginError::NoSession.into());
        };
        let tokens = client.session_tokens();
        tell(given.server_name().host());
        if user.starts_with('@') && !same_user(&user, given.as_str()) {
            return Err(AddError::OtherUser);
        }
        stop.check()?;

        // The registry entry follows the session: an entry without one
        // would be a locked account (accounts-and-crypto.md, States).
        self.persist(&key, &session).await?;
        stop.check()?;
        let homeserver = resolved_homeserver(&typed, &client);
        let book = Arc::clone(&shared.book);
        let (url, policy, into) = (homeserver.clone(), network.clone(), profile.clone());
        let added = tokio::task::spawn_blocking(move || book.add(acct, &url, policy, &into))
            .await
            .map_err(|_join| AddError::Dropped)?
            .map_err(AddError::Registry)?;
        self.reached = Reached::Recorded;
        shared.key_pool.register(acct, &profile, added.order);
        shared.own_users.record(acct, &profile, given);
        stop.check()?;

        // From here on the account stays.
        self.reached = Reached::Published;
        let _told = news.send(AddNews::Kept);
        // "Require Tor" ends this too. The account is kept all the same, and
        // its start is what refuses it.
        let published = login::publish(&client, password.as_deref());
        let _ended = Box::pin(stop.tor_required.unless(published)).await;
        Ok(Kept {
            user_id: given.to_string(),
            slots,
            session,
            tokens,
            facts_timer,
            homeserver,
            added,
            profile,
            network,
            key,
        })
    }

    /// What a server that was not reached comes to under `policy`: the
    /// error looks the same whether the server or what stands before it did
    /// not answer.
    fn on_the_way(&self, error: AddError, policy: PolicyKind) -> AddError {
        if error.failure() != AddFailure::NoServer {
            return error;
        }
        match (policy, &self.tor) {
            (PolicyKind::Tor, Some(tor)) if tor.lease().access().is_none() => {
                BuildError::Tor(None).into()
            }
            (PolicyKind::TorExternal | PolicyKind::Proxy, _) => AddError::NotThrough,
            _ => error,
        }
    }

    /// Takes in how the login request ended.
    fn answered(&mut self, answer: Result<(), LoginError>) -> Result<(), AddError> {
        match &answer {
            Ok(()) | Err(LoginError::Accepted(_)) => self.reached = Reached::Accepted,
            Err(refused) => self.refusal = login::refusal_status(refused),
        }
        answer.map_err(AddError::from)
    }

    /// Stores the account's session.
    async fn persist(&self, key: &Arc<StoreKey>, session: &StoredSession) -> Result<(), AddError> {
        let store = Arc::clone(&self.shared.store);
        let data = self.shared.data.clone();
        let (acct, key, session) = (self.acct, Arc::clone(key), session.clone());
        tokio::task::spawn_blocking(move || {
            crate::storage::session::persist(store.as_ref(), &data, acct, &key, &session)
        })
        .await
        .map_err(|_join| AddError::Dropped)?
        .map_err(AddError::Session)
        .map(|_place| ())
    }

    /// Prepares the login page and waits for its answer.
    #[expect(clippy::too_many_arguments, reason = "the parts of one add")]
    async fn browser(
        &self,
        client: &Client,
        spec: &ClientSpec<'_>,
        oauth: bool,
        stop: &mut Stop,
        mut answers: mpsc::UnboundedReceiver<String>,
        news: &mpsc::UnboundedSender<AddNews>,
        tell: super::TellHost<'_>,
    ) -> Result<(BrowserLogin, login::Grant), AddError> {
        let offered = stop.over(self.reached, login::offered(client)).await?;
        let kind = browser_kind(offered, oauth)?;
        let mut listener = stop
            .over(self.reached, async {
                LoopbackListener::bind().await.map_err(AddError::Listen)
            })
            .await?;
        let path = match kind {
            BrowserKind::Sso => "",
            BrowserKind::OAuth => "callback",
        };
        let redirect = Url::parse(&format!("http://127.0.0.1:{}/{path}", listener.port()))
            .map_err(|_never| LoginError::Page)?;
        let admit = |endpoint: &Url| {
            let parts = url_parts(endpoint.as_str(), "homeserver")?;
            tell(&parts.host);
            decide(spec, &parts).map(|_permits| ())
        };
        let page = stop
            .over(
                self.reached,
                login::browser_page(client, kind, &redirect, &admit),
            )
            .await?;
        let parts = url_parts(page.page.as_str(), "login page")?;
        // Whether an earlier login went through Tor Browser is not
        // recorded, which counts as one that did (AA-7).
        let step = login_page(spec.network.kind(), spec.require_tor, true, &parts);
        if step == PageStep::Refuse {
            return Err(LoginError::Page.into());
        }
        // A closed form stops the wait below.
        let _told = news.send(AddNews::Page {
            address: page.page.to_string(),
            step,
        });
        let waiting = async {
            loop {
                let answer = tokio::select! {
                    query = listener.next_query() => page.read(&query),
                    Some(text) = answers.recv() => {
                        let read = page.read(&text);
                        if read.is_none() {
                            let _told = news.send(AddNews::NotAnAnswer);
                        }
                        read
                    }
                };
                match answer {
                    Some(Answer::Granted(grant)) => return Ok(grant),
                    Some(Answer::Refused) => return Err(AddError::BrowserRefused),
                    None => {}
                }
            }
        };
        let grant = stop.over(self.reached, waiting).await?;
        let _told = news.send(AddNews::Answered);
        Ok((page, grant))
    }

    /// Lets the client of an add that failed go, signed out first where the
    /// core says so. Whether the server took the sign-out.
    async fn sign_out(&mut self) -> bool {
        match self.client.take() {
            // Not even this is sent once "require Tor" refuses the account's
            // connection.
            Some(client) if undo(self.reached).sign_out => {
                let sent = super::sign_out(&client);
                self.tor_required.unless(sent).await.unwrap_or(false)
            }
            _ => false,
        }
    }

    /// Undoes the add as the core says, once its runtime has ended, and
    /// answers what is left of it.
    async fn undo(mut self, signed_out: bool) -> Left {
        let steps = undo(self.reached);
        // The helper is let go after the sign-out, which goes through it.
        drop(self.tor.take());
        let places = RemovalPlaces {
            store: Arc::clone(&self.shared.store),
            data: self.shared.data.clone(),
            cache: self.shared.cache.clone(),
            // A new account has no settings of its own yet.
            config: std::path::PathBuf::new(),
            book: Arc::clone(&self.shared.book),
        };
        let acct = self.acct;
        // The exit it was to have is anybody's again.
        let book = Arc::clone(&self.shared.book);
        let let_go = move || book.release_exit(Seeker::Account(acct));
        let _released = tokio::task::spawn_blocking(let_go).await;
        if steps.remove_entry {
            self.shared.key_pool.forget(acct);
            self.shared.own_users.forget(acct);
        }
        if steps.remove_entry || steps.delete_stores {
            let undone = tokio::task::spawn_blocking(move || places.undo_add(acct, steps))
                .await
                .is_ok_and(|undone| undone.is_ok());
            log_events::ended!(
                undone, info | warn,
                name: log_events::ACCOUNT_ADD_UNDONE,
                signed_out,
                undone
            );
        }
        left_behind(self.reached, self.refusal, signed_out)
    }
}

impl Kept {
    /// Starts the account. Whatever fails from here on is the account's
    /// state, as at any later start, and so is a wait for Tor: the start
    /// runs on by itself, and the window has the account at once.
    async fn start(mut self, mut adding: Adding) -> Started {
        // The onboarding client goes before the account's own opens the
        // same stores. Its tokens may have been refreshed since they were
        // stored, and no more now that its runtime has ended.
        let now = adding
            .client
            .take()
            .filter(|client| client.session_tokens() != self.tokens)
            .and_then(|client| login::stored_session(&client));
        if let Some(now) = now {
            if let Err(error) = adding.persist(&self.key, &now).await {
                let why = Fault::of(&error).why;
                tracing::error!(name: log_events::ACCOUNT_SESSION_UNSAVED, why);
            }
            self.session = now;
        }
        if let Some(tor) = &adding.tor {
            tor.lease().remove_throwaway();
        }
        let (handle, pending, events) = prepare(adding.acct);
        let state = StateCell::starting(pending.events());
        adding.shared.keep_state(adding.acct, state.clone());
        let start = Launch {
            acct: adding.acct,
            homeserver: self.homeserver.clone(),
            network: self.network.clone(),
            profile: self.profile.clone(),
            key: self.key,
            slots: self.slots,
            tor: adding.tor.take(),
            session: self.session,
            pending,
            state,
            facts_timer: self.facts_timer,
            // It has its lease already.
            asked_for: true,
            halt: adding.tor_required.0,
        };
        // Read again: "require Tor" may have come on since the add began.
        let shared = adding.shared;
        let settings = shared.profile_settings(&self.profile);
        tokio::spawn(launch(shared, settings, start));
        Started {
            acct: adding.acct,
            user_id: Some(self.user_id),
            handle,
            events,
            homeserver: self.homeserver,
            added: self.added,
            profile: self.profile,
            network: self.network,
        }
    }
}

/// Which login through the browser an add takes (AA-11).
fn browser_kind(offered: Offered, agreed: bool) -> Result<BrowserKind, AddError> {
    match browser_method(offered.sso, offered.oauth, agreed) {
        BrowserMethod::Sso => Ok(BrowserKind::Sso),
        BrowserMethod::OAuth => Ok(BrowserKind::OAuth),
        BrowserMethod::AskOAuth => Err(AddError::NeedsOAuth),
        BrowserMethod::Nothing => Err(AddError::NoBrowserLogin),
    }
}

/// How long the server may take over an answer that logs in. An OAuth
/// server is asked without the SDK's own limits, and an add that waits for
/// this answer cannot be dropped (AA-1). Longer than a password login's
/// request may take.
pub(super) const ANSWER_LIMIT: Duration = Duration::from_secs(60);

#[cfg(test)]
mod tests {
    use super::{AddError, AddFailure, BuildError, ErrorKind, LoginError};

    /// A refused login is told by the server's code: the form must not say
    /// "wrong password" of a server that answered something else.
    #[test]
    fn a_refused_login_is_told_by_the_servers_code() {
        for (kind, wanted) in [
            (Some(ErrorKind::Forbidden), AddFailure::Credentials),
            (Some(ErrorKind::UserDeactivated), AddFailure::Closed),
            (Some(ErrorKind::Unrecognized), AddFailure::NoPasswordLogin),
            (Some(ErrorKind::NotFound), AddFailure::Login),
            (None, AddFailure::Login),
        ] {
            assert_eq!(
                AddFailure::from_code(kind.as_ref(), false),
                wanted,
                "{kind:?}"
            );
        }
        // A server's own fault says nothing of what it offers.
        assert_eq!(
            AddFailure::from_code(Some(&ErrorKind::Unknown), true),
            AddFailure::Login
        );
    }

    /// What went wrong before any login says which part of the form to
    /// look at.
    #[test]
    fn a_client_that_was_not_built_says_why() {
        let failure = |error| AddError::from(LoginError::Build(error)).failure();
        assert_eq!(
            failure(BuildError::BadUrl("homeserver")),
            AddFailure::Address
        );
        assert_eq!(failure(BuildError::Unsupported), AddFailure::NoSlidingSync);
        assert_eq!(AddError::TorRequired.failure(), AddFailure::TorRequired);
        assert_eq!(AddError::Dropped.failure(), AddFailure::NoAnswer);
        // The same failure once the server had accepted the login.
        let after = LoginError::Accepted(Box::new(LoginError::Build(BuildError::Unsupported)));
        assert_eq!(AddError::from(after).failure(), AddFailure::NotKept);
    }
}
