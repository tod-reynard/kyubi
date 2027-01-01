// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Why something failed, as the log may say it (D771): a written-out word,
//! and for an answer of the homeserver its HTTP status and its error code.
//!
//! The text of an SDK error can hold a URL, a room ID, a user ID or what the
//! server wrote, so no error's `Display` or `Debug` ever reaches the log.
//! `Fault::of` reads the error's variants instead. A code is logged only
//! where it is one of `CODES`: a server can send any text as its code.

use std::error::Error;
use std::sync::Arc;

use matrix_sdk::authentication::oauth::OAuthError;
use matrix_sdk::authentication::oauth::error::{
    OAuthAuthorizationCodeError, OAuthClientRegistrationError, OAuthDiscoveryError,
    OAuthRequestError, OAuthTokenRevocationError,
};
use matrix_sdk::encryption::recovery::RecoveryError;
use matrix_sdk::encryption::secret_storage::SecretStorageError;
use matrix_sdk::event_cache::EventCacheError;
use matrix_sdk::paginators::PaginatorError;
use matrix_sdk::ruma::api::client::uiaa::UiaaResponse;
use matrix_sdk::ruma::api::error::FromHttpResponseError;
use matrix_sdk::send_queue::RoomSendQueueError;
use matrix_sdk::{ClientBuildError, HttpError, RefreshTokenError};
use matrix_sdk_ui::timeline::{self, PaginationError, RedactError};
use matrix_sdk_ui::{encryption_sync_service, room_list_service, sync_service};

use crate::account::crypto::CryptoError;
use crate::account::{BuildError, LoginError};
use crate::log_events;
use crate::storage::{RegistryError, SealError, SessionError, StoreError};

/// The error codes of the Matrix specification that a client's requests
/// meet (client-server API 1.19, "Standard error response"), and `other`
/// stands for the rest.
const CODES: [&str; 40] = [
    "M_BAD_ALIAS",
    "M_BAD_JSON",
    "M_BAD_STATE",
    "M_CANNOT_LEAVE_SERVER_NOTICE_ROOM",
    "M_CAPTCHA_INVALID",
    "M_CAPTCHA_NEEDED",
    "M_CONNECTION_FAILED",
    "M_CONNECTION_TIMEOUT",
    "M_DUPLICATE_ANNOTATION",
    "M_EXCLUSIVE",
    "M_FORBIDDEN",
    "M_GUEST_ACCESS_FORBIDDEN",
    "M_INCOMPATIBLE_ROOM_VERSION",
    "M_INVALID_PARAM",
    "M_INVALID_ROOM_STATE",
    "M_INVITE_BLOCKED",
    "M_LIMIT_EXCEEDED",
    "M_MISSING_PARAM",
    "M_MISSING_TOKEN",
    "M_NOT_FOUND",
    "M_NOT_JSON",
    "M_NOT_YET_UPLOADED",
    "M_RESOURCE_LIMIT_EXCEEDED",
    "M_ROOM_IN_USE",
    "M_SERVER_NOT_TRUSTED",
    "M_TOO_LARGE",
    "M_UNABLE_TO_AUTHORISE_JOIN",
    "M_UNABLE_TO_GRANT_JOIN",
    "M_UNAUTHORIZED",
    "M_UNKNOWN",
    "M_UNKNOWN_DEVICE",
    "M_UNKNOWN_POS",
    "M_UNKNOWN_TOKEN",
    "M_UNRECOGNIZED",
    "M_UNSUPPORTED_ROOM_VERSION",
    "M_USER_DEACTIVATED",
    "M_USER_LIMIT_EXCEEDED",
    "M_USER_LOCKED",
    "M_USER_SUSPENDED",
    "M_WRONG_ROOM_KEYS_VERSION",
];

/// Why something failed. Every part is a word of kyubi's own or a number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fault {
    /// What went wrong, such as `timeout`, `connection_refused`,
    /// `disk_full` or, for an answer of the server, `refused`.
    pub why: &'static str,
    /// The HTTP status, where the server answered.
    pub status: Option<u16>,
    /// The Matrix error code, where the answer had one.
    pub code: Option<&'static str>,
}

