// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The secret copy on macOS: the general pasteboard, with the markers of
//! nspasteboard.org ("Identifying and Handling Transient or Special Data on
//! the Clipboard", read 2026-12-13).
//!
//! `clearContents` starts a new pasteboard content and raises its change
//! count; `setData:forType:` adds a type to that content without raising
//! it. A clipboard manager that polls the change count can therefore read
//! the content while it is still being written, so the markers are written
//! before the text: whenever the text is there, so are they (the ordering is
//! inferred from `AppKit`'s documentation of `changeCount`, not tested). The
//! copy's number is the change count after it.

use objc2_app_kit::NSPasteboard;
use objc2_foundation::{NSData, NSString};

use super::{ClipboardError, HTML_MOST};

/// `NSPasteboardTypeString`'s value, the UTI of UTF-8 plain text. Named by
/// value rather than through the `AppKit` static, which only an `unsafe`
/// read would reach.
const TEXT: &str = "public.utf8-plain-text";

/// `NSPasteboardTypeHTML`'s value, by value for the same reason.
const HTML: &str = "public.html";

/// The markers: the content is confidential (`ConcealedType`) and will not
/// stay (`TransientType`), so a history should neither show nor keep it.
const MARKS: [&str; 2] = [
    "org.nspasteboard.ConcealedType",
    "org.nspasteboard.TransientType",
];

/// The pasteboard's change count as a copy's number. It is an `NSInteger`
/// that only rises from zero; a negative one would be a broken pasteboard.
fn count(pasteboard: &NSPasteboard) -> Result<u64, ClipboardError> {
    u64::try_from(pasteboard.changeCount()).map_err(|_negative| ClipboardError::Os)
}

pub(super) fn copy(text: &str) -> Result<u64, ClipboardError> {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let empty = NSData::with_bytes(&[]);
    for mark in MARKS {
        if !pasteboard.setData_forType(Some(&empty), &NSString::from_str(mark)) {
            return Err(ClipboardError::Os);
        }
    }
    // The text goes into an `NSData` the pasteboard keeps; this process
    // holds no other copy of it after the call.
    let data = NSData::with_bytes(text.as_bytes());
    if !pasteboard.setData_forType(Some(&data), &NSString::from_str(TEXT)) {
        // Markers alone, no secret: clear them rather than leave an empty
        // marked content behind.
        pasteboard.clearContents();
        return Err(ClipboardError::Os);
    }
    count(&pasteboard)
}

/// The plain copy: the text alone, with no marker.
pub(super) fn copy_unmarked(text: &str) -> Result<(), ClipboardError> {
    let pasteboard = NSPasteboard::generalPasteboard();
    pasteboard.clearContents();
    let data = NSData::with_bytes(text.as_bytes());
    if pasteboard.setData_forType(Some(&data), &NSString::from_str(TEXT)) {
        Ok(())
    } else {
        Err(ClipboardError::Os)
    }
}

/// The plain copy of `text` with `html` beside it. A pasteboard that takes
/// the text and not the HTML holds the text alone.
pub(super) fn copy_formatted(text: &str, html: &str) -> Result<(), ClipboardError> {
    copy_unmarked(text)?;
    let data = NSData::with_bytes(html.as_bytes());
    let _taken =
        NSPasteboard::generalPasteboard().setData_forType(Some(&data), &NSString::from_str(HTML));
    Ok(())
}

/// The HTML on the pasteboard, if it holds any.
pub(super) fn html() -> Option<Vec<u8>> {
    let data = NSPasteboard::generalPasteboard().dataForType(&NSString::from_str(HTML))?;
    (data.len() <= HTML_MOST).then(|| data.to_vec())
}

pub(super) fn clear_if_current(sequence: u64) -> Result<bool, ClipboardError> {
    let pasteboard = NSPasteboard::generalPasteboard();
    // Unlike the Windows clipboard, the pasteboard cannot be held while the
    // count is compared: a copy by another program between the read and
    // `clearContents` would be wiped (inferred, not tested).
    if count(&pasteboard)? != sequence {
        return Ok(false);
    }
    pasteboard.clearContents();
    Ok(true)
}
