// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The steps of a login, each a call or two of matrix-sdk
//! ([accounts-and-crypto.md](../../../docs/accounts-and-crypto.md#adding-an-account),
//! D310, D311). [`super::adding`] and [`super::login_password`] put them in
//! order; nothing here decides what follows a step.
//!
//! - `onboard` builds the onboarding client.
//! - `password` and `BrowserLogin::finish` send one login request, once:
//!   matrix-sdk's own `LoginBuilder` sends up to three and reports only the
//!   last answer, so a refusal would not say that no device was made (AA-3).
//! - `browser_page` prepares a login through the browser, by the server's
//!   single sign-on (`m.login.sso`) or its OAuth 2.0 authorization server,
//!   and `BrowserLogin::finish` sends the one request that follows the
//!   browser's answer.
//! - `publish` gives the account its cross-signing identity.
//!
//! What a login page's address, a login token, an authorization code or a
//! typed user ID holds never reaches a log line or an error's text.

use std::fmt;
use std::time::Duration;

use kyubi_core::egress::Stage;
use matrix_sdk::authentication::oauth::error::{
    BasicErrorResponseType, OAuthAuthorizationCodeError, OAuthError, RequestTokenError,
};
use matrix_sdk::authentication::oauth::registration::{
    ApplicationType, ClientMetadata, Localized, OAuthGrantType,
};
use matrix_sdk::authentication::oauth::{ClientRegistrationData, CsrfToken};
use matrix_sdk::config::RequestConfig;
use matrix_sdk::reqwest::Url;
use matrix_sdk::ruma::api::client::session::get_login_types::v3::LoginType;
use matrix_sdk::ruma::api::client::session::login::v3::{
    LoginInfo, Password as PasswordInfo, Request as LoginRequest, Token as TokenInfo,
};
use matrix_sdk::ruma::api::client::uiaa::{
    AuthData, MatrixUserIdentifier, Password, UserIdentifier,
};
use matrix_sdk::ruma::api::error::ErrorKind;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::store::RoomLoadSettings;
use matrix_sdk::utils::UrlOrQuery;
use matrix_sdk::{AuthSession, Client};
use tokio::time::timeout;

use super::{BuildError, ClientSpec, LoginError, TellHost, Versions, build_client_telling};
use crate::fault::Fault;
use crate::log_events;
use crate::storage::StoredSession;

/// The page that describes kyubi to an OAuth authorization server, which
/// the specification asks every client for (`client_uri`; D311). It is the
/// one thing in kyubi's requests that names it (D23), and is sent only to a
/// server that offers no other browser login, after the user agreed.
pub const CLIENT_URI: &str = "https://tod-reynard.github.io/kyubi/";

/// The redirect address kyubi registers: the loopback address without a
/// port, which stands for every port (RFC 8252, section 7.3).
const REGISTERED_REDIRECT: &str = "http://127.0.0.1/callback";

/// Builds the onboarding client of `spec`: the client that finds the
/// server and logs in, before the account's own exists.
///
/// # Errors
///
/// As [`super::build_client`].
pub(super) async fn onboard(
    spec: &ClientSpec<'_>,
    tell: TellHost<'_>,
) -> Result<Client, BuildError> {
    // The onboarding client has no store of its own yet to read versions
    // from: it discovers them.
    let onboarding = ClientSpec {
        stage: Stage::Onboarding,
        versions: Versions::Discover,
        ..*spec
    };
    // It never syncs, so nothing comes to the message index.
    let (client, _unattended) = build_client_telling(&onboarding, tell).await?;
    Ok(client)
}

/// Sends one password login, once.
///
/// # Errors
///
/// [`LoginError::Rejected`] when no answer that accepts it was read, and
/// [`LoginError::Accepted`] when the session it gave could not be taken in.
pub(super) async fn password(
    client: &Client,
    user: &str,
    password: &str,
) -> Result<(), LoginError> {
    let who = UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_owned()));
    send(
        client,
        LoginInfo::Password(PasswordInfo::new(who, password.to_owned())),
    )
    .await
}

