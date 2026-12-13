// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The secret copy on X11: an unmapped input-only window on a connection of
//! its own owns the `CLIPBOARD` selection and answers each reader's
//! `SelectionRequest` (ICCCM, section 2), on a thread, until it receives
//! `SelectionClear`.
//!
//! Ownership is taken at a server timestamp read from a `PropertyNotify`,
//! not at `CurrentTime` (ICCCM 2.1). The clear gives the selection up at
//! that same timestamp, which the server ignores once a later owner holds
//! it ("If the specified time is earlier than the current last-change time
//! of the specified selection … this request has no effect", X11 protocol,
//! `SetSelectionOwner`). So a clear never wipes a later copy by another
//! program, even one that arrives between kyubi's check and its request.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use x11rb::connection::{Connection as _, RequestConnection as _};
use x11rb::errors::ConnectionError;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, PropMode,
    SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent, Timestamp, Window,
    WindowClass,
};
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

use super::{HINT, HINT_VALUE, Release, Secret, os};
use crate::secret_clipboard::ClipboardError;

/// The atoms the copy uses.
#[derive(Clone, Copy)]
struct Atoms {
    clipboard: Atom,
    targets: Atom,
    timestamp: Atom,
    utf8_string: Atom,
    text_plain_utf8: Atom,
    hint: Atom,
}

impl Atoms {
    fn intern(conn: &RustConnection) -> Result<Self, ClipboardError> {
        let names: [&[u8]; 6] = [
            b"CLIPBOARD",
            b"TARGETS",
            b"TIMESTAMP",
            b"UTF8_STRING",
            b"text/plain;charset=utf-8",
            HINT.as_bytes(),
        ];
        // All six requests go out before the first reply is awaited.
        let cookies = names.map(|name| conn.intern_atom(false, name));
        let mut atoms = [0; 6];
        for (atom, cookie) in atoms.iter_mut().zip(cookies) {
            *atom = cookie.map_err(os)?.reply().map_err(os)?.atom;
        }
        let [
            clipboard,
            targets,
            timestamp,
            utf8_string,
            text_plain_utf8,
            hint,
        ] = atoms;
        Ok(Self {
            clipboard,
            targets,
            timestamp,
            utf8_string,
            text_plain_utf8,
            hint,
        })
    }
}

/// Owns `CLIPBOARD` on the X11 display `display` with `secret`, and serves
/// it on a thread.
pub(super) fn copy(display: &str, secret: Secret) -> Result<Release, ClipboardError> {
    let (conn, screen) = RustConnection::connect(Some(display)).map_err(os)?;
    let root = conn
        .setup()
        .roots
        .get(screen)
        .ok_or(ClipboardError::Os)?
        .root;
    let window = conn.generate_id().map_err(os)?;
    conn.create_window(
        x11rb::COPY_DEPTH_FROM_PARENT,
        window,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_ONLY,
        x11rb::COPY_FROM_PARENT,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )
    .map_err(os)?
    // Checked, so that a refused window is an error here rather than a
    // `PropertyNotify` that never comes in `server_time`.
    .check()
    .map_err(os)?;
    let atoms = Atoms::intern(&conn)?;
    let time = server_time(&conn, window)?;
    conn.set_selection_owner(window, atoms.clipboard, time)
        .map_err(os)?;
    let owner = conn
        .get_selection_owner(atoms.clipboard)
        .map_err(os)?
        .reply()
        .map_err(os)?
        .owner;
    if owner != window {
        return Err(ClipboardError::Os);
    }

    let conn = Arc::new(conn);
    let owned = Arc::new(AtomicBool::new(true));
    let selection = Selection {
        conn: Arc::clone(&conn),
        window,
        time,
        atoms,
        secret,
        owned: Arc::clone(&owned),
    };
    std::thread::Builder::new()
        .name("secret-clipboard-x11".to_owned())
        .spawn(move || selection.serve())
        .map_err(os)?;

    Ok(Box::new(move || {
        if !owned.load(Ordering::SeqCst) {
            return Ok(false);
        }
        // Ignored by the server if a later owner holds the selection (see
        // the module documentation). The owner read afterwards says which.
        conn.set_selection_owner(x11rb::NONE, atoms.clipboard, time)
            .map_err(os)?;
        let owner = conn
            .get_selection_owner(atoms.clipboard)
            .map_err(os)?
            .reply()
            .map_err(os)?
            .owner;
        Ok(owner == x11rb::NONE)
    }))
}

