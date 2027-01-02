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

use jiff::{SignedDuration, Timestamp};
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
    /// What else must hold of the record.
    only: Only,
}

/// When a record of a known text is harmless.
#[derive(Clone, Copy)]
enum Only {
    Always,
    /// Only about other people: a record about one of the user's own
    /// accounts, or about nobody, keeps its level.
    OfOthers,
    /// Only about a message that was sent more than [`OLD`] ago (D1433).
    Old,
    /// Only where the next attempt comes within [`SOON`].
    Soon,
}

/// The longest that matrix-sdk waits by itself between two attempts
/// (`http_client/native.rs`, `make_backoff`). A homeserver may have it wait for
/// hours, and nothing else says so.
const SOON: SignedDuration = SignedDuration::from_mins(1);

/// How long a message that can't be read is news. Its key should have come
/// with it, but the account may have been offline for some days.
const OLD: SignedDuration = SignedDuration::from_hours(7 * 24);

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
const HARMLESS: [Harmless; 15] = [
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
        only: Only::Always,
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
        only: Only::OfOthers,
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
        only: Only::Always,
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
        only: Only::Always,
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
        only: Only::Always,
    },
    // The next four are what the SDK says of a sync without a connection, a
    // dozen a minute. kyubi says it once, with its reason
    // (`account.sync_failed`), and again when the account is back.
    //
    // matrix-sdk 0.21.0 (`http_client/native.rs`): one attempt of several,
    // whether nobody answered or a server said that it can't just now, as it
    // does for a picture that another server doesn't give out. What became of
    // the request follows, unless the homeserver puts it off for long.
    Harmless {
        target: "matrix_sdk::http_client::native",
        text: Text::Holds("Error ", " received, will retry in "),
        error: None,
        only: Only::Soon,
    },
    // matrix-sdk 0.20.1 (`http_client/mod.rs`, `log_error`): the request had
    // no answer. Of any other request but the sync's it stays an error.
    Harmless {
        target: "matrix_sdk::http_client",
        text: Text::Holds("Error while sending request: Reqwest(", "/sync?"),
        error: None,
        only: Only::Always,
    },
    // matrix-sdk-ui 0.20.1 (`sync_service.rs`): the same failure, by the two
    // syncs that ended with it.
    Harmless {
        target: "matrix_sdk_ui::sync_service",
        text: Text::Holds("Error while processing ", " in sync service: "),
        error: None,
        only: Only::Always,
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
        only: Only::Always,
    },
    // matrix-sdk 0.21.0 (`http_client/mod.rs`, `log_error`): a request for
    // older messages had no answer. Each place in kyubi that makes one says
    // so: `history.refused`, `account.command_failed` or
    // `account.room_preview_answered`.
    Harmless {
        target: "matrix_sdk::http_client",
        text: Text::Holds("Error while sending request: Reqwest(", "/messages?"),
        error: None,
        only: Only::Always,
    },
    // matrix-sdk-crypto 0.21.0 (`machine/mod.rs`, `decrypt_room_event`): an
    // old message whose key this device never got, or got from a later
    // message on. That doesn't change by itself, and the message says so where
    // it stands (D1433). A recent one stays a warning.
    Harmless {
        target: "matrix_sdk_crypto::machine",
        text: Text::Starts("Failed to decrypt a room event: Can't find the room key to decrypt"),
        error: None,
        only: Only::Old,
    },
    Harmless {
        target: "matrix_sdk_crypto::machine",
        text: Text::Starts(
            "Failed to decrypt a room event: The message was encrypted using an unknown message \
             index, ",
        ),
        error: None,
        only: Only::Old,
    },
    // matrix-sdk-crypto 0.21.0 (`session_manager/sessions.rs`): other
    // people's devices have no one-time key left, mostly because nobody uses
    // them any more. They get no room key, which only their owner can mend. A
    // device of one of the user's own accounts stays a warning.
    Harmless {
        target: "matrix_sdk_crypto::session_manager::sessions",
        text: Text::Starts(
            "Tried to create new Olm sessions, but the signed one-time key was missing",
        ),
        error: None,
        only: Only::OfOthers,
    },
    // matrix-sdk-crypto 0.21.0 (`machine/mod.rs`): an encrypted event for this
    // device of a kind that the SDK doesn't know. It was decrypted and is
    // passed on; kyubi has no use for it either.
    Harmless {
        target: "matrix_sdk_crypto::machine",
        text: Text::Is("Received an unexpected encrypted to-device event"),
        error: None,
        only: Only::Always,
    },
    // matrix-sdk-ui 0.21.0 (`timeline/controller/mod.rs`): a message was sent
    // in a room, and one of the room's open timelines doesn't show it, such as
    // that of a thread, of the pinned messages or around a found one. Whether
    // it was sent is the send queue's to say.
    Harmless {
        target: "matrix_sdk_ui::timeline::controller",
        text: Text::Is("Timeline item not found, can't update send state"),
        error: None,
        only: Only::Always,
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

/// Whether the record of `module` with `fields`, in `spans`, is one of
/// [`HARMLESS`] at the time `now`. `own` holds the user's own accounts.
pub(super) fn is_harmless(
    module: &str,
    fields: &[(String, FieldValue)],
    spans: &[(String, FieldValue)],
    own: &OwnUsers,
    now: Timestamp,
) -> bool {
    let Some(message) = text(fields, "message") else {
        return false;
    };
    HARMLESS.iter().any(|known| {
        known.target == module
            && known.text.fits(message)
            && known
                .error
                .is_none_or(|error| text(fields, "error") == Some(error))
            && match known.only {
                Only::Always => true,
                Only::OfOthers => is_of_others(fields, own),
                Only::Old => is_old(spans, now),
                Only::Soon => is_soon(message),
            }
    })
}

/// Whether the record names people and none of them is the user: in `user_id`,
/// or in a map from people to their devices.
fn is_of_others(fields: &[(String, FieldValue)], own: &OwnUsers) -> bool {
    // The SDK writes an ID as Rust does a string, in quotes.
    if let Some(user) = text(fields, "user_id") {
        return !own.holds(user.trim_matches('"'));
    }
    let Some(people) = text(fields, "missing_devices_by_user") else {
        return false;
    };
    // Of a map that was cut, nobody knows who else is in it.
    let whole = people.ends_with('}');
    let mut named = people
        .split('"')
        .filter(|part| part.starts_with('@'))
        .peekable();
    whole && named.peek().is_some() && named.all(|user| !own.holds(user))
}

/// Whether the message that `spans` are about was sent more than [`OLD`]
/// before `now`. One without a time, or with one that can't be read, is not.
fn is_old(spans: &[(String, FieldValue)], now: Timestamp) -> bool {
    text(spans, "origin_server_ts")
        .and_then(|sent| sent.trim_matches('"').parse::<Timestamp>().ok())
        .is_some_and(|sent| now.duration_since(sent) > OLD)
}

/// Whether the wait that `message` ends with, as Rust writes a duration, is no
/// longer than [`SOON`]. One that can't be read is not.
fn is_soon(message: &str) -> bool {
    let Some((_, wait)) = message.rsplit_once(" will retry in ") else {
        return false;
    };
    let number = |unit| wait.strip_suffix(unit).and_then(|n: &str| n.parse().ok());
    let seconds = number("ms")
        .map(|n: f64| n / 1000.0)
        .or_else(|| number("s"));
    seconds.is_some_and(|seconds| seconds <= SOON.as_secs_f64())
}
