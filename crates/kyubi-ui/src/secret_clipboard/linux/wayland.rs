// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The secret copy on Wayland, through a data-control protocol on a
//! connection of its own: `ext-data-control-v1` (wayland-protocols,
//! staging), else `wlr-data-control-unstable-v1`.
//!
//! The core protocol's `wl_data_device.set_selection` needs the serial of
//! an input event on one of the client's focused surfaces, and GPUI keeps
//! its connection, surfaces and serials to itself (`gpui_platform_linux` 0.3.0,
//! `src/linux/wayland/clipboard.rs`, read 2026-12-13). A data-control client
//! needs neither a surface nor a serial. wlroots compositors (sway and
//! others) and KDE's compositor offer one of the two protocols; GNOME's Mutter
//! offers neither (read from the compositors' protocol lists, not tested),
//! so there the copy is refused with [`ClipboardError::Unsupported`].
//!
//! A thread answers each `send` until the source is `cancelled` (another
//! copy took the selection). A clear first waits until that thread has
//! dispatched every event the compositor sent before it (a `sync`), so a
//! `cancelled` already sent is seen; then, if the source was not
//! cancelled, it destroys the source. It does not set the selection to
//! null, which would also wipe a copy made between the check and the
//! request. That destroying the selection's source empties the selection
//! is what wlroots and KDE's compositor do, not what the protocol text says (the
//! read-back test checks it on sway). A copy made by another program in the
//! moment between the `sync` and the destroy is not wiped either, but the
//! clear then says it cleared (inferred, not tested).

use std::fs::File;
use std::io::Write as _;
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_callback, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};

use super::{HINT, HINT_VALUE, Release, Secret, os};
use crate::secret_clipboard::ClipboardError;

/// The text types offered, as GPUI offers a copied text
/// (`TEXT_MIME_TYPES` in `gpui_platform_linux`'s `wayland/clipboard.rs`).
const TEXT_TYPES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

/// How long a clear waits for the serving thread to catch up.
const SYNC_TIMEOUT: Duration = Duration::from_secs(2);

/// What the serving thread holds.
struct State {
    secret: Secret,
    /// Whether the source may still be the selection: cleared on
    /// `cancelled` or when the data device is finished.
    owned: Arc<AtomicBool>,
    /// Set by a clear, which then wakes the thread with a `sync`.
    stop: Arc<AtomicBool>,
    running: bool,
}

impl State {
    /// Writes the data of `mime_type` to a reader's pipe, then closes it. A
    /// type the source did not offer gets nothing (EX-5: which bytes answer
    /// which type is the wire format). A reader that went away is not an
    /// error of the copy.
    fn send(&self, mime_type: &str, fd: OwnedFd) {
        let data = if mime_type == HINT {
            HINT_VALUE
        } else if TEXT_TYPES.contains(&mime_type) {
            self.secret.bytes()
        } else {
            &[]
        };
        let _written = File::from(fd).write_all(data);
    }

