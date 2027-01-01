// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Connections to the user's message bus that another process opens, since
//! kyubi's own memory is closed to the user's other programs (D990).
//!
//! The desktop portal, which has the file dialogs and the system's dark mode,
//! opens `/proc/<pid>/root` of the process that calls it, which nobody may do
//! to a process whose memory is closed, and then refuses the call. `KeePassXC`
//! as the keyring reads `/proc/<pid>/exe`, to name the program that asks. The
//! process they look at is the one that connected the socket to the bus,
//! whoever uses the socket later. So kyubi starts itself a second time as the
//! caller, which holds no secret and whose memory stays open. The caller
//! connects to the bus, hands the socket over and closes its own copy: what
//! kyubi says never passes through it. It stays for as long as kyubi runs,
//! since the portal looks at it whenever it meets the connection anew, and
//! ends with it. If it is gone, or there was no bus to connect to, the next
//! call has a new one started.

use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::net::Shutdown;
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::linux::net::SocketAddrExt as _;
use std::os::unix::ffi::OsStrExt as _;
use std::os::unix::net::{SocketAddr, UnixStream};
use std::pin::pin;
use std::process::{Command, ExitCode, Stdio};
use std::sync::{Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use futures_util::future::{Either, select};
use rustix::net::{
    RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, recv, recvmsg, sendmsg,
};
use tokio::sync::oneshot;
use zbus::address::transport::{Transport, UnixSocket};

use crate::start_again;

/// The only argument of a kyubi that is the caller.
pub(crate) const FLAG: &str = "--bus-caller";

/// How long kyubi waits for the caller, and for the bus after that. Both
/// answer within milliseconds.
const PATIENCE: Duration = Duration::from_secs(2);

/// What the caller says beside the socket.
const CONNECTED: u8 = b'c';

/// What the caller does: its standard input is a socket whose other end kyubi
/// has. It ends when kyubi is gone, however it went, also while it still
/// waits for the bus.
pub(crate) fn serve() -> ExitCode {
    let Ok(kyubi) = io::stdin().as_fd().try_clone_to_owned() else {
        return ExitCode::FAILURE;
    };
    let mut kyubi = UnixStream::from(kyubi);
    let Ok(to) = kyubi.try_clone() else {
        return ExitCode::FAILURE;
    };
    let connecting = thread::Builder::new()
        .name("bus".to_owned())
        .spawn(move || {
            // The caller's own copy is closed right after.
            if connect().and_then(|bus| hand_over(&to, &bus)).is_err() {
                // Ends the wait below, and kyubi's.
                let _ended = to.shutdown(Shutdown::Both);
            }
        });
    if connecting.is_err() {
        return ExitCode::FAILURE;
    }
    let _gone = io::copy(&mut kyubi, &mut io::sink());
    ExitCode::SUCCESS
}

/// A socket connected to the user's message bus, at the address where zbus
/// would look for it.
fn connect() -> io::Result<UnixStream> {
    let address = zbus::Address::session().map_err(io::Error::other)?;
    let Transport::Unix(unix) = address.transport() else {
        return Err(io::ErrorKind::Unsupported.into());
    };
    match unix.path() {
        UnixSocket::File(path) => UnixStream::connect(path),
        UnixSocket::Abstract(name) => SocketAddr::from_abstract_name(name.as_bytes())
            .and_then(|name| UnixStream::connect_addr(&name)),
        _ => Err(io::ErrorKind::Unsupported.into()),
    }
}

/// Sends `socket` over `to`.
fn hand_over(to: &UnixStream, socket: &UnixStream) -> io::Result<()> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut beside = SendAncillaryBuffer::new(&mut space);
    let sockets = [socket.as_fd()];
    if !beside.push(SendAncillaryMessage::ScmRights(&sockets)) {
        return Err(io::ErrorKind::OutOfMemory.into());
    }
    let _one = sendmsg(
        to,
        &[IoSlice::new(&[CONNECTED])],
        &mut beside,
        SendFlags::NOSIGNAL,
    )?;
    Ok(())
}

