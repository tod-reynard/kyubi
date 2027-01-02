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
//!
//! [`html`] reads through the same protocols: a device tells of the current
//! selection as soon as it is made, with its types, and the HTML comes over
//! a socket whose reads end when they are told to.

use std::fs::File;
use std::io::{Read as _, Write};
use std::os::fd::OwnedFd;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use wayland_client::globals::{GlobalList, GlobalListContents, registry_queue_init};
use wayland_client::protocol::{wl_callback, wl_registry, wl_seat};
use wayland_client::{Connection, Dispatch, QueueHandle, delegate_noop};

use super::{HTML, Offered, Release, os};
use crate::secret_clipboard::{ClipboardError, HTML_MOST};

/// The text types offered, as GPUI offers a copied text
/// (`TEXT_MIME_TYPES` in `gpui_platform_linux`'s `wayland/clipboard.rs`).
const TEXT_TYPES: [&str; 3] = ["text/plain;charset=utf-8", "UTF8_STRING", "text/plain"];

/// How long a clear waits for the serving thread to catch up.
const SYNC_TIMEOUT: Duration = Duration::from_secs(2);

/// How long a reader that takes nothing is waited for.
const STALLED: Duration = Duration::from_secs(5);

/// What the serving thread holds.
struct State {
    offered: Arc<Offered>,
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
    /// error of the copy. Each is served on a thread of its own, so that one
    /// that asks and does not read keeps nobody else waiting.
    fn send(&self, mime_type: &str, fd: OwnedFd) {
        let beside = mime_type == self.offered.kind;
        if !beside && !TEXT_TYPES.contains(&mime_type) {
            return;
        }
        let offered = Arc::clone(&self.offered);
        let serve = move || {
            let data = if beside {
                offered.beside()
            } else {
                offered.text()
            };
            let _written = write_whole(&mut File::from(fd), data);
        };
        let thread = std::thread::Builder::new().name("own-clipboard-reader".to_owned());
        let _serving = thread.spawn(serve);
    }

    fn lost(&mut self) {
        self.owned.store(false, Ordering::SeqCst);
        self.running = false;
    }
}