/// A server timestamp: the time of the `PropertyNotify` that appending
/// nothing to one of `window`'s properties produces (ICCCM 2.1).
fn server_time(conn: &RustConnection, window: Window) -> Result<Timestamp, ClipboardError> {
    conn.change_property8(
        PropMode::APPEND,
        window,
        AtomEnum::WM_NAME,
        AtomEnum::STRING,
        &[],
    )
    .map_err(os)?
    .check()
    .map_err(os)?;
    loop {
        if let Event::PropertyNotify(notify) = conn.wait_for_event().map_err(os)?
            && notify.window == window
        {
            return Ok(notify.time);
        }
    }
}

/// What the serving thread holds.
struct Selection {
    conn: Arc<RustConnection>,
    window: Window,
    time: Timestamp,
    atoms: Atoms,
    secret: Secret,
    /// Whether the window still owns the selection, as far as this thread
    /// has seen.
    owned: Arc<AtomicBool>,
}

impl Selection {
    /// Answers requests until the selection is taken or cleared, or the
    /// connection fails; then gives the selection up (a no-op once another
    /// owner holds it), destroys the window, and drops the secret.
    fn serve(self) {
        while let Ok(event) = self.conn.wait_for_event() {
            match event {
                Event::SelectionRequest(request)
                    if request.owner == self.window
                        && request.selection == self.atoms.clipboard =>
                {
                    if self.answer(&request).is_err() {
                        break;
                    }
                }
                Event::SelectionClear(clear)
                    if clear.owner == self.window && clear.selection == self.atoms.clipboard =>
                {
                    break;
                }
                _ => {}
            }
        }
        self.owned.store(false, Ordering::SeqCst);
        let _released = self
            .conn
            .set_selection_owner(x11rb::NONE, self.atoms.clipboard, self.time);
        let _destroyed = self.conn.destroy_window(self.window);
        let _flushed = self.conn.flush();
    }

    /// Writes the requested target to the requestor's property and tells it
    /// so, or refuses a target the copy does not offer (EX-5: the reply is
    /// the wire format of the selection protocol).
    fn answer(&self, request: &SelectionRequestEvent) -> Result<(), ConnectionError> {
        let atoms = &self.atoms;
        let target = request.target;
        // A requestor of before ICCCM names no property; the target is used.
        let property = if request.property == x11rb::NONE {
            target
        } else {
            request.property
        };
        let requestor = request.requestor;
        let stored = if target == atoms.targets {
            let offered = [
                atoms.targets,
                atoms.timestamp,
                atoms.utf8_string,
                atoms.text_plain_utf8,
                atoms.hint,
            ];
            self.conn.change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                AtomEnum::ATOM,
                &offered,
            )?;
            true
        } else if target == atoms.timestamp {
            self.conn.change_property32(
                PropMode::REPLACE,
                requestor,
                property,
                AtomEnum::INTEGER,
                &[self.time],
            )?;
            true
        } else if target == atoms.hint {
            self.conn.change_property8(
                PropMode::REPLACE,
                requestor,
                property,
                target,
                HINT_VALUE,
            )?;
            true
        } else if (target == atoms.utf8_string || target == atoms.text_plain_utf8)
            // One request carries it whole; a secret too long for that is
            // refused rather than sent in INCR parts.
            && self.secret.bytes().len() + 32 <= self.conn.maximum_request_bytes()
        {
            self.conn.change_property8(
                PropMode::REPLACE,
                requestor,
                property,
                target,
                self.secret.bytes(),
            )?;
            true
        } else {
            false
        };
        let notify = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor,
            selection: request.selection,
            target,
            property: if stored { property } else { x11rb::NONE },
        };
        self.conn
            .send_event(false, requestor, EventMask::NO_EVENT, notify)?;
        self.conn.flush()
    }
}
