// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a library's record says of devices (D775).
//!
//! A device ID or a device's key tells anyone who can ask a homeserver for
//! keys whose device it is, and the redactor can't know one: it is a word
//! like any other. So it is found by where it stands, by the name of its
//! field or by the text before it, and replaced before anything is kept, in
//! the clear form too. The tag in its place is the same for the same device
//! during one run, so that records about it can still be told together.
//! kyubi's own events hold no such value.
//!
//! The names and texts were read in matrix-sdk 0.21.0 and its crates. The
//! names are matched by what they contain, since an update may bring more of
//! them; the texts are compared as [`super::harmless`] compares its own.

use std::fmt::Write as _;

/// A field of one of these names holds a device, a device's key, or the
/// number of an encryption session, which belongs to one sender's device.
fn is_of_devices(field: &str) -> bool {
    field != "state_key"
        && (["device", "curve25519", "ed25519", "session_id"]
            .iter()
            .any(|part| field.contains(part))
            || field == "session"
            || field.ends_with("_key")
            || field.ends_with("_keys"))
}

/// A field of one of these names holds a list in which every device and every
/// encryption session is a string of its own, beside something worth keeping:
/// whose device it is, or what went wrong with the session.
fn is_list_of_devices(field: &str) -> bool {
    field.ends_with("devices_by_user") || field == "sessions" || field.ends_with("_by_olm_session")
}

/// The records whose text itself names a device or a key: the module, and the
/// text up to it.
const TEXTS: [(&str, &str); 9] = [
    // `verification/sas/helpers.rs`
    ("matrix_sdk_crypto::verification::sas::helpers", "Key ID "),
    // `verification/mod.rs`
    (
        "matrix_sdk_crypto::verification",
        "Can't sign the device keys for ",
    ),
    // `olm/account.rs`, the two keys
    (
        "matrix_sdk_crypto::olm::account",
        "Received a to-device message with sender_device_keys with incorrect ed25519 key: ",
    ),
    (
        "matrix_sdk_crypto::olm::account",
        "Received a to-device message with sender_device_keys with incorrect curve25519 key: ",
    ),
    // `session_manager/group_sessions/share_strategy.rs`
    (
        "matrix_sdk_crypto::session_manager::group_sessions::share_strategy",
        "Rotating a room key due to these devices being deleted/blacklisted ",
    ),
    // `session_manager/sessions.rs`
    (
        "matrix_sdk_crypto::session_manager::sessions",
        "Tried to create an Olm session for ",
    ),
    // `olm/account.rs`, an error that holds two identity keys
    (
        "matrix_sdk_crypto::olm::account",
        "Failed to create a new Olm session from a pre-key message: ",
    ),
    // matrix-sdk's `encryption/backups/mod.rs`
    (
        "matrix_sdk::encryption::backups",
        "Couldn't deserialize a room key we downloaded from backups, session ID: ",
    ),
    (
        "matrix_sdk::encryption::backups",
        "Couldn't decrypt a room key we downloaded from backups, session ID: ",
    ),
];

/// The errors of a module that name a device or its keys, beside a text that
/// says what failed: `error` of `session_manager/sessions.rs` ("Error creating
/// Olm session", `SessionCreationError`).
const ERRORS: [&str; 1] = ["matrix_sdk_crypto::session_manager::sessions"];

/// `value` as the record may keep it, if `field` of the library's module
/// `target` holds a device: every device in it replaced by `tag`'s answer.
/// None if it holds none.
pub(super) fn without(
    target: &str,
    field: &str,
    value: &str,
    tag: impl Fn(&str) -> String,
) -> Option<String> {
    if field == "message" {
        return TEXTS
            .iter()
            .filter(|(module, _)| *module == target)
            .find_map(|(_, start)| Some((start, value.strip_prefix(start)?)))
            .map(|(start, rest)| format!("{start}{}", tag(rest)));
    }
    // The people in it stay, for the redactor.
    if is_list_of_devices(field) {
        return Some(quoted(value, tag));
    }
    if field == "error" && ERRORS.contains(&target) {
        // What kind it is stays: the name that Rust begins an error with.
        let end = value.find(|c: char| !c.is_ascii_alphanumeric());
        let (kind, rest) = value.split_at(end.unwrap_or(value.len()));
        return Some(format!("{kind}{}", tag(rest)));
    }
    is_of_devices(field).then(|| tag(value))
}