/// How long the questions before a login page may take: a server that
/// answers with a fault of its own is asked again for minutes otherwise.
const PAGE_LIMIT: Duration = Duration::from_secs(60);

/// The one login request of an add. No `initial_device_display_name` goes
/// with it (D23).
async fn send(client: &Client, info: LoginInfo) -> Result<(), LoginError> {
    let answer = client
        .send(LoginRequest::new(info))
        .with_request_config(RequestConfig::new().disable_retry())
        .await
        .map_err(|e| LoginError::Rejected(Box::new(e.into())))?;
    client
        .matrix_auth()
        .restore_session((&answer).into(), RoomLoadSettings::default())
        .await
        .map_err(|e| LoginError::Accepted(Box::new(LoginError::Restore(Box::new(e)))))
}

/// The HTTP status of the answer that refused a login, for the core to
/// read (AA-3): that of a Matrix error, or 400 for one of the errors that
/// RFC 6749 (section 5.2) has a token endpoint refuse a request with, which
/// it answers with that status. `None` for no answer and for any other.
#[must_use]
pub fn refusal_status(error: &LoginError) -> Option<u16> {
    match error {
        LoginError::Rejected(error) | LoginError::GrantRejected(error) => refused_with(error),
        _ => None,
    }
}

/// The status `error` says that the server refused with, as
/// [`refusal_status`] gives it.
pub(super) fn refused_with(error: &matrix_sdk::Error) -> Option<u16> {
    if let Some(answer) = error.as_client_api_error() {
        return answer
            .error_kind()
            .is_some()
            .then(|| answer.status_code.as_u16());
    }
    match error {
        matrix_sdk::Error::OAuth(oauth) => match &**oauth {
            OAuthError::AuthorizationCode(OAuthAuthorizationCodeError::RequestToken(
                RequestTokenError::ServerResponse(answer),
            )) => match answer.error() {
                BasicErrorResponseType::Extension(_) => None,
                _ => Some(400),
            },
            _ => None,
        },
        _ => None,
    }
}

/// Which login through the browser a server offers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Offered {
    /// Single sign-on, `m.login.sso`.
    pub sso: bool,
    /// An OAuth 2.0 authorization server.
    pub oauth: bool,
}

/// Asks the server which logins through the browser it offers. The second
/// question is asked only when the first gives none.
///
/// A login counts as not offered only when the server said so: were a lost
/// answer about single sign-on read as "none", OAuth would pass for the only
/// one, and registering tells the server more than single sign-on does
/// (AA-11).
///
/// # Errors
///
/// [`LoginError::Offers`] when the server did not say.
pub(super) async fn offered(client: &Client) -> Result<Offered, LoginError> {
    timeout(PAGE_LIMIT, ask_offered(client))
        .await
        .map_err(|_late| LoginError::Offers)?
}

/// [`offered`], for as long as it takes.
async fn ask_offered(client: &Client) -> Result<Offered, LoginError> {
    let sso = match client.matrix_auth().get_login_types().await {
        Ok(types) => types.flows.iter().any(|f| matches!(f, LoginType::Sso(_))),
        // A server that leaves every login to OAuth may not have the
        // endpoint, which it answers with a Matrix error (Client-Server API,
        // Common error codes: `M_UNRECOGNIZED`, 404 or 405).
        Err(error) if matches!(error.client_api_error_kind(), Some(ErrorKind::Unrecognized)) => {
            false
        }
        Err(_unknown) => return Err(LoginError::Offers),
    };
    if sso {
        return Ok(Offered { sso, oauth: false });
    }
    match client.oauth().server_metadata().await {
        Ok(_) => Ok(Offered { sso, oauth: true }),
        Err(e) if e.is_not_supported() => Ok(Offered { sso, oauth: false }),
        Err(_unknown) => Err(LoginError::Offers),
    }
}

/// How a login through the browser goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrowserKind {
    /// The server's single sign-on.
    Sso,
    /// The server's OAuth 2.0 authorization server.
    OAuth,
}