/// Writes all of `data` to a reader's pipe. The reader made the pipe and may
/// have made both its ends non-blocking: a full one is tried again until the
/// reader has taken nothing for [`STALLED`].
fn write_whole(pipe: &mut impl Write, mut data: &[u8]) -> std::io::Result<()> {
    let mut until = Instant::now() + STALLED;
    while !data.is_empty() {
        match pipe.write(data) {
            Ok(0) => return Err(std::io::ErrorKind::WriteZero.into()),
            Ok(n) => {
                data = data.get(n..).unwrap_or_default();
                until = Instant::now() + STALLED;
            }
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < until => {
                std::thread::park_timeout(Duration::from_millis(2));
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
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
                Connection, Dispatch, Proxy as _, QueueHandle, delegate_noop, event_created_child,
            };
            use $($protocol)::+::{
                $device_mod::{self, $Device},
                $manager_mod::$Manager,
                $offer_mod::{self, $Offer},
                $source_mod::{self, $Source},
            };

            use super::{Arc, AtomicBool, HTML, Ordering, Reader, State, TEXT_TYPES};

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

            impl Dispatch<$Offer, Arc<AtomicBool>> for Reader {
                fn event(
                    _reader: &mut Self,
                    _offer: &$Offer,
                    event: $offer_mod::Event,
                    has_html: &Arc<AtomicBool>,
                    _conn: &Connection,
                    _qh: &QueueHandle<Self>,
                ) {
                    if let $offer_mod::Event::Offer { mime_type } = event
                        && mime_type == HTML
                    {
                        has_html.store(true, Ordering::SeqCst);
                    }
                }
            }

            impl Dispatch<$Device, ()> for Reader {
                fn event(
                    reader: &mut Self,
                    _device: &$Device,
                    event: $device_mod::Event,
                    _data: &(),
                    _conn: &Connection,
                    _qh: &QueueHandle<Self>,
                ) {
                    if let $device_mod::Event::Selection { id } = event {
                        let has_html = |offer: &$Offer| {
                            offer
                                .data::<Arc<AtomicBool>>()
                                .is_some_and(|has| has.load(Ordering::SeqCst))
                        };
                        reader.ask = id.filter(has_html).map(|offer| {
                            Box::new(move |fd: std::os::fd::BorrowedFd<'_>| {
                                offer.receive(HTML.to_owned(), fd);
                            }) as super::Ask
                        });
                    }
                }

                event_created_child!(Reader, $Device, [
                    $device_mod::EVT_DATA_OFFER_OPCODE => ($Offer, Arc::new(AtomicBool::new(false))),
                ]);
            }

            delegate_noop!(Reader: $Manager);

            /// Asks for what the selection of `seat` is; whether the
            /// compositor has this protocol.
            pub(super) fn watch(
                globals: &GlobalList,
                qh: &QueueHandle<Reader>,
                seat: &WlSeat,
            ) -> bool {
                let manager: Result<$Manager, _> = globals.bind(qh, 1..=1, ());
                manager.is_ok_and(|manager| {
                    let _device = manager.get_data_device(seat, qh, ());
                    true
                })
            }

            /// Offers the text and `beside` as the selection of `seat`,
            /// if the compositor has this protocol; returns how to destroy
            /// the source.
            pub(super) fn set(
                globals: &GlobalList,
                qh: &QueueHandle<State>,
                seat: &WlSeat,
                beside: &'static str,
            ) -> Option<Box<dyn FnOnce() + Send>> {
                let manager: $Manager = globals.bind(qh, 1..=1, ()).ok()?;
                let device = manager.get_data_device(seat, qh, ());
                let source = manager.create_data_source(qh, ());
                for mime_type in TEXT_TYPES.into_iter().chain([beside]) {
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

/// Sets `offered` as the selection of the first seat of the compositor at
/// `socket`, and serves it on a thread.
pub(super) fn copy(socket: &Path, offered: Offered) -> Result<Release, ClipboardError> {
    let conn = Connection::from_socket(UnixStream::connect(socket).map_err(os)?).map_err(os)?;
    let (globals, mut queue) = registry_queue_init::<State>(&conn).map_err(os)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).map_err(os)?;
    let destroy = set(&globals, &qh, &seat, offered.kind).ok_or(ClipboardError::Unsupported)?;

    let owned = Arc::new(AtomicBool::new(true));
    let stop = Arc::new(AtomicBool::new(false));
    let mut state = State {
        offered: Arc::new(offered),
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
        .name("own-clipboard-wayland".to_owned())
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
    beside: &'static str,
) -> Option<Box<dyn FnOnce() + Send>> {
    ext::set(globals, qh, seat, beside).or_else(|| wlr::set(globals, qh, seat, beside))
}

/// Asks the selection's owner to write its HTML.
type Ask = Box<dyn Fn(std::os::fd::BorrowedFd<'_>)>;

/// What a read learns of the selection.
#[derive(Default)]
struct Reader {
    /// How to ask for its HTML, if it has any.
    ask: Option<Ask>,
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for Reader {
    fn event(
        _reader: &mut Self,
        _registry: &wl_registry::WlRegistry,
        _event: wl_registry::Event,
        _data: &GlobalListContents,
        _conn: &Connection,
        _qh: &QueueHandle<Self>,
    ) {
    }
}

delegate_noop!(Reader: ignore wl_seat::WlSeat);

/// The HTML the selection's owner writes before `until`. Nothing where it
/// has none, is too slow, or writes more than is ever read.
pub(super) fn html(socket: &Path, until: Instant) -> Result<Option<Vec<u8>>, ClipboardError> {
    let conn = Connection::from_socket(UnixStream::connect(socket).map_err(os)?).map_err(os)?;
    let (globals, mut queue) = registry_queue_init::<Reader>(&conn).map_err(os)?;
    let qh = queue.handle();
    let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=1, ()).map_err(os)?;
    if !ext::watch(&globals, &qh, &seat) && !wlr::watch(&globals, &qh, &seat) {
        return Err(ClipboardError::Unsupported);
    }
    let mut reader = Reader::default();
    queue.roundtrip(&mut reader).map_err(os)?;
    let Some(ask) = reader.ask else {
        return Ok(None);
    };
    // A socket and not a pipe, since its reads can be given a time.
    let (mut ours, theirs) = UnixStream::pair().map_err(os)?;
    ask(std::os::fd::AsFd::as_fd(&theirs));
    conn.flush().map_err(os)?;
    drop(theirs);
    let mut all = Vec::new();
    let mut part = [0; 16 * 1024];
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() || all.len() > HTML_MOST {
            return Ok(None);
        }
        ours.set_read_timeout(Some(left)).map_err(os)?;
        match ours.read(&mut part) {
            Ok(0) => return Ok(Some(all)),
            Ok(n) => all.extend(part.iter().take(n)),
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_slow) => return Ok(None),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;
    use std::os::unix::net::UnixStream;

    use super::write_whole;

    /// A reader whose pipe is non-blocking at both ends gets a long text
    /// whole, though it fills the pipe many times.
    #[test]
    fn a_full_pipe_is_waited_for() {
        let (mut ours, mut theirs) = UnixStream::pair().expect("a pair");
        ours.set_nonblocking(true).expect("non-blocking");
        let text = "formatted ".repeat(200_000);
        let sent = text.clone();
        let serving = std::thread::spawn(move || write_whole(&mut ours, sent.as_bytes()));
        let mut read = String::new();
        theirs.read_to_string(&mut read).expect("read");
        assert!(read == text, "{} of {} bytes", read.len(), text.len());
        serving.join().expect("ends").expect("written");
    }

    #[test]
    fn a_reader_that_left_ends_it() {
        let (mut ours, theirs) = UnixStream::pair().expect("a pair");
        drop(theirs);
        assert!(write_whole(&mut ours, b"text").is_err());
    }
}