impl Fault {
    /// A fault with nothing but its word.
    pub(crate) const fn plain(why: &'static str) -> Self {
        Self {
            why,
            status: None,
            code: None,
        }
    }

    /// Reads `error`, or the first of its causes that says more than that
    /// something failed.
    pub(crate) fn of(error: &(dyn Error + 'static)) -> Self {
        Self::beneath(error).unwrap_or(Self::plain("other"))
    }

    /// As [`Fault::of`], and `None` where neither `error` nor a cause of it
    /// says more than its own name does.
    fn beneath(error: &(dyn Error + 'static)) -> Option<Self> {
        let mut cause = Some(error);
        while let Some(e) = cause {
            if let Some(fault) = known(e) {
                return Some(fault);
            }
            cause = e.source();
        }
        None
    }

    /// Why sync ended with `error`. The encryption sync's errors name no
    /// cause of their own, so they are read by their variants.
    pub(crate) fn of_sync(error: &sync_service::Error) -> Self {
        use sync_service::Error as Sync;
        match error {
            Sync::EncryptionSync(
                encryption_sync_service::Error::SlidingSync(e)
                | encryption_sync_service::Error::LockError(e)
                | encryption_sync_service::Error::ClientError(e),
            ) => sdk(e),
            Sync::RoomList(e) => room_list(e),
            Sync::Supervisor => Self::plain("supervisor"),
        }
    }
}

/// `error` as a `T`, also where it is boxed or shared: `#[source]` on a
/// `Box<T>` gives the box.
fn is<'a, T: Error + 'static>(error: &'a (dyn Error + 'static)) -> Option<&'a T> {
    error
        .downcast_ref::<T>()
        .or_else(|| error.downcast_ref::<Box<T>>().map(|e| &**e))
        .or_else(|| error.downcast_ref::<Arc<T>>().map(|e| &**e))
}

/// What one error says by itself. A transparent variant hides the error it
/// holds from `source`, so each enum with one is read here.
fn known(error: &(dyn Error + 'static)) -> Option<Fault> {
    if let Some(e) = is::<matrix_sdk::Error>(error) {
        Some(sdk(e))
    } else if let Some(e) = is::<HttpError>(error) {
        Some(http(e))
    } else if let Some(e) = is::<timeline::Error>(error) {
        Some(of_timeline(e))
    } else if let Some(e) = is::<EventCacheError>(error) {
        Some(event_cache(e))
    } else if let Some(e) = is::<PaginatorError>(error) {
        Some(paginator(e))
    } else if let Some(e) = is::<RecoveryError>(error) {
        Some(recovery(e))
    } else if let Some(e) = is::<RoomSendQueueError>(error) {
        Some(Fault::plain(send_queue(e)))
    } else if let Some(e) = is::<ClientBuildError>(error) {
        Some(client_build(e))
    } else if let Some(e) = is::<OAuthError>(error) {
        Some(oauth(e))
    } else if let Some(e) = is::<OAuthDiscoveryError>(error) {
        Some(oauth_discovery(e))
    } else if let Some(e) = is::<sync_service::Error>(error) {
        Some(Fault::of_sync(e))
    } else if let Some(e) = is::<room_list_service::Error>(error) {
        Some(room_list(e))
    } else if is::<matrix_sdk::StoreError>(error).is_some() {
        Some(Fault::plain("store"))
    } else if let Some(e) = is::<matrix_sdk::reqwest::Error>(error) {
        Some(Fault::plain(kyubi_net::failure::request_word(e)))
    } else if let Some(e) = is::<std::io::Error>(error) {
        Some(Fault::plain(kyubi_net::failure::io_word(e)))
    } else if let Some(e) = is::<rusqlite::Error>(error) {
        Some(Fault::plain(sqlite(e)))
    } else {
        own(error).map(Fault::plain)
    }
}

/// What SQLite says of a database. Its text can hold a path or a statement.
fn sqlite(error: &rusqlite::Error) -> &'static str {
    use rusqlite::ErrorCode as Code;
    match error.sqlite_error_code() {
        Some(Code::DiskFull) => "disk_full",
        Some(Code::DatabaseCorrupt) => "damaged",
        Some(Code::NotADatabase) => "does_not_open",
        Some(Code::DatabaseBusy | Code::DatabaseLocked) => "file_busy",
        Some(Code::PermissionDenied) => "permission_denied",
        Some(Code::ReadOnly) => "read_only_disk",
        Some(Code::CannotOpen) => "cannot_open",
        Some(Code::SystemIoFailure) => "io",
        _ => "sqlite",
    }
}