/// Takes the socket that [`hand_over`] sent.
fn take_over(from: &UnixStream) -> io::Result<UnixStream> {
    let mut space = [MaybeUninit::uninit(); rustix::cmsg_space!(ScmRights(1))];
    let mut beside = RecvAncillaryBuffer::new(&mut space);
    let mut word = [0];
    let _length = recvmsg(
        from,
        &mut [IoSliceMut::new(&mut word)],
        &mut beside,
        RecvFlags::CMSG_CLOEXEC,
    )?;
    beside
        .drain()
        .filter_map(|message| match message {
            RecvAncillaryMessage::ScmRights(sockets) => Some(sockets),
            _ => None,
        })
        .flatten()
        .next()
        .map(UnixStream::from)
        .ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
}

/// Starts `caller` and takes its socket. The caller ends once the stream
/// beside it is closed.
fn ask(caller: &mut Command) -> io::Result<(UnixStream, UnixStream)> {
    let (ours, theirs) = UnixStream::pair()?;
    let _ = caller
        .stdin(OwnedFd::from(theirs))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let mut child = {
        let _alone = kyubi_platform::starting();
        caller.spawn()?
    };
    // The command keeps its copy of their end until it is dropped or used
    // again; without this a caller that failed would not be noticed.
    caller.stdin(Stdio::null());
    // Takes note of its end, which may be long after. Without the thread the
    // system lists the ended caller until kyubi ends, and that is all.
    let _waits = thread::Builder::new()
        .name("bus-caller".to_owned())
        .stack_size(64 * 1024)
        .spawn(move || child.wait());
    ours.set_read_timeout(Some(PATIENCE))?;
    let bus = take_over(&ours)?;
    Ok((bus, ours))
}

/// The connection kyubi has, and the caller that opened it.
struct Held {
    connection: zbus::Connection,
    /// Its end is what the caller lives by.
    caller: UnixStream,
}

impl Held {
    /// Whether the caller is still there for others to look at.
    fn stands(&self) -> bool {
        let mut nothing = [0];
        let heard = recv(
            &self.caller,
            &mut nothing,
            RecvFlags::PEEK | RecvFlags::DONTWAIT,
        );
        // The caller says nothing more, so an answer is its end.
        matches!(heard, Err(rustix::io::Errno::AGAIN))
    }
}

/// One connection for the whole program, as ashpd keeps one itself.
static HELD: Mutex<Option<Held>> = Mutex::new(None);

/// The connection in `held`, or a new one that `caller` opens where there is
/// none or its caller has ended. Blocks.
fn connection(
    held: &Mutex<Option<Held>>,
    caller: impl FnOnce() -> io::Result<Command>,
) -> zbus::Result<zbus::Connection> {
    let mut held = held.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(standing) = held.as_ref().filter(|held| held.stands()) {
        return Ok(standing.connection.clone());
    }
    let failed = |e: io::Error| zbus::Error::InputOutput(e.into());
    let (bus, caller) = ask(&mut caller().map_err(failed)?).map_err(failed)?;
    // Not on tokio, as GPUI, which shares the connection (B814).
    let greeting = pin!(zbus::connection::Builder::async_io_unix_stream(bus).build());
    let late = pin!(async_io::Timer::after(PATIENCE));
    let connection = match async_io::block_on(select(greeting, late)) {
        Either::Left((greeted, _)) => greeted?,
        Either::Right(_) => return Err(failed(io::ErrorKind::TimedOut.into())),
    };
    *held = Some(Held {
        connection: connection.clone(),
        caller,
    });
    Ok(connection)
}

/// This program again, as the caller.
fn myself() -> io::Result<Command> {
    let mut caller = Command::new(start_again::program(std::env::current_exe()?));
    caller.arg(FLAG);
    Ok(caller)
}