/// A login through the browser whose page is ready.
pub(super) struct BrowserLogin {
    /// The page's address.
    pub page: Url,
    /// What an answer to an OAuth login must carry; none for single
    /// sign-on, whose answer names nothing but the token.
    state: Option<CsrfToken>,
}

/// Prepares a login through the browser that leads back to `redirect`: the
/// address of the page. An OAuth login registers kyubi with the
/// authorization server first, whose endpoints `admit` judges before
/// anything is sent to them.
///
/// # Errors
///
/// [`LoginError::Page`] when the server gave no page, or what `admit`
/// refuses an endpoint with.
pub(super) async fn browser_page(
    client: &Client,
    kind: BrowserKind,
    redirect: &Url,
    admit: &(dyn Fn(&Url) -> Result<(), BuildError> + Send + Sync),
) -> Result<BrowserLogin, LoginError> {
    match kind {
        BrowserKind::Sso => {
            let page = client
                .matrix_auth()
                .get_sso_login_url(redirect.as_str(), None)
                .await
                .ok()
                .and_then(|text| Url::parse(&text).ok())
                .ok_or(LoginError::Page)?;
            Ok(BrowserLogin { page, state: None })
        }
        BrowserKind::OAuth => {
            let oauth = client.oauth();
            let judge = async || {
                let server = oauth
                    .cached_server_metadata()
                    .await
                    .map_err(|_unnamed| LoginError::Page)?;
                [
                    Some(&server.token_endpoint),
                    Some(&server.revocation_endpoint),
                    server.registration_endpoint.as_ref(),
                ]
                .into_iter()
                .flatten()
                .try_for_each(admit)
                .map_err(LoginError::Build)
            };
            judge().await?;
            let ready = timeout(
                PAGE_LIMIT,
                oauth
                    .login(redirect.clone(), None, Some(registration()?), None)
                    .build(),
            )
            .await
            .map_err(|_late| LoginError::Page)?
            .map_err(|_unnamed| LoginError::Page)?;
            // The SDK reads the endpoints again for the page, and the login
            // goes to what it read then.
            judge().await?;
            Ok(BrowserLogin {
                page: ready.url,
                state: Some(ready.state),
            })
        }
    }
}

/// What kyubi registers with an authorization server: the least the
/// specification asks for, and the same from every install (D23, D311). No
/// name, logo, policy or terms.
fn registration() -> Result<ClientRegistrationData, LoginError> {
    let url = |text: &str| Url::parse(text).map_err(|_never| LoginError::Page);
    let metadata = ClientMetadata::new(
        ApplicationType::Native,
        vec![OAuthGrantType::AuthorizationCode {
            redirect_uris: vec![url(REGISTERED_REDIRECT)?],
        }],
        Localized::new(url(CLIENT_URI)?, []),
    );
    Raw::new(&metadata)
        .map(ClientRegistrationData::new)
        .map_err(|_never| LoginError::Page)
}

/// What the browser brought back, as far as it is one of this login's
/// answers.
pub(super) enum Answer {
    /// The server let the user in: what [`BrowserLogin::finish`] sends.
    Granted(Grant),
    /// The server's page says that it did not, or the user said no there.
    Refused,
}

/// What a login through the browser is finished with.
pub(super) enum Grant {
    /// A login token.
    Token(String),
    /// The query of an OAuth redirect.
    Code(String),
}

impl fmt::Debug for Answer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Granted(_) => "Granted(..)",
            Self::Refused => "Refused",
        })
    }
}