/// The word for an error of kyubi's own that has no cause, and `None` for
/// one whose cause says why.
fn own(error: &(dyn Error + 'static)) -> Option<&'static str> {
    if let Some(e) = is::<CryptoError>(error) {
        return e.reason();
    }
    if let Some(e) = is::<SealError>(error) {
        return match e {
            SealError::Unreadable => Some("does_not_open"),
            SealError::Random => Some("no_randomness"),
            SealError::Io(..) => None,
        };
    }
    if let Some(e) = is::<StoreError>(error) {
        return match e {
            StoreError::TooLarge => Some("too_large"),
            StoreError::Unavailable(_) => Some("no_keyring"),
            StoreError::Keyring(_) => Some("keyring"),
            StoreError::BadName => Some("bad_name"),
            StoreError::Random => Some("no_randomness"),
            StoreError::File(..) | StoreError::KeyFile(_) => None,
        };
    }
    if let Some(e) = is::<RegistryError>(error) {
        return match e {
            RegistryError::Unreadable => Some("does_not_open"),
            RegistryError::Seal(_) => None,
        };
    }
    if let Some(e) = is::<SessionError>(error) {
        return match e {
            SessionError::Malformed => Some("malformed"),
            SessionError::Store(_) | SessionError::Seal(_) => None,
        };
    }
    if let Some(e) = is::<LoginError>(error) {
        return match e {
            LoginError::TimedOut => Some("timeout"),
            LoginError::NoSession => Some("no_session"),
            LoginError::OtherUser { .. } => Some("other_user"),
            LoginError::Offers => Some("offers_unread"),
            LoginError::Page => Some("no_page"),
            LoginError::Build(_)
            | LoginError::Rejected(_)
            | LoginError::GrantRejected(_)
            | LoginError::Accepted(_)
            | LoginError::Restore(_) => None,
        };
    }
    match is::<BuildError>(error)? {
        BuildError::BadUrl(_) => Some("bad_url"),
        BuildError::Refused(_) => Some("policy"),
        BuildError::Denied => Some("egress_denied"),
        BuildError::Http(_) => Some("no_http_client"),
        BuildError::Unsupported => Some("no_sliding_sync"),
        BuildError::Tor(_) => Some("no_tor"),
        BuildError::DatabaseShut => Some("database_shut"),
        BuildError::Versions(_) | BuildError::Databases(_) | BuildError::Build(_) => None,
    }
}

fn sdk(error: &matrix_sdk::Error) -> Fault {
    use matrix_sdk::Error as Sdk;
    let why = match error {
        Sdk::Http(e) => return http(e),
        Sdk::EventCache(e) => return event_cache(e),
        Sdk::UnknownError(e) => return Fault::of(&**e),
        Sdk::Io(e) => kyubi_net::failure::io_word(e),
        Sdk::Timeout => "timeout",
        Sdk::AuthenticationRequired => "not_logged_in",
        Sdk::InsufficientData => "not_in_store",
        Sdk::BadCryptoStoreState | Sdk::NoOlmMachine => "no_crypto",
        Sdk::OlmError(_) | Sdk::MegolmError(_) | Sdk::DecryptorError(_) => "crypto",
        Sdk::SignatureError(_) => "signature",
        Sdk::CryptoStoreError(_)
        | Sdk::StateStore(_)
        | Sdk::EventCacheStore(_)
        | Sdk::MediaStore(_) => "store",
        Sdk::CrossProcessLockError(_) => "store_lock",
        Sdk::SerdeJson(_) => "json",
        Sdk::SlidingSync(_) => "sync_answer",
        Sdk::WrongRoomState(_) => "wrong_room_state",
        Sdk::OAuth(e) => return oauth(e),
        Sdk::ConcurrentRequestFailed => "concurrent_request",
        Sdk::SendQueueWedgeError(_) => "send_queue",
        Sdk::BackupNotEnabled => "no_backup",
        Sdk::Media(_) => "media",
        _ => "sdk",
    };
    Fault::plain(why)
}

fn http(error: &HttpError) -> Fault {
    match error {
        HttpError::Reqwest(e) => Fault::plain(kyubi_net::failure::request_word(e)),
        HttpError::Cached(e) => http(e),
        HttpError::IntoHttp(_) => Fault::plain("request_not_built"),
        HttpError::RefreshToken(e) => match e {
            RefreshTokenError::RefreshTokenRequired => Fault::plain("no_refresh_token"),
            RefreshTokenError::MatrixAuth(e) => http(e),
            RefreshTokenError::OAuth(e) => oauth(e),
        },
        HttpError::Api(e) => match &**e {
            FromHttpResponseError::Server(UiaaResponse::MatrixError(e)) => Fault {
                why: "refused",
                status: Some(e.status_code.as_u16()),
                code: e.error_kind().map(|kind| code(kind.errcode().as_str())),
            },
            FromHttpResponseError::Server(UiaaResponse::AuthResponse(_)) => {
                Fault::plain("needs_password")
            }
            _ => Fault::plain("unreadable_answer"),
        },
    }
}

fn room_list(error: &room_list_service::Error) -> Fault {
    match error {
        room_list_service::Error::SlidingSync(e) => sdk(e),
        room_list_service::Error::EventCache(e) => event_cache(e),
        _ => Fault::plain("room_list"),
    }
}

fn client_build(error: &ClientBuildError) -> Fault {
    let why = match error {
        ClientBuildError::Http(e) => return http(e),
        ClientBuildError::AutoDiscovery(_) => "discovery",
        ClientBuildError::SqliteStore(_) => "store",
        ClientBuildError::Url(_) => "bad_url",
        ClientBuildError::InvalidServerName | ClientBuildError::MissingHomeserver => {
            "bad_server_name"
        }
        ClientBuildError::SlidingSyncVersion(_) => "no_sliding_sync",
        ClientBuildError::WellKnownLookupDisabled => "sdk",
    };
    Fault::plain(why)
}

/// Why a request to the authorization server failed. What it answers is its
/// own words, of which none is logged.
///
/// A macro, since the bound of the error's type parameter is a trait of
/// `oauth2` that the SDK does not export.
macro_rules! oauth_request {
    ($error:expr) => {
        match $error {
            OAuthRequestError::ServerResponse(_) => Fault::plain("oauth_refused"),
            OAuthRequestError::Parse(..) => Fault::plain("unreadable_answer"),
            e => Fault::beneath(e).unwrap_or(Fault::plain("oauth")),
        }
    };
}

/// Why something with the authorization server failed.
fn oauth(error: &OAuthError) -> Fault {
    match error {
        OAuthError::Discovery(e) => oauth_discovery(e),
        OAuthError::RefreshToken(e)
        | OAuthError::AuthorizationCode(OAuthAuthorizationCodeError::RequestToken(e)) => {
            oauth_request!(e)
        }
        OAuthError::ClientRegistration(OAuthClientRegistrationError::OAuth(e)) => oauth_request!(e),
        OAuthError::Logout(OAuthTokenRevocationError::Revoke(e)) => oauth_request!(e),
        OAuthError::AuthorizationCode(OAuthAuthorizationCodeError::Cancelled) => {
            Fault::plain("cancelled")
        }
        OAuthError::AuthorizationCode(OAuthAuthorizationCodeError::Authorization(_)) => {
            Fault::plain("oauth_refused")
        }
        OAuthError::SessionMismatch => Fault::plain("other_user"),
        _ => Fault::plain("oauth"),
    }
}

fn oauth_discovery(error: &OAuthDiscoveryError) -> Fault {
    match error {
        OAuthDiscoveryError::Http(e) => http(e),
        OAuthDiscoveryError::Oidc(e) => oauth_request!(e),
        OAuthDiscoveryError::NotSupported => Fault::plain("no_oauth"),
        _ => Fault::plain("oauth_metadata"),
    }
}

/// The known code that `sent` is.
fn code(sent: &str) -> &'static str {
    CODES
        .into_iter()
        .find(|known| *known == sent)
        .unwrap_or("other")
}

fn event_cache(error: &EventCacheError) -> Fault {
    match error {
        EventCacheError::PaginationError(e) => sdk(e),
        EventCacheError::InitialPaginationError(e) => paginator(e),
        EventCacheError::Storage(_) => Fault::plain("store"),
        EventCacheError::LockingStorage(_) => Fault::plain("store_lock"),
        EventCacheError::ClientDropped => Fault::plain("account_stopped"),
        _ => Fault::plain("event_cache"),
    }
}

fn paginator(error: &PaginatorError) -> Fault {
    match error {
        PaginatorError::SdkError(e) => sdk(e),
        PaginatorError::EventNotFound(_) => Fault::plain("no_such_event"),
        PaginatorError::InvalidPreviousState { .. } => Fault::plain("already_loading"),
    }
}

fn of_timeline(error: &timeline::Error) -> Fault {
    use timeline::Error as Timeline;
    let why = match error {
        Timeline::Sdk(e) => return sdk(e),
        Timeline::EventCacheError(e)
        | Timeline::PaginationError(PaginationError::EventCache(e)) => return event_cache(e),
        Timeline::PaginationError(PaginationError::Pagination(e)) => return paginator(e),
        Timeline::RedactError(RedactError::HttpError(e)) => return http(e),
        Timeline::SendQueueError(e) => send_queue(e),
        Timeline::EventNotInTimeline(_) => "not_in_timeline",
        Timeline::UnsupportedEvent => "unsupported_event",
        Timeline::UnknownEncryptionState => "encryption_unknown",
        Timeline::EventCacheIsDisabled => "event_cache",
        Timeline::InvalidAttachmentData
        | Timeline::InvalidAttachmentFileName
        | Timeline::FailedSendingAttachment => "attachment",
        _ => "timeline",
    };
    Fault::plain(why)
}

const fn send_queue(error: &RoomSendQueueError) -> &'static str {
    match error {
        RoomSendQueueError::RoomNotJoined => "not_joined",
        RoomSendQueueError::RoomDisappeared => "account_stopped",
        RoomSendQueueError::StorageError(_) => "store",
        _ => "send_queue",
    }
}

