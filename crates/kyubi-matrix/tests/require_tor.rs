// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! "Require Tor" turned on while an account without Tor is uploading (D322,
//! D233, B184): every connection of the account ends, the one of the upload
//! too, and the file goes out at the next start. The homeserver is
//! matrix-sdk's `MatrixMockServer` behind a relay that sees the connections
//! themselves. Every identifier is synthetic.

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use kyubi_core::account_state::AccountState;
use kyubi_core::attachment::NameMode;
use kyubi_core::egress::NetworkPolicy as CorePolicy;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle as _, Command, Events};
use kyubi_matrix::account::adding::Started;
use kyubi_matrix::account::attachments::{Reviewed, ReviewedFile, RoomAttachments, settings};
use kyubi_matrix::account::broadcast::{
    BroadcastCommand, BroadcastError, BroadcastOutcome, BroadcastSend,
};
use kyubi_matrix::account::manager::{Manager, PasswordLogin, RestoreInputs};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::send_as::SendAs;
use kyubi_matrix::storage::DEFAULT_PROFILE;
use kyubi_media::Prepared;
use matrix_sdk::ruma::{event_id, mxc_uri, uint};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::oneshot::{self, error::TryRecvError};
use tokio::sync::watch;

use crate::restore::{MemoryStore, Temp, manager, run, step, stop};

/// Larger than what the two ends of a loopback connection hold between
/// them, so an upload nobody reads stays under way.
const SIZE: usize = 16 << 20;

/// What the relay in front of the homeserver has seen.
#[derive(Default)]
struct Seen {
    /// The connections the app holds open.
    open: AtomicUsize,
    /// The uploads begun.
    uploads: AtomicUsize,
    /// What it read of the upload it held back.
    read: AtomicUsize,
}

/// Relays connections to `server`, and gives its own address. While
/// `answers` is false, an upload is not passed on: the relay reads its
/// beginning, and the rest only once `cut` is true.
async fn relay(
    server: String,
    seen: Arc<Seen>,
    answers: watch::Receiver<bool>,
    cut: watch::Receiver<bool>,
) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").await.expect("a port");
    let address = format!("http://{}", listener.local_addr().expect("its address"));
    tokio::spawn(async move {
        while let Ok((app, _)) = listener.accept().await {
            let (server, seen) = (server.clone(), Arc::clone(&seen));
            let (answers, cut) = (answers.clone(), cut.clone());
            tokio::spawn(async move {
                seen.open.fetch_add(1, Ordering::SeqCst);
                relayed(app, &server, &seen, &answers, cut).await;
                seen.open.fetch_sub(1, Ordering::SeqCst);
            });
        }
    });
    address
}

/// How long the relay waits before each 64 KiB of an upload it held back, so
/// that the whole file takes it far longer than a cut may. None on Windows,
/// where the pace shows nothing ([`Uploading::assert_cut`]).
const PACE: Duration = Duration::from_millis(if cfg!(windows) { 0 } else { 30 });

/// Relays one connection until the app closes it.
#[expect(
    clippy::disallowed_methods,
    reason = "a test's relay, which connects to the mock homeserver alone"
)]
async fn relayed(
    app: TcpStream,
    server: &str,
    seen: &Seen,
    answers: &watch::Receiver<bool>,
    mut cut: watch::Receiver<bool>,
) {
    let there = server.trim_start_matches("http://");
    let Ok(server) = TcpStream::connect(there).await else {
        return;
    };
    let (mut from_app, mut to_app) = app.into_split();
    let (mut from_server, mut to_server) = server.into_split();
    let back = tokio::spawn(async move {
        let _done = tokio::io::copy(&mut from_server, &mut to_app).await;
        // Kept, so that only the app closes the connection.
        to_app
    });
    let mut buffer = vec![0; 64 << 10];
    while let Ok(n @ 1..) = from_app.read(&mut buffer).await {
        if buffer.starts_with(b"POST /_matrix/media/v3/upload") {
            seen.uploads.fetch_add(1, Ordering::SeqCst);
            let held = !*answers.borrow();
            if held {
                seen.read.fetch_add(n, Ordering::SeqCst);
                drop(cut.wait_for(|cut| *cut).await);
                while let Ok(n @ 1..) = from_app.read(&mut buffer).await {
                    seen.read.fetch_add(n, Ordering::SeqCst);
                    tokio::time::sleep(PACE).await;
                }
                break;
            }
        }
        if to_server.write_all(&buffer[..n]).await.is_err() {
            break;
        }
    }
    back.abort();
}

