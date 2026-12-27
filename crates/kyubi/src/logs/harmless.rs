// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The warnings and errors of libraries that report nothing wrong, which
//! the log keeps as `debug` (D772).
//!
//! A library can't know that what it warns about is ordinary in kyubi. Each
//! entry of [`HARMLESS`] names one such record by its module and by its
//! text, as narrowly as the record allows, so that the same
//! library's real failures stay what they are. An entry says what the
//! record means and why nothing is wrong. It is read from the locked
//! version's source: after an update of the library a record whose text
//! changed is a warning again, which is the safe way to be wrong.

use kyubi_matrix::account::own_users::OwnUsers;
use kyubi_ui::logs::FieldValue;

/// One record of a library that reports nothing wrong.
struct Harmless {
    /// The module that logs it.
    target: &'static str,
    /// What tells its text.
    text: Text,
    /// The error it must name, where the text alone doesn't tell the
    /// harmless case from a real one.
    error: Option<&'static str>,
    /// Whether it is harmless only about another person: a record about one
    /// of the user's own accounts, or about nobody, keeps its level.
    of_others: bool,
}

/// How the text of a record is told.
enum Text {
    /// It is this.
    Is(&'static str),
    /// It starts so.
    Starts(&'static str),
    /// It starts with the first and holds the second after that.
    Holds(&'static str, &'static str),
}

impl Text {
    /// Whether `message` is such a text.
    fn fits(&self, message: &str) -> bool {
        match self {
            Self::Is(text) => message == *text,
            Self::Starts(start) => message.starts_with(start),
            Self::Holds(start, part) => message
                .strip_prefix(start)
                .is_some_and(|rest| rest.contains(part)),
        }
    }
}

/// Every such record.
const HARMLESS: [Harmless; 9] = [
    // gpui-component 1.0.0 (`theme/mono_font.rs`, `family_is_installed`)
    // asks for a font that can't exist, to learn what a missing one falls
    // back to. gpui 0.3.0 (`text_system.rs`) warns of every font it doesn't
    // find; any other name is one that kyubi or the user chose.
    Harmless {
        target: "gpui::text_system",
        text: Text::Starts(
            "failed to load font Font { family: \"gpui-kit-font-that-is-not-installed\"",
        ),
        error: None,
        of_others: false,
    },
    // matrix-sdk-crypto 0.20.1 (`identities/manager.rs`,
    // `update_or_create_device`): somebody's device was published without
    // its signing key. The SDK leaves the device out and doesn't store it,
    // so it says this again at every query of that person's keys, and nobody
    // but them can mend it. Another error, such as a signature that doesn't
    // verify, may be an attack.
    Harmless {
        target: "matrix_sdk_crypto::identities::manager",
        text: Text::Starts("Rejecting a previously unseen device"),
        error: Some("MissingSigningKey"),
        of_others: true,
    },
    // matrix-sdk 0.20.1 (`http_client/mod.rs`, `log_error`) logs every
    // answer that is no success. "Not found" is how a homeserver says that
    // something was never set: a `.well-known`, a key backup, account data.
    // Whoever asked decides whether it is a failure and says so.
    Harmless {
        target: "matrix_sdk::http_client",
        text: Text::Starts(
            "Error while sending request: Api(Server(MatrixError(Error { status_code: 404, \
               body: Standard(StandardErrorBody { kind: NotFound,",
        ),
        error: None,
        of_others: false,
    },
    // matrix-sdk-base 0.20.1 (`room/room_info.rs`,
    // `room_version_rules_or_default`): the rules of a room are asked for
    // before its creation event was read, which happens once for a room the
    // first sync brings. It then takes room version 11's.
    Harmless {
        target: "matrix_sdk_base::room::room_info",
        text: Text::Starts(
            "Unable to get the room version rules, defaulting to rules for room version ",
        ),
        error: None,
        of_others: false,
    },
    // matrix-sdk 0.20.1 (`event_cache/redecryptor.rs`, `decrypt_event`):
    // matrix-sdk-crypto has just logged the same failure with its reason
    // ("Failed to decrypt a room event"), and that record stays. With an
    // error in its text it is another failure, which nothing else says.
    Harmless {
        target: "matrix_sdk::event_cache::redecryptor",
        text: Text::Is(
            "Failed to redecrypt an event despite receiving a room key or request to redecrypt",
        ),
        error: None,
        of_others: false,
    },
    // The next four are what the SDK says of a sync without a connection, a
    // dozen a minute. kyubi says it once, with its reason
    // (`account.sync_failed`), and again when the account is back.
    //
    // matrix-sdk 0.20.1 (`http_client/native.rs`): one attempt of several;
    // what became of the request follows.
    Harmless {
        target: "matrix_sdk::http_client::native",
        text: Text::Holds("Error Reqwest(", " received, will retry in "),
        error: None,
        of_others: false,
    },
    // matrix-sdk 0.20.1 (`http_client/mod.rs`, `log_error`): the request had
    // no answer. Of any other request but the sync's it stays an error.
    Harmless {
        target: "matrix_sdk::http_client",
        text: Text::Holds("Error while sending request: Reqwest(", "/sync?"),
        error: None,
        of_others: false,
    },
    // matrix-sdk-ui 0.20.1 (`sync_service.rs`): the same failure, by the two
    // syncs that ended with it.
    Harmless {
        target: "matrix_sdk_ui::sync_service",
        text: Text::Holds("Error while processing ", " in sync service: "),
        error: None,
        of_others: false,
    },
    // matrix-sdk-ui 0.20.1 (`sync_service.rs`): a sync is stopped that had
    // already ended.
    Harmless {
        target: "matrix_sdk_ui::sync_service",
        text: Text::Holds(
            "unable to stop ",
            "SlidingSync's internal channel is broken",
        ),
        error: None,
        of_others: false,
    },
];

/// The value of the text field `name`, as the library wrote it.
pub(super) fn text<'a>(fields: &'a [(String, FieldValue)], name: &str) -> Option<&'a str> {
    fields.iter().find_map(|(field, value)| match value {
        FieldValue::Str(text) if field == name => Some(text.clear()),
        _ => None,
    })
}

/// The module that logged a record: `target`, or for one that came through
/// the `log` crate, whose records all have the target `log`, the one it
/// names in a field.
pub(super) fn module<'a>(target: &'a str, fields: &'a [(String, FieldValue)]) -> &'a str {
    if target == "log" {
        text(fields, "log.target").unwrap_or(target)
    } else {
        target
    }
}

/// Whether the record of `module` with `fields` is one of [`HARMLESS`].
/// `own` holds the user's own accounts.
pub(super) fn is_harmless(module: &str, fields: &[(String, FieldValue)], own: &OwnUsers) -> bool {
    let Some(message) = text(fields, "message") else {
        return false;
    };
    HARMLESS.iter().any(|known| {
        known.target == module
            && known.text.fits(message)
            && known
                .error
                .is_none_or(|error| text(fields, "error") == Some(error))
            && (!known.of_others
                // The SDK writes the ID as Rust does a string, in quotes.
                || text(fields, "user_id")
                    .is_some_and(|user| !own.holds(user.trim_matches('"'))))
    })
}