fn recovery(error: &RecoveryError) -> Fault {
    let why = match error {
        RecoveryError::BackupExistsOnServer => "backup_exists",
        RecoveryError::Sdk(e) | RecoveryError::SecretStorage(SecretStorageError::Sdk(e)) => {
            return sdk(e);
        }
        RecoveryError::SecretStorage(e) => match e {
            SecretStorageError::SecretStorageKey(_) => "wrong_recovery_key",
            SecretStorageError::MissingKeyInfo { .. } => "no_secret_storage",
            SecretStorageError::ImportError { .. } => "secret_not_imported",
            SecretStorageError::Storage(_) => "store",
            _ => "secret_storage",
        },
    };
    Fault::plain(why)
}

/// The fields of an event that names a failure by itself and says with them
/// what was beneath it. The log leaves out the empty ones.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Cause {
    /// [`Fault::why`].
    pub(crate) why: Option<&'static str>,
    /// [`Fault::status`].
    pub(crate) status: Option<u16>,
    /// [`Fault::code`].
    pub(crate) code: Option<&'static str>,
}

/// What was beneath `error`, if anything.
pub(crate) fn cause(error: &(dyn Error + 'static)) -> Cause {
    Fault::beneath(error).map_or_else(Cause::default, |fault| Cause {
        why: Some(fault.why),
        status: fault.status,
        code: fault.code,
    })
}

/// The word for how writing or reading something in a blocking task failed;
/// `None` where it went well.
pub(crate) fn blocked<T, E: Error + 'static>(
    ended: &Result<Result<T, E>, tokio::task::JoinError>,
) -> Option<&'static str> {
    match ended {
        Ok(Ok(_)) => None,
        Ok(Err(e)) => Some(Fault::of(e).why),
        Err(_) => Some("panicked"),
    }
}