impl BrowserLogin {
    /// Reads what the browser came back with, from the address it was sent
    /// to or the part after its `?`. `None` for text that is no answer to
    /// this login: the login then goes on waiting. An OAuth answer must
    /// carry this login's `state`.
    pub(super) fn read(&self, text: &str) -> Option<Answer> {
        let text = text.trim();
        let query = match Url::parse(text) {
            Ok(url) => url.query()?.to_owned(),
            Err(_no_url) => text.trim_start_matches('?').to_owned(),
        };
        // The base only lends the query a URL to be read in.
        let mut url = Url::parse(REGISTERED_REDIRECT).ok()?;
        url.set_query(Some(&query));
        let value = |name: &str| {
            let mut found = url.query_pairs().filter(|(key, _)| key == name);
            let first = found.next().map(|(_, value)| value.into_owned())?;
            (found.next().is_none() && !first.is_empty()).then_some(first)
        };
        match &self.state {
            None => value("loginToken").map(|token| Answer::Granted(Grant::Token(token))),
            Some(state) => {
                if value("state").as_deref() != Some(state.secret().as_str()) {
                    None
                } else if value("error").is_some() {
                    Some(Answer::Refused)
                } else {
                    value("code").map(|_code| Answer::Granted(Grant::Code(query)))
                }
            }
        }
    }

    /// Sends the one request that logs in with what the browser brought
    /// back.
    ///
    /// # Errors
    ///
    /// [`LoginError::GrantRejected`] when the server refused it, and
    /// [`LoginError::TimedOut`] when it had not answered after `limit`;
    /// else as [`password`].
    pub(super) async fn finish(
        self,
        client: &Client,
        grant: Grant,
        limit: Duration,
    ) -> Result<(), LoginError> {
        let sent = async {
            match grant {
                Grant::Token(token) => send(client, LoginInfo::Token(TokenInfo::new(token)))
                    .await
                    .map_err(|e| match e {
                        LoginError::Rejected(e) => LoginError::GrantRejected(e),
                        e => e,
                    }),
                Grant::Code(query) => finish_oauth(client, query).await,
            }
        };
        match timeout(limit, sent).await {
            Ok(answer) => answer,
            // As below: the server may have given the tokens already.
            Err(_late) if client.session_tokens().is_some() => {
                Err(LoginError::Accepted(Box::new(LoginError::TimedOut)))
            }
            Err(_late) => Err(LoginError::TimedOut),
        }
    }
}

/// Hands the authorization server its code and takes the session.
async fn finish_oauth(client: &Client, query: String) -> Result<(), LoginError> {
    match client.oauth().finish_login(UrlOrQuery::Query(query)).await {
        Ok(()) => Ok(()),
        // The tokens are set as soon as the server gave them; what
        // follows is reading whose they are.
        Err(e) if client.session_tokens().is_some() => Err(LoginError::Accepted(Box::new(
            LoginError::Restore(Box::new(e)),
        ))),
        Err(e) => Err(LoginError::GrantRejected(Box::new(e))),
    }
}

/// The session of a client that has logged in, as kyubi stores it.
#[must_use]
pub fn stored_session(client: &Client) -> Option<StoredSession> {
    match client.session()? {
        AuthSession::Matrix(session) => Some(StoredSession::Matrix(session)),
        AuthSession::OAuth(session) => Some(StoredSession::OAuth(*session)),
        // The SDK may add kinds of session; kyubi makes none of them.
        _ => None,
    }
}

/// Gives the account a cross-signing identity if it has none, answering the
/// server's challenge with the password when there is one. Without an
/// identity the account works, with its device unverified, so a failure
/// ends nothing.
///
/// The task the SDK spawned at login is waited for: it reads how the
/// account's encryption stands and holds its own handle on this client, so
/// left running it would write the stores beside the account's own client.
pub(super) async fn publish(client: &Client, password: Option<&str>) {
    let encryption = client.encryption();
    encryption.wait_for_e2ee_initialization_tasks().await;
    let auth = client.user_id().zip(password).map(|(user, password)| {
        AuthData::Password(Password::new(
            UserIdentifier::Matrix(MatrixUserIdentifier::new(user.to_string())),
            password.to_owned(),
        ))
    });
    if let Err(error) = encryption.bootstrap_cross_signing_if_needed(auth).await {
        let Fault { why, status, code } = Fault::of(&error);
        tracing::warn!(name: log_events::ACCOUNT_IDENTITY_FAILED, why, status, code);
    }
}