/// [`connection`] for the portal's calls, which must not block the thread
/// they are made on: what may take a while is on a thread of its own.
fn for_the_portal() -> ashpd::Connecting {
    Box::pin(async {
        let (answer, answered) = oneshot::channel();
        thread::Builder::new()
            .name("bus".to_owned())
            .spawn(move || {
                let _asked = answer.send(connection(&HELD, myself));
            })
            .map_err(|e| zbus::Error::InputOutput(e.into()))?;
        answered
            .await
            .unwrap_or_else(|_gone| Err(zbus::Error::InvalidReply))
    })
}

/// [`connection`] for the keyring. Where it fails, the keyring is asked over
/// kyubi's own connection: the keys matter more than the name that `KeePassXC`
/// shows beside its question.
fn for_the_keyring() -> Option<zbus::blocking::Connection> {
    // Outside whatever runtime the calling thread is in.
    thread::Builder::new()
        .name("bus".to_owned())
        .spawn(|| connection(&HELD, myself))
        .ok()?
        .join()
        .ok()?
        .ok()
        .map(Into::into)
}

/// Has every call of the portal, GPUI's too, and the keyring go over
/// connections that the caller opens. To be called before either is asked.
pub(crate) fn use_it() {
    let first = ashpd::set_connector(for_the_portal)
        && kyubi_matrix::storage::secrets::reach_keyring_over(for_the_keyring);
    debug_assert!(first, "called once");
}

#[cfg(test)]
mod tests {
    use std::io::{Read as _, Write as _};
    use std::os::unix::net::UnixListener;
    use std::path::{Path, PathBuf};
    use std::sync::mpsc;

    use super::*;

    /// This test program again, as the caller, with a bus at `address`.
    fn caller(address: &str) -> Command {
        let mut caller = Command::new(std::env::current_exe().expect("this test's file"));
        caller
            .args(["--exact", "bus_caller::tests::as_the_caller", "--ignored"])
            .env("DBUS_SESSION_BUS_ADDRESS", address);
        caller
    }

    #[test]
    #[ignore = "what the process does that the tests beside it start"]
    fn as_the_caller() {
        assert_eq!(serve(), ExitCode::SUCCESS);
    }

    /// Which process connected the other end.
    fn connected(seen: &UnixStream) -> rustix::process::Pid {
        rustix::net::sockopt::socket_peercred(seen)
            .expect("who connected")
            .pid
    }

    /// The bus sees the caller at the other end, which is there for as long
    /// as kyubi is, while kyubi alone has the socket.
    fn hands_its_socket_over(listener: &UnixListener, address: &str) {
        let (mut bus, held) = ask(&mut caller(address)).expect("a socket");
        let (mut seen, _) = listener.accept().expect("a connection");
        let pid = connected(&seen);
        assert_ne!(pid, rustix::process::getpid());
        let entry = format!("/proc/{}/root", pid.as_raw_nonzero());
        assert!(Path::new(&entry).exists(), "the caller is still there");

        bus.write_all(b"hello").expect("sent");
        let mut heard = [0; 5];
        seen.read_exact(&mut heard).expect("heard");
        assert_eq!(&heard, b"hello");
        drop(bus);
        assert_eq!(seen.read(&mut heard).expect("closed"), 0, "no other copy");

        // It ends with the process that has the other end.
        held.set_read_timeout(None).expect("a socket");
        held.shutdown(Shutdown::Write).expect("gone");
        assert_eq!((&held).read(&mut heard).expect("ended"), 0);
    }

    /// A folder for a bus, and the bus's address in it.
    fn place(name: &str) -> (PathBuf, PathBuf, String) {
        let dir = std::env::temp_dir().join(format!("kyubi-{name}-{}", std::process::id()));
        std::fs::create_dir(&dir).expect("a folder");
        let path = dir.join("bus");
        let address = format!(
            "unix:path={},guid=00112233445566778899aabbccddeeff",
            path.display()
        );
        (dir, path, address)
    }