/// Logs that `command`, a written-out name, failed with `error`.
pub(crate) fn failed(command: &'static str, error: &(dyn Error + 'static)) {
    log(command, None, Fault::of(error));
}

/// Logs that `command` failed for a reason of kyubi's own, `why`.
pub(crate) fn failed_by(command: &'static str, why: &'static str) {
    log(command, None, Fault::plain(why));
}

/// What a request with a time limit was answered; `None`, with why in the
/// log, where it failed or its time ran out.
pub(crate) fn in_time<T, E: Error + 'static>(
    command: &'static str,
    ended: Result<Result<T, E>, tokio::time::error::Elapsed>,
) -> Option<T> {
    match ended {
        Ok(Ok(answer)) => Some(answer),
        Ok(Err(error)) => {
            failed(command, &error);
            None
        }
        Err(_) => {
            failed_by(command, "timeout");
            None
        }
    }
}

/// Logs that `command` failed with `fault`.
pub(crate) fn failed_with(command: &'static str, fault: Fault) {
    log(command, None, fault);
}

/// Logs that `command` failed for the account's room of that number.
pub(crate) fn failed_in(command: &'static str, room: u64, fault: Fault) {
    log(command, Some(room), fault);
}

fn log(command: &'static str, room: Option<u64>, fault: Fault) {
    let Fault { why, status, code } = fault;
    tracing::warn!(
        name: log_events::ACCOUNT_COMMAND_FAILED,
        command,
        room,
        why,
        status,
        code
    );
}

