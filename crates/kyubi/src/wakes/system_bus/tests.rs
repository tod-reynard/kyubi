// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reports of the system bus, against a made-up logind and
//! `NetworkManager` at the other end of a socket.

use std::os::unix::net::UnixStream;
use std::time::Duration;

use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use zbus::object_server::InterfaceRef;
use zbus::{Guid, connection, interface};

use super::*;

struct Logind {
    preparing: bool,
}

#[interface(name = "org.freedesktop.login1.Manager")]
impl Logind {
    #[zbus(property)]
    fn preparing_for_sleep(&self) -> bool {
        self.preparing
    }

    #[zbus(signal)]
    async fn prepare_for_sleep(
        emitter: &zbus::object_server::SignalEmitter<'_>,
        begins: bool,
    ) -> zbus::Result<()>;
}

struct NetworkManager {
    state: u32,
    primary: u32,
}

#[interface(name = "org.freedesktop.NetworkManager")]
impl NetworkManager {
    #[zbus(property)]
    fn state(&self) -> u32 {
        self.state
    }

    /// 0 is none, "/".
    #[zbus(property)]
    fn primary_connection(&self) -> OwnedObjectPath {
        let path = match self.primary {
            0 => "/".to_owned(),
            n => format!("/org/freedesktop/NetworkManager/ActiveConnection/{n}"),
        };
        path.try_into().expect("a path")
    }
}

/// Both ends of a bus with the services asked for: the system's, and what
/// kyubi has.
async fn bus(logind: bool, network: Option<NetworkManager>) -> (Connection, Connection) {
    let (ours, theirs) = UnixStream::pair().expect("a pair of sockets");
    for end in [&ours, &theirs] {
        end.set_nonblocking(true).expect("a socket");
    }
    let mut system = connection::Builder::async_io_unix_stream(theirs)
        .server(Guid::generate())
        .expect("a server")
        .p2p();
    if logind {
        system = system
            .serve_at("/org/freedesktop/login1", Logind { preparing: false })
            .expect("it is served");
    }
    if let Some(network) = network {
        system = system
            .serve_at("/org/freedesktop/NetworkManager", network)
            .expect("it is served");
    }
    let kyubi = connection::Builder::async_io_unix_stream(ours).p2p();
    let (system, kyubi) = tokio::join!(system.build(), kyubi.build());
    (system.expect("the system's end"), kyubi.expect("our end"))
}

/// Has the network be in `state` over connection `primary`.
async fn network(at: &InterfaceRef<NetworkManager>, state: u32, primary: u32) {
    let mut now = at.get_mut().await;
    let (was_state, was_primary) = (now.state, now.primary);
    (now.state, now.primary) = (state, primary);
    if was_state != state {
        now.state_changed(at.signal_emitter())
            .await
            .expect("it is sent");
    }
    if was_primary != primary {
        now.primary_connection_changed(at.signal_emitter())
            .await
            .expect("it is sent");
    }
}

/// What was reported until nothing came for a moment.
async fn heard(received: &mut UnboundedReceiver<WakeCause>) -> Vec<WakeCause> {
    let mut causes = Vec::new();
    while let Ok(Some(cause)) =
        tokio::time::timeout(Duration::from_millis(300), received.recv()).await
    {
        causes.push(cause);
    }
    causes
}

#[tokio::test(flavor = "multi_thread")]
async fn the_end_of_sleep_is_a_resume_and_its_beginning_is_not() {
    let (system, kyubi) = bus(true, None).await;
    let (reports, mut received) = unbounded_channel();
    let watched = watch_on(&kyubi, &reports).await;
    assert_eq!(
        watched,
        Reports {
            resume: true,
            network: false
        }
    );
    let logind = system
        .object_server()
        .interface::<_, Logind>("/org/freedesktop/login1")
        .await
        .expect("logind");
    Logind::prepare_for_sleep(logind.signal_emitter(), true)
        .await
        .expect("it is sent");
    assert_eq!(heard(&mut received).await, []);
    Logind::prepare_for_sleep(logind.signal_emitter(), false)
        .await
        .expect("it is sent");
    assert_eq!(heard(&mut received).await, [WakeCause::Resumed]);
}

/// D795: a network that comes back or is another one is a wake. One that is
/// lost, or changes in nothing that matters here, is none (B11).
#[tokio::test(flavor = "multi_thread")]
async fn a_network_that_comes_back_or_is_another_one_wakes() {
    let connected = NetworkManager {
        state: 70,
        primary: 1,
    };
    let (system, kyubi) = bus(false, Some(connected)).await;
    let (reports, mut received) = unbounded_channel();
    let watched = watch_on(&kyubi, &reports).await;
    assert_eq!(
        watched,
        Reports {
            resume: false,
            network: true
        }
    );
    // What is so at the start is no change.
    assert_eq!(heard(&mut received).await, []);
    let at = system
        .object_server()
        .interface::<_, NetworkManager>("/org/freedesktop/NetworkManager")
        .await
        .expect("NetworkManager");
    let wake = WakeCause::NetworkChanged;
    for (state, primary, wakes) in [
        // Lost, and being set up again.
        (20, 0, 0),
        (40, 0, 0),
        // Back, as another connection.
        (70, 0, 1),
        (70, 2, 1),
        // The internet cannot be reached, another connection is tried, and
        // the internet can be reached again.
        (60, 2, 0),
        (40, 2, 0),
        (60, 2, 0),
        (70, 2, 1),
        // Another network without a gap.
        (70, 3, 1),
        // Asleep, and only a container's network.
        (10, 3, 0),
        (50, 0, 0),
    ] {
        network(&at, state, primary).await;
        let causes = heard(&mut received).await;
        assert_eq!(causes, vec![wake; wakes], "{state} over {primary}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn without_either_service_nothing_is_reported() {
    let (system, kyubi) = bus(false, None).await;
    // As a bus does, it answers that there is no such service.
    let _answers = system.object_server();
    let (reports, _received) = unbounded_channel();
    assert_eq!(watch_on(&kyubi, &reports).await, Reports::default());
}