    #[test]
    fn the_bus_sees_the_caller_and_kyubi_has_the_socket() {
        let (dir, path, address) = place("caller");
        let listener = UnixListener::bind(&path).expect("bound");
        hands_its_socket_over(&listener, &address);
        std::fs::remove_dir_all(&dir).expect("removed");
    }

    #[test]
    fn a_bus_without_a_file_is_found_too() {
        let name = format!("kyubi-caller-{}", std::process::id());
        let at = SocketAddr::from_abstract_name(&name).expect("a name");
        let listener = UnixListener::bind_addr(&at).expect("bound");
        hands_its_socket_over(&listener, &format!("unix:abstract={name}"));
    }

    /// What a bus does for a client at its start: it greets it by name.
    struct Greeter(&'static str);

    #[zbus::interface(name = "org.freedesktop.DBus")]
    impl Greeter {
        #[zbus(name = "Hello")]
        fn hello(&self) -> &'static str {
            self.0
        }
    }

    /// A bus at `path` that greets, and tells which process each connection
    /// comes from.
    fn bus(path: &Path) -> mpsc::Receiver<rustix::process::Pid> {
        let listener = UnixListener::bind(path).expect("bound");
        let (tell, told) = mpsc::channel();
        thread::spawn(move || {
            let mut kept = Vec::new();
            while let Ok((client, _)) = listener.accept() {
                let pid = connected(&client);
                let served = zbus::connection::Builder::async_io_unix_stream(client)
                    .server(zbus::Guid::generate())
                    .expect("an id")
                    .p2p()
                    .serve_at("/org/freedesktop/DBus", Greeter(":1.1"))
                    .expect("served")
                    .build();
                kept.push(async_io::block_on(served).expect("greeted"));
                if tell.send(pid).is_err() {
                    break;
                }
            }
        });
        told
    }

    /// No bus is an error and no more: the one that comes later is found. The
    /// connection is kept while its caller is there, and another opened once
    /// that is gone, whoever ended it.
    #[test]
    fn a_connection_lasts_as_long_as_its_caller() {
        let (dir, path, address) = place("lasts");
        let held = Mutex::new(None);
        let open = || connection(&held, || Ok(caller(&address)));

        let _none = open().expect_err("no bus yet");
        assert!(held.lock().expect("whole").is_none());

        let clients = bus(&path);
        let first = open().expect("a connection");
        let caller = clients.recv().expect("its caller");
        assert_ne!(caller, rustix::process::getpid());
        let again = open().expect("the same");
        assert_eq!(first.server_guid(), again.server_guid());
        assert!(clients.try_recv().is_err(), "nobody else connected");

        rustix::process::kill_process(caller, rustix::process::Signal::KILL).expect("ended");
        while held
            .lock()
            .expect("whole")
            .as_ref()
            .is_some_and(Held::stands)
        {
            thread::yield_now();
        }
        let second = open().expect("another");
        assert_ne!(first.server_guid(), second.server_guid());
        assert_ne!(clients.recv().expect("its caller"), caller);
        std::fs::remove_dir_all(&dir).expect("removed");
    }

    /// A bus that takes connections and says nothing holds nobody up for
    /// good, and the caller of the attempt ends.
    #[test]
    fn a_silent_bus_is_given_up() {
        let (dir, path, address) = place("silent");
        let listener = UnixListener::bind(&path).expect("bound");
        let _late = connection(&Mutex::new(None), || Ok(caller(&address))).expect_err("silent");
        let (seen, _) = listener.accept().expect("a connection");
        let entry = PathBuf::from(format!("/proc/{}", connected(&seen).as_raw_nonzero()));
        while entry.exists() {
            thread::yield_now();
        }
        std::fs::remove_dir_all(&dir).expect("removed");
    }
}