#[cfg(test)]
mod tests {
    use matrix_sdk::ruma::api::error::ErrorKind;
    use matrix_sdk::ruma::room_id;
    use matrix_sdk::test_utils::logged_in_client;
    use matrix_sdk::test_utils::mocks::MatrixMockServer;
    use matrix_sdk::test_utils::wiremock::ResponseTemplate;
    use serde_json::json;

    use super::*;
    use crate::account::actor::StartError;

    #[test]
    fn a_code_the_server_made_up_is_not_repeated() {
        assert_eq!(code("M_FORBIDDEN"), "M_FORBIDDEN");
        assert_eq!(code("@somebody:example.org"), "other");
        assert!(CODES.is_sorted(), "sorted and without a double");
    }

    #[tokio::test]
    async fn an_answer_gives_its_status_and_code_through_every_wrapper() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        server
            .mock_room_join(room_id!("!garden:example.org"))
            .respond_with(ResponseTemplate::new(403).set_body_json(json!({
                "errcode": "M_FORBIDDEN",
                "error": "You are not invited to !garden:example.org",
            })))
            .mount()
            .await;
        let error = client
            .join_room_by_id(room_id!("!garden:example.org"))
            .await
            .expect_err("the server refuses");
        assert_eq!(error.client_api_error_kind(), Some(&ErrorKind::Forbidden));
        let refused = Fault {
            why: "refused",
            status: Some(403),
            code: Some("M_FORBIDDEN"),
        };
        assert_eq!(Fault::of(&error), refused);
        assert_eq!(Fault::of(&CryptoError::at("join")(error)), refused);
    }

    #[tokio::test]
    async fn a_page_that_does_not_load_says_why_through_the_timeline() {
        let server = MatrixMockServer::new().await;
        let client = server.client_builder().build().await;
        let id = room_id!("!garden:example.org");
        let room = server.sync_joined_room(&client, id).await;
        server
            .mock_room_messages()
            .respond_with(ResponseTemplate::new(403).set_body_json(json!({
                "errcode": "ORG.EXAMPLE.GARDEN_IS_CLOSED",
                "error": "!garden:example.org is closed",
            })))
            .mount()
            .await;
        let timeline = timeline::TimelineBuilder::new(&room)
            .build()
            .await
            .expect("a timeline");
        let error = timeline
            .paginate_backwards(10)
            .await
            .expect_err("the server refuses");
        assert_eq!(
            Fault::of(&error),
            Fault {
                why: "refused",
                status: Some(403),
                code: Some("other"),
            }
        );
    }

    /// What a request to a server that is not there fails with.
    async fn unanswered() -> HttpError {
        let closed = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("a port");
        let address = closed.local_addr().expect("its address");
        drop(closed);
        let client = logged_in_client(Some(format!("http://{address}"))).await;
        client.devices().await.expect_err("nobody answers")
    }

    /// Each of these hides the error it holds from `source`, or is one that
    /// does behind another.
    #[tokio::test]
    async fn a_failed_connection_shows_through_every_error_a_start_or_a_login_ends_with() {
        let discovery = async || OAuthDiscoveryError::Http(unanswered().await);
        let oauth = async || OAuthError::Discovery(discovery().await);
        let sdk = async || matrix_sdk::Error::from(unanswered().await);
        let errors: [(&str, Box<dyn Error>); 9] = [
            ("the request", Box::new(unanswered().await)),
            (
                "the build",
                Box::new(BuildError::Build(ClientBuildError::Http(
                    unanswered().await,
                ))),
            ),
            (
                "the build of a login",
                Box::new(LoginError::Build(BuildError::Build(
                    ClientBuildError::Http(unanswered().await),
                ))),
            ),
            ("the discovery", Box::new(discovery().await)),
            (
                "the browser's login",
                Box::new(LoginError::GrantRejected(Box::new(
                    matrix_sdk::Error::OAuth(Box::new(oauth().await)),
                ))),
            ),
            (
                "the refresh of a token",
                Box::new(HttpError::RefreshToken(RefreshTokenError::OAuth(Arc::new(
                    oauth().await,
                )))),
            ),
            (
                "the start of sync",
                Box::new(StartError::Sync(sync_service::Error::RoomList(
                    room_list_service::Error::SlidingSync(sdk().await),
                ))),
            ),
            (
                "the start of the encryption's sync",
                Box::new(StartError::Sync(sync_service::Error::EncryptionSync(
                    encryption_sync_service::Error::SlidingSync(sdk().await),
                ))),
            ),
            (
                "the start of the room list",
                Box::new(StartError::RoomList(room_list_service::Error::SlidingSync(
                    sdk().await,
                ))),
            ),
        ];
        for (what, error) in errors {
            assert_eq!(
                Fault::of(&*error),
                Fault::plain("connection_refused"),
                "{what}"
            );
        }
    }

    #[test]
    fn a_store_that_fails_is_told_from_the_rest() {
        let error = matrix_sdk::StoreError::StoreLocked;
        assert_eq!(Fault::of(&error), Fault::plain("store"));
    }

    #[test]
    fn a_full_disk_shows_through_the_error_of_a_sealed_file() {
        let full = std::io::Error::new(std::io::ErrorKind::StorageFull, "/some/path");
        let error = SealError::Io("written", full);
        assert_eq!(Fault::of(&error), Fault::plain("disk_full"));
        assert_eq!(
            Fault::of(&SealError::Unreadable),
            Fault::plain("does_not_open")
        );
    }

    /// A real answer of SQLite's, about a file that is no database.
    #[test]
    fn a_file_that_is_no_database_does_not_open() {
        let path = std::env::temp_dir().join(format!("kyubi-fault-{}", std::process::id()));
        std::fs::write(&path, [b'x'; 4096]).expect("a file");
        let read = rusqlite::Connection::open(&path)
            .and_then(|db| db.query_row("SELECT count(*) FROM sqlite_schema", [], |_| Ok(())));
        std::fs::remove_file(&path).expect("the file goes");
        let error = read.expect_err("no database");
        assert_eq!(Fault::of(&error), Fault::plain("does_not_open"));
    }
}