/// The key of the account's one room, once it is listed.
async fn room(events: &mut Events) -> RoomKey {
    loop {
        if let AccountEvent::Rooms(diffs) = events.recv().await.expect("the actor runs") {
            let mut rooms = eyeball_im::Vector::new();
            for diff in diffs {
                diff.apply(&mut rooms);
            }
            if let Some(entry) = rooms.front() {
                return entry.room;
            }
        }
    }
}

/// An account that uploads a file nobody reads to its end.
struct Uploading {
    temp: Temp,
    store: Arc<MemoryStore>,
    server: MatrixMockServer,
    homeserver: String,
    seen: Arc<Seen>,
    answer: watch::Sender<bool>,
    cut: watch::Sender<bool>,
    manager: Manager,
    started: Started,
    sent: oneshot::Receiver<BroadcastOutcome>,
}

impl Uploading {
    async fn begin(name: &str) -> Self {
        let temp = Temp::new(name);
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        let login = json!({
            "user_id": "@restore:hs.test", "device_id": "DEVICE",
            "access_token": "A0", "refresh_token": "R0",
        });
        Mock::given(method("POST"))
            .and(path("/_matrix/client/v3/login"))
            .respond_with(ResponseTemplate::new(200).set_body_json(login))
            .mount(server.server())
            .await;
        server.mock_who_am_i().ok().mount().await;
        let list = json!({
            "pos": "1",
            "lists": { "all_rooms": { "count": 1 } },
            "rooms": { "!den:hs.test": { "name": "Den", "initial": true, "required_state": [], "timeline": [] } },
        });
        let sync = server.mock_sliding_sync().ignore_access_token();
        sync.ok_json(list).mount().await;
        let plain = server.mock_room_state_encryption().ignore_access_token();
        plain.plain().mount().await;
        let limits = server
            .mock_authenticated_media_config()
            .ignore_access_token();
        limits.ok(uint!(100_000_000)).mount().await;
        let upload = server.mock_upload().ignore_access_token();
        upload.ok(mxc_uri!("mxc://hs.test/file")).mount().await;
        let sends = server.mock_room_send().ignore_access_token();
        sends.ok(event_id!("$sent:hs.test")).mount().await;

        let seen = Arc::new(Seen::default());
        let (answer, answers) = watch::channel(false);
        let (cut, cuts) = watch::channel(false);
        let homeserver = relay(server.uri(), Arc::clone(&seen), answers, cuts).await;
        let manager = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let mut started = step(
            "the account is added",
            manager.add_password(PasswordLogin {
                homeserver: homeserver.clone(),
                user: "restore".to_owned(),
                password: "synthetic".to_owned(),
                profile: DEFAULT_PROFILE.to_owned(),
            }),
        )
        .await
        .expect("answered")
        .expect("the account is added");
        let room = step("the room is listed", room(&mut started.events)).await;

        let how = settings(RoomAttachments::DEFAULTS, None, CorePolicy::Direct);
        let item = Prepared::new(b"A line.\n".repeat(SIZE / 8), &how).expect("a text file");
        let (done, sent) = oneshot::channel();
        started
            .handle
            .command(Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
                send_as: SendAs::new(started.acct),
                room,
                thread: None,
                body: String::new().into(),
                file: Some(ReviewedFile {
                    item: Reviewed::new("lines.txt", [0; 32], item).into(),
                    name: NameMode::Neutral,
                    confirmed: Vec::new(),
                }),
                again: false,
                done,
            })))
            .expect("the actor runs");
        step("the upload is under way", async {
            while seen.uploads.load(Ordering::SeqCst) == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        Self {
            temp,
            store,
            server,
            homeserver,
            seen,
            answer,
            cut,
            manager,
            started,
            sent,
        }
    }

    /// From here on the relay takes whatever the app still sends, and every
    /// connection of the account closes before it has the file.
    async fn assert_cut(&self) {
        self.cut.send_replace(true);
        // Longer than the relay takes over the whole file: what the sockets
        // hold of it is read after the cut too.
        let closed = tokio::time::timeout(Duration::from_secs(20), async {
            while self.seen.open.load(Ordering::SeqCst) != 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        let read = self.seen.read.load(Ordering::SeqCst);
        assert!(
            closed.is_ok(),
            "connections stay open, {read} bytes of {SIZE} uploaded"
        );
        // Windows takes a write of any size whole from a program and goes on
        // sending it once the connection is closed (measured on 2026-12-23:
        // 16 MiB at once). Over plain HTTP, as here, the SDK writes the file
        // in one piece; over TLS, as every account that may connect directly
        // has it, rustls hands over 64 KiB at a time at most.
        assert!(
            read < SIZE || cfg!(windows),
            "the whole file left the machine"
        );
    }
}

/// B184. The upload is cut within seconds of the switch, not when the server
/// has it, with every other connection of the account; and what was not sent
/// goes out when the account next starts.
#[test]
fn requiring_tor_cuts_an_upload_under_way() {
    run(async {
        let on = Uploading::begin("tor-upload").await;
        on.manager.require_tor(DEFAULT_PROFILE);
        on.assert_cut().await;
        let Uploading {
            temp,
            store,
            server,
            homeserver,
            seen,
            answer,
            manager: first,
            started,
            sent,
            ..
        } = on;
        let told = step("the send ends", sent).await;
        assert!(
            matches!(told, Ok(Err(BroadcastError::StillQueued))),
            "{told:?}"
        );
        assert_eq!(seen.uploads.load(Ordering::SeqCst), 1);
        drop((started, first));

        // The next start, with the setting off again.
        answer.send_replace(true);
        let second = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let mut listed = step(
            "the restore lists",
            second.restore_with(
                DEFAULT_PROFILE,
                RestoreInputs::default(),
                Box::new(|| Ok(1)),
            ),
        )
        .await
        .expect("the list");
        let restored = listed.first_mut().expect("the account");
        assert_eq!(restored.state, AccountState::Starting);
        step("the file is sent", async {
            loop {
                let requests = server.server().received_requests().await;
                let sent = requests
                    .unwrap_or_default()
                    .iter()
                    .filter(|r| r.url.path().contains("/send/m.room.message/"))
                    .count();
                if sent == 1 {
                    return;
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await;
        stop("the restored actor stops", &restored.handle).await;
    });
}

/// D233: a step of the actor's end that hangs, here the write of a refreshed
/// session to a locked keyring, does not keep the upload going; the stop is
/// answered once the write is over, so a removal deletes nothing before it.
#[test]
fn a_locked_keyring_does_not_hold_the_cut() {
    run(async {
        let on = Uploading::begin("tor-keyring").await;
        let (go, held) = std::sync::mpsc::channel();
        *on.store.held.lock().expect("the store") = Some(held);
        on.server
            .mock_refresh(Some("R0"))
            .ok_with_both_tokens("A1", "R1")
            .mount()
            .await;
        Mock::given(path_regex("/sync$"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({
                "errcode": "M_UNKNOWN_TOKEN", "error": "expired", "soft_logout": true,
            })))
            .with_priority(1)
            .up_to_n_times(1)
            .mount(on.server.server())
            .await;
        step("the session is being written", async {
            while on.store.held.lock().expect("the store").is_some() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        let (done, mut stopped) = oneshot::channel();
        on.started
            .handle
            .command(Command::Stop { done })
            .expect("the actor runs");
        on.assert_cut().await;
        assert_eq!(
            stopped.try_recv(),
            Err(TryRecvError::Empty),
            "the write still runs"
        );
        go.send(()).expect("the write waits");
        step("the stop is answered", stopped)
            .await
            .expect("answered");
    });
}