    fn lost(&mut self) {
        self.owned.store(false, Ordering::SeqCst);
        self.running = false;
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _state: &mut Self,
        _registry: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

/// A `sync`'s callback, done once the thread has dispatched every event
/// sent before it: it tells the clear waiting on the other end, and ends
/// the thread if the clear has stopped it.
impl Dispatch<wl_callback::WlCallback, mpsc::Sender<()>> for State {
    fn event(
        state: &mut Self,
        _callback: &wl_callback::WlCallback,
        _event: wl_callback::Event,
        done: &mpsc::Sender<()>,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
        // A clear that gave up waiting has dropped its receiver.
        let _told = done.send(());
        if state.stop.load(Ordering::SeqCst) {
            state.running = false;
        }
    }
}

delegate_noop!(State: ignore wl_seat::WlSeat);

/// One data-control protocol's objects and their events; the two protocols
/// have the same requests and events under different names.
macro_rules! data_control {
    (
        $module:ident,
        $($protocol:ident)::+,
        $manager_mod:ident :: $Manager:ident,
        $device_mod:ident :: $Device:ident,
        $source_mod:ident :: $Source:ident,
        $offer_mod:ident :: $Offer:ident
    ) => {
        mod $module {
            use wayland_client::globals::GlobalList;
            use wayland_client::protocol::wl_seat::WlSeat;
            use wayland_client::{
                Connection, Dispatch, QueueHandle, delegate_noop, event_created_child,
            };
            use $($protocol)::+::{
                $device_mod::{self, $Device},
                $manager_mod::$Manager,
                $offer_mod::$Offer,
                $source_mod::{self, $Source},
            };

            use super::{HINT, State, TEXT_TYPES};

            impl Dispatch<$Source, ()> for State {
                fn event(
                    state: &mut Self,
                    source: &$Source,
                    event: $source_mod::Event,
                    _data: &(),
                    _conn: &Connection,
                    _qh: &QueueHandle<Self>,
                ) {
                    match event {
                        $source_mod::Event::Send { mime_type, fd } => {
                            state.send(&mime_type, fd);
                        }
                        $source_mod::Event::Cancelled => {
                            source.destroy();
                            state.lost();
                        }
                        _ => {}
                    }
                }
            }

            impl Dispatch<$Device, ()> for State {
                fn event(
                    state: &mut Self,
                    _device: &$Device,
                    event: $device_mod::Event,
                    _data: &(),
                    _conn: &Connection,
                    _qh: &QueueHandle<Self>,
                ) {
                    match event {
                        // The offers of the current selections, kyubi's own
                        // among them: nothing is read from them.
                        $device_mod::Event::Selection { id: Some(offer) }
                        | $device_mod::Event::PrimarySelection { id: Some(offer) } => {
                            offer.destroy();
                        }
                        $device_mod::Event::Finished => state.lost(),
                        _ => {}
                    }
                }

                event_created_child!(State, $Device, [
                    $device_mod::EVT_DATA_OFFER_OPCODE => ($Offer, ()),
                ]);
            }

            delegate_noop!(State: ignore $Offer);
            delegate_noop!(State: $Manager);

            /// Offers the text and the marker as the selection of `seat`,
            /// if the compositor has this protocol; returns how to destroy
            /// the source.
            pub(super) fn set(
                globals: &GlobalList,
                qh: &QueueHandle<State>,
                seat: &WlSeat,
            ) -> Option<Box<dyn FnOnce() + Send>> {
                let manager: $Manager = globals.bind(qh, 1..=1, ()).ok()?;
                let device = manager.get_data_device(seat, qh, ());
                let source = manager.create_data_source(qh, ());
                for mime_type in TEXT_TYPES.into_iter().chain([HINT]) {
                    source.offer(mime_type.to_owned());
                }
                device.set_selection(Some(&source));
                Some(Box::new(move || source.destroy()))
            }
        }
    };
}

data_control!(
    ext,
    wayland_protocols::ext::data_control::v1::client,
    ext_data_control_manager_v1::ExtDataControlManagerV1,
    ext_data_control_device_v1::ExtDataControlDeviceV1,
    ext_data_control_source_v1::ExtDataControlSourceV1,
    ext_data_control_offer_v1::ExtDataControlOfferV1
);

data_control!(
    wlr,
    wayland_protocols_wlr::data_control::v1::client,
    zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
    zwlr_data_control_device_v1::ZwlrDataControlDeviceV1,
    zwlr_data_control_source_v1::ZwlrDataControlSourceV1,
    zwlr_data_control_offer_v1::ZwlrDataControlOfferV1
);

/// Sets `secret` as the selection of the first seat of the compositor at
/// `socket`, and serves it on a thread.
pub(super) fn copy(socket: &Path, secret: Secret) -> Result<Release, ClipboardError> {
    let conn = Connection::from_socket(UnixStream::connect(socket).map_err(os)?).map_err(os)?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(os)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).map_err(os)?;
    let destroy = set(&globals, &qh, &seat).ok_or(ClipboardError::Unsupported)?;

    let owned = Arc::new(AtomicBool::new(true));
    let stop = Arc::new(AtomicBool::new(false));
    let mut state = State {
        secret,
        owned: Arc::clone(&owned),
        stop: Arc::clone(&stop),
        running: true,
    };
    // A protocol error, or a source cancelled at once, fails the copy here.
    queue.roundtrip(&mut state).map_err(os)?;
    if !state.running {
        return Err(ClipboardError::Os);
    }
    std::thread::Builder::new()
        .name("secret-clipboard-wayland".to_owned())
        .spawn(move || {
            while state.running {
                if queue.blocking_dispatch(&mut state).is_err() {
                    state.lost();
                }
            }
        })
        .map_err(os)?;

    Ok(Box::new(move || {
        if !owned.load(Ordering::SeqCst) {
            return Ok(false);
        }
        let (done, caught_up) = mpsc::channel();
        let _sync = conn.display().sync(&qh, done);
        conn.flush().map_err(os)?;
        // A thread that ended meanwhile never answers; `owned` then says
        // why.
        let synced = caught_up.recv_timeout(SYNC_TIMEOUT);
        if !owned.load(Ordering::SeqCst) {
            return Ok(false);
        }
        synced.map_err(os)?;
        destroy();
        stop.store(true, Ordering::SeqCst);
        // Wakes the thread, which then sees `stop` and ends.
        let (wake, _unheard) = mpsc::channel();
        let _wake = conn.display().sync(&qh, wake);
        conn.flush().map_err(os)?;
        Ok(true)
    }))
}

/// The newer protocol where the compositor has it, else the wlroots one.
fn set(
    globals: &GlobalList,
    qh: &QueueHandle<State>,
    seat: &wl_seat::WlSeat,
) -> Option<Box<dyn FnOnce() + Send>> {
    ext::set(globals, qh, seat).or_else(|| wlr::set(globals, qh, seat))
}