/// `value`, a `Debug` text, with every quoted string in it that is no user ID
/// replaced.
fn quoted(value: &str, tag: impl Fn(&str) -> String) -> String {
    let mut kept = String::with_capacity(value.len());
    let mut rest = value;
    while let Some((before, after)) = rest.split_once('"') {
        kept.push_str(before);
        let end = end_of_string(after);
        let (string, left) = after.split_at_checked(end).unwrap_or((after, ""));
        if string.starts_with('@') && string.contains(':') {
            let _infallible = write!(kept, "\"{string}\"");
        } else {
            kept.push_str(&tag(string));
        }
        rest = left.strip_prefix('"').unwrap_or(left);
    }
    kept.push_str(rest);
    kept
}

/// Where the string that `text` begins with ends: at the first quote that no
/// backslash stands before, or with the text.
fn end_of_string(text: &str) -> usize {
    let mut escaped = false;
    for (at, c) in text.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => return at,
            _ => {}
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tag(of: &str) -> String {
        format!("<device::{}>", of.len())
    }

    #[test]
    fn people_stay_and_devices_go() {
        let given = r#"{"@a:hs.example.org": {"QZONE", "QZ\"@b:c\""}, "@b:hs.example.org": {"@QZ"}, "QZcut"#;
        let kept = without("m", "missing_devices_by_user", given, tag).expect("of devices");
        assert_eq!(
            kept,
            "{\"@a:hs.example.org\": {<device::5>, <device::10>}, \
             \"@b:hs.example.org\": {<device::3>}, <device::5>"
        );
    }

    /// B1826: what went wrong with each session stays, and the session goes.
    #[test]
    fn an_olm_session_goes_and_its_error_stays() {
        let given = r#"[("QZone", MissingMessageKey(2)), ("QZ+two", InvalidMAC(MacError))]"#;
        assert_eq!(
            without("m", "errors_by_olm_session", given, tag).as_deref(),
            Some("[(<device::5>, MissingMessageKey(2)), (<device::6>, InvalidMAC(MacError))]")
        );
        let given = r#"{"@a:hs.example.org": {"QZDEVICE": SessionInfo { session_id: "QZone" }}}"#;
        assert_eq!(
            without("m", "sessions", given, tag).as_deref(),
            Some("{\"@a:hs.example.org\": {<device::8>: SessionInfo { session_id: <device::5> }}}")
        );
    }

    #[test]
    fn a_device_is_told_by_its_field_or_the_text_before_it() {
        for field in [
            "device",
            "from_device",
            "new_devices",
            "rehydrated_device_id",
            "sender_key",
            "identity_keys",
            "session_id",
            "session",
        ] {
            assert_eq!(
                without("m", field, "\"QZDEVICE\"", tag).as_deref(),
                Some("<device::10>"),
                "{field}"
            );
        }
        for field in ["user_id", "room_id", "state_key", "error", "message"] {
            assert_eq!(without("m", field, "QZDEVICE", tag), None, "{field}");
        }
        let (module, start) = TEXTS[0];
        let text = format!("{start}ed25519:QZDEVICE in MAC event");
        assert_eq!(
            without(module, "message", &text, tag).as_deref(),
            Some("Key ID <device::29>")
        );
        assert_eq!(without("elsewhere", "message", &text, tag), None);
        let error = "OneTimeKeyMissing(\"@a:hs.example.org\", \"QZDEVICE\")";
        let kept = without(ERRORS[0], "error", error, tag).expect("of a device");
        assert!(kept.starts_with("OneTimeKeyMissing<device::"), "{kept}");
        assert!(!kept.contains("QZDEVICE"), "{kept}");
    }
}
