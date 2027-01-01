// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of editing an account
//! (`kyubi_matrix::account::{restart, devices}`, D541 to D543) against
//! matrix-sdk's `MatrixMockServer`: changing the connection ends the old one
//! before the registry is written, never comes back to it after a failed
//! write (AE-3), keeps the numbers the window knows rooms and devices by,
//! and leaves nothing running in a profile that is disconnected meanwhile.
//! Every identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::account_edit::RestartRefusal;
use kyubi_core::account_state::AccountState;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, ActorHandle, Command, Events};
use kyubi_matrix::account::devices::{DeviceList, DevicesCommand};
use kyubi_matrix::account::manager::{Listed, Listing, Manager, RestoreInputs};
use kyubi_matrix::account::restart::NoRestart;
use kyubi_matrix::account::room_preview::{Found, PreviewCommand, PreviewOf};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::saved::{SavedCommand, SavedId};
use kyubi_matrix::storage::{
    AccountBook, AcctId, DEFAULT_PROFILE, NetworkPolicy, SecretStore as _,
};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, ResponseTemplate};
use serde_json::json;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

use crate::restore::{
    MemoryStore, Temp, add_synced, direct, manager, next_state, one_room, run, seeds, step, stop,
};

/// How long nothing may arrive for "nothing is sent" to count.
pub(crate) const QUIET: Duration = Duration::from_secs(1);

pub(crate) const STEP: Duration = Duration::from_secs(60);

pub(crate) struct Rig {
    pub(crate) temp: Temp,
    pub(crate) store: Arc<MemoryStore>,
    pub(crate) server: MatrixMockServer,
    pub(crate) manager: Manager,
    pub(crate) acct: AcctId,
    pub(crate) handle: Arc<ActorHandle>,
    pub(crate) events: Events,
}

impl Rig {
    /// One `direct` account that has synced, in the active default profile.
    pub(crate) async fn new(name: &str) -> Self {
        let temp = Temp::new(name);
        let store = Arc::new(MemoryStore::default());
        let server = MatrixMockServer::new().await;
        server
            .mock_versions()
            .with_simplified_sliding_sync()
            .ok()
            .mount()
            .await;
        server.mock_login().ok().mount().await;
        server.mock_who_am_i().ok().mount().await;
        server.mock_sliding_sync().ok_json(one_room()).mount().await;
        let homeserver = server.uri();
        let manager = manager(&temp, &store, std::slice::from_ref(&homeserver));
        let none = manager.restore_with(DEFAULT_PROFILE, RestoreInputs::default(), seeds(vec![]));
        let none = step("the profile is active", none).await;
        assert!(none.expect("the list").is_empty());
        let (acct, handle, events) = add_synced(&manager, &homeserver).await;
        Self {
            temp,
            store,
            server,
            manager,
            acct,
            handle: Arc::new(handle),
            events,
        }
    }

    pub(crate) fn restart(
        &self,
        to: Option<NetworkPolicy>,
        busy: bool,
    ) -> Result<oneshot::Receiver<Option<Listing>>, NoRestart> {
        let handle = Arc::clone(&self.handle) as Arc<dyn AccountHandle>;
        let inputs = RestoreInputs::default();
        self.manager
            .restart(handle, to, busy, inputs, seeds(vec![1, 2]))
    }

    /// Goes on with the actor of `listing`.
    async fn take(&mut self, listing: Listing) {
        let mut rows = step("it is listed", listing.rows).await.expect("the rows");
        assert_eq!(rows.len(), 1);
        let Listed {
            acct,
            handle,
            events,
            ..
        } = rows.remove(0);
        assert_eq!(acct, self.acct);
        self.handle = Arc::new(handle);
        self.events = events;
    }

    /// The connection the registry has on disk.
    pub(crate) fn on_disk(&self) -> NetworkPolicy {
        let registry = AccountBook::open(self.store.as_ref(), &self.temp.data())
            .and_then(|book| book.registry())
            .expect("the registry as it is on disk");
        registry.accounts[0].network.clone()
    }

    pub(crate) async fn requests(&self) -> usize {
        let requests = self.server.server().received_requests().await;
        requests.unwrap_or_default().len()
    }

    /// The number of the account's one room, once the list has it.
    async fn room(&mut self) -> RoomKey {
        step("the room is listed", async {
            loop {
                let event = self.events.recv().await.expect("the actor runs");
                if let AccountEvent::Rooms(diffs) = event {
                    let mut rows = eyeball_im::Vector::new();
                    for diff in diffs {
                        diff.apply(&mut rows);
                    }
                    if let Some(row) = rows.front() {
                        return row.room;
                    }
                }
            }
        })
        .await
    }

    /// Its number, asked for by its ID: [`add_synced`] has read the list.
    pub(crate) async fn restored_room(&self) -> RoomKey {
        let (done, found) = oneshot::channel();
        self.handle
            .command(Command::Saved(SavedCommand::Find {
                rooms: vec![SavedId::new("!restored:hs.test".to_owned())],
                threads: Vec::new(),
                people: Vec::new(),
                done,
            }))
            .expect("the actor runs");
        let found = step("the room is found", found).await.expect("answered");
        found.rooms[0].expect("the account is in the room")
    }

    /// Opens preview 1.
    async fn preview(&self, of: PreviewOf) -> Found {
        let (done, found) = oneshot::channel();
        let open = PreviewCommand::Open {
            preview: 1,
            of,
            done,
        };
        self.handle
            .command(Command::RoomPreview(open))
            .expect("the actor runs");
        let found = step("the preview opens", found).await;
        found.expect("answered").expect("there is a preview")
    }

    async fn devices(&self) -> DeviceList {
        let (done, list) = oneshot::channel();
        self.handle
            .command(Command::Devices(DevicesCommand::List { done }))
            .expect("the actor runs");
        let list = step("the devices are listed", list).await;
        list.expect("answered").expect("the server answers")
    }
}

/// D731: the account's next connection knows the room of a preview that the
/// one before it read, and nothing is asked of it before the user does.
#[test]
fn a_preview_is_loaded_again_over_the_next_connection() {
    run(async {
        let mut rig = Rig::new("preview").await;
        let summary = json!({
            "room_id": "!open:hs.test", "num_joined_members": 3, "guest_can_join": false,
            "world_readable": false, "join_rule": "public",
        });
        Mock::given(method("GET"))
            .and(path_regex("/room_summary/|/summary$"))
            .respond_with(ResponseTemplate::new(200).set_body_json(summary))
            .expect(2)
            .mount(rig.server.server())
            .await;
        let href = "https://matrix.to/#/!open:hs.test?via=hs.test".to_owned();
        let found = rig.preview(PreviewOf::Link(href)).await;

        for network in [NetworkPolicy::Tor, NetworkPolicy::Direct] {
            let answer = rig.restart(Some(network), false).expect("allowed");
            let listing = step("it starts again", answer).await.expect("answered");
            rig.take(listing.expect("it starts")).await;
        }
        let _listed = rig.room().await;
        let asked = rig.server.server().received_requests().await;
        let summaries = asked.expect("they are kept");
        let summaries = summaries
            .iter()
            .filter(|r| r.url.path().contains("summary"));
        assert_eq!(summaries.count(), 1, "nothing is asked by itself");

        assert_eq!(rig.preview(PreviewOf::Again).await, found);
        stop("the actor stops", rig.handle.as_ref()).await;
    });
}

/// D541: to Tor and back. The old connection is closed and the registry
/// written before the account starts again, nothing goes to the server
/// around Tor, and the room keeps its number.
#[test]
fn a_changed_connection_takes_the_place_of_the_old_one() {
    run(async {
        let mut rig = Rig::new("change").await;
        let room = rig.restored_room().await;
        let list = json!({ "devices": [
            { "device_id": "PHONE", "display_name": "Phone", "last_seen_ip": "192.0.2.1",
              "last_seen_ts": 1_700_000_000_000_u64 },
            { "device_id": "TABLET", "display_name": " " },
        ] });
        Mock::given(method("GET"))
            .and(path("/_matrix/client/v3/devices"))
            .respond_with(ResponseTemplate::new(200).set_body_json(list))
            .mount(rig.server.server())
            .await;
        let devices = rig.devices().await;
        let phone = &devices.devices[0];
        assert_eq!(phone.name.as_deref(), Some("Phone"));
        assert_eq!(phone.address.as_deref(), Some("192.0.2.1"));
        assert_eq!((phone.this, phone.signed), (false, None));
        // A blank name is not none: other users can tell them apart (D545).
        assert_eq!(devices.devices[1].name.as_deref(), Some(" "));
        assert!(!format!("{devices:?}").contains("192.0.2.1"));

        let answer = rig
            .restart(Some(NetworkPolicy::Tor), false)
            .expect("allowed");
        assert_eq!(
            rig.restart(Some(NetworkPolicy::Tor), false).err(),
            Some(NoRestart::Refused(RestartRefusal::Busy)),
            "one at a time"
        );
        let listing = step("it starts again", answer).await.expect("answered");
        rig.take(listing.expect("it starts")).await;
        // No helper runs in this test, so there it stays.
        while next_state(&mut rig.events, STEP).await != Some(AccountState::WaitingForTor) {}
        assert!(matches!(rig.on_disk(), NetworkPolicy::Tor));
        let before = rig.requests().await;
        tokio::time::sleep(QUIET).await;
        assert_eq!(rig.requests().await, before, "nothing goes around Tor");

        let answer = rig
            .restart(Some(NetworkPolicy::Direct), false)
            .expect("allowed");
        let listing = step("it starts again", answer).await.expect("answered");
        rig.take(listing.expect("it starts")).await;
        assert_eq!(rig.room().await, room, "it has the number it had");
        assert!(matches!(rig.on_disk(), NetworkPolicy::Direct));
        assert_eq!(rig.devices().await, devices, "each has the number it had");
        stop("the actor stops", rig.handle.as_ref()).await;
    });
}

/// AE-3: with the registry unwritable, an account that was to leave its
/// direct connection does not come back to it, until the user says so.
#[test]
fn a_connection_that_cannot_be_written_leaves_the_account_stopped() {
    run(async {
        let mut rig = Rig::new("unwritten").await;
        // A directory in its place: the write's rename fails.
        let file = rig.temp.data().join("accounts.enc");
        let kept = std::fs::read(&file).expect("the registry");
        std::fs::remove_file(&file).expect("removed");
        std::fs::create_dir_all(file.join("in-the-way")).expect("made");

        let answer = rig
            .restart(Some(NetworkPolicy::Tor), false)
            .expect("allowed");
        let listing = step("the restart ends", answer).await.expect("answered");
        assert!(listing.is_none(), "it stays stopped");
        let before = rig.requests().await;
        tokio::time::sleep(QUIET).await;
        assert_eq!(rig.requests().await, before, "nothing runs");

        std::fs::remove_dir_all(&file).expect("removed");
        std::fs::write(&file, kept).expect("written");
        assert!(matches!(rig.on_disk(), NetworkPolicy::Direct));
        // Whoever starts the profile's accounts next does not start this
        // one: only the user does, asked for it by itself.
        let old = Arc::clone(&rig.handle) as Arc<dyn AccountHandle>;
        let none = RestoreInputs::default();
        let ended = rig
            .manager
            .deactivate(DEFAULT_PROFILE, vec![old], &none, seeds(vec![1]));
        step("the profile stops", ended).await.expect("answered");
        let again = rig
            .manager
            .restore_with(DEFAULT_PROFILE, none, seeds(vec![1, 2]));
        let mut again = step("the profile is active", again)
            .await
            .expect("the list");
        assert_eq!(again[0].state, AccountState::Stopped);
        tokio::time::sleep(QUIET).await;
        assert_eq!(rig.requests().await, before, "nothing runs");
        rig.handle = Arc::new(again.remove(0).handle);
        let handle = Arc::clone(&rig.handle) as Arc<dyn AccountHandle>;
        let again = rig
            .manager
            .start_stopped(handle, RestoreInputs::default(), seeds(vec![1, 2]));
        let listing = step("it starts again", again.expect("allowed")).await;
        rig.take(listing.expect("answered").expect("it starts"))
            .await;
        let _room = rig.room().await;
        stop("the actor stops", rig.handle.as_ref()).await;
    });
}

/// NP-4: `network.tor.required` that comes on while an account is between two
/// actors is in force before the next one sends anything.
#[test]
fn require_tor_reaches_an_account_that_restarts() {
    run(async {
        let mut rig = Rig::new("required").await;
        // On a busy machine the next actor can have started before the setting
        // comes, once in some hundred runs. Then nobody holds it back here, but
        // the window that is told of the actor, so the test tries again.
        for _ in 0..20 {
            let answer = rig.restart(Some(NetworkPolicy::Tor), false);
            let listing = step("it starts again", answer.expect("allowed")).await;
            rig.take(listing.expect("answered").expect("it starts"))
                .await;
            while next_state(&mut rig.events, STEP).await != Some(AccountState::WaitingForTor) {}

            let before = rig.requests().await;
            let answer = rig.restart(Some(NetworkPolicy::Direct), false);
            let answer = answer.expect("allowed, as the setting is off");
            rig.manager.require_tor_of(rig.acct);
            let listing = step("it is listed", answer).await.expect("answered");
            rig.take(listing.expect("the registry allows it")).await;
            let stopped = loop {
                match next_state(&mut rig.events, STEP).await {
                    Some(AccountState::Stopped) => break true,
                    Some(AccountState::Syncing) => break false,
                    _ => {}
                }
            };
            if stopped {
                tokio::time::sleep(QUIET).await;
                assert_eq!(rig.requests().await, before, "nothing was sent directly");
                return;
            }
        }
        panic!("the setting never came in time");
    });
}

/// D541: a connection changed just before kyubi quits is the one the next
/// run finds.
#[test]
fn a_quit_waits_for_the_new_connection_to_be_written() {
    run(async {
        let rig = Rig::new("quit").await;
        let answer = rig.restart(Some(NetworkPolicy::Tor), false);
        let _answer = answer.expect("allowed");
        let manager = rig.manager;
        let end = tokio::task::spawn_blocking(move || manager.end());
        step("kyubi ends", end).await.expect("ended");
        let registry = AccountBook::open(rig.store.as_ref(), &rig.temp.data())
            .and_then(|book| book.registry())
            .expect("the registry as it is on disk");
        assert!(matches!(registry.accounts[0].network, NetworkPolicy::Tor));
    });
}

/// D590, B598: the privacy dashboard hears that an account goes out by
/// another connection, and is told the new one.
#[test]
fn a_changed_connection_is_heard_by_the_privacy_dashboard() {
    run(async {
        let rig = Rig::new("linked").await;
        let mut changes = rig.manager.links_changed();
        let shows_address = || {
            let links = rig.manager.links(DEFAULT_PROFILE, &[rig.acct]);
            links.accounts[0].address.is_some()
        };
        assert!(shows_address(), "directly, by this machine's address");
        let answer = rig.restart(Some(NetworkPolicy::Tor), false);
        let _answer = answer.expect("allowed");
        // Read only when told, as the dashboard does.
        step("the dashboard hears of it", async {
            loop {
                changes.changed().await.expect("the manager runs");
                if !shows_address() {
                    break;
                }
            }
        })
        .await;
    });
}

/// The user name and password of the next connection to a SOCKS server,
/// which is closed then (RFC 1929).
async fn credentials(server: &TcpListener) -> Vec<u8> {
    loop {
        let (mut stream, _peer) = server.accept().await.expect("a connection");
        let read = async {
            let mut greeting = [0_u8; 2];
            stream.read_exact(&mut greeting).await?;
            let mut methods = vec![0_u8; greeting[1].into()];
            stream.read_exact(&mut methods).await?;
            stream.write_all(&[5, 2]).await?;
            let mut head = [0_u8; 2];
            stream.read_exact(&mut head).await?;
            let mut user = vec![0_u8; head[1].into()];
            stream.read_exact(&mut user).await?;
            let mut length = [0_u8; 1];
            stream.read_exact(&mut length).await?;
            let mut password = vec![0_u8; length[0].into()];
            stream.read_exact(&mut password).await?;
            user.push(0);
            user.extend(password);
            std::io::Result::Ok(user)
        };
        if let Ok(read) = read.await {
            return read;
        }
    }
}

/// D542: "New Tor circuit" is other SOCKS credentials, which Tor isolates
/// by, and the old ones are not used again.
#[test]
fn a_new_circuit_has_new_credentials() {
    run(async {
        let mut rig = Rig::new("circuit").await;
        let socks = TcpListener::bind(("127.0.0.1", 0)).await.expect("bound");
        let port = socks.local_addr().expect("its address").port();
        let to = NetworkPolicy::TorExternal {
            external_socks: format!("socks5h://127.0.0.1:{port}"),
        };
        let answer = rig.restart(Some(to), false).expect("allowed");
        let listing = step("it starts again", answer).await.expect("answered");
        rig.take(listing.expect("it starts")).await;
        let direct = rig.requests().await;
        let mut old = vec![step("it connects", credentials(&socks)).await];

        let answer = rig.restart(None, false).expect("allowed");
        // What the old actor still connects for has its credentials.
        let mut answer = std::pin::pin!(answer);
        let listing = loop {
            tokio::select! {
                listing = &mut answer => break listing.expect("answered"),
                used = credentials(&socks) => old.push(used),
            }
        };
        rig.take(listing.expect("it starts")).await;
        // Those that waited in the listener's queue may still be old ones.
        let new = step("it connects with others", async {
            loop {
                let used = credentials(&socks).await;
                if !old.contains(&used) {
                    break used;
                }
            }
        })
        .await;
        for _ in 0..3 {
            let used = step("it connects again", credentials(&socks)).await;
            assert!(!old.contains(&used), "the old ones are gone for good");
        }
        assert!(new.len() > 2);
        assert_eq!(rig.requests().await, direct, "nothing goes around it");
        stop("the actor stops", rig.handle.as_ref()).await;
    });
}

/// AE-1, AE-2, NP-4: what is not allowed stops nothing.
#[test]
fn a_refused_restart_leaves_the_account_running() {
    run(async {
        let rig = Rig::new("refused").await;
        let refused = |why| Some(NoRestart::Refused(why));
        let proxy = |url: &str| {
            Some(NetworkPolicy::Proxy {
                url: url.to_owned(),
            })
        };
        assert_eq!(
            rig.restart(None, false).err(),
            refused(RestartRefusal::NoTor)
        );
        assert_eq!(
            rig.restart(Some(NetworkPolicy::Direct), false).err(),
            refused(RestartRefusal::Unchanged)
        );
        assert_eq!(
            rig.restart(Some(NetworkPolicy::Tor), true).err(),
            refused(RestartRefusal::Busy)
        );
        assert_eq!(
            rig.restart(proxy("no address"), false).err(),
            Some(NoRestart::BadAddress)
        );
        let strict = kyubi_matrix::account::manager::ClientSettings {
            require_tor: true,
            ..direct()
        };
        let to = proxy("socks5h://127.0.0.1:1080");
        assert_eq!(
            rig.manager
                .may_restart(rig.acct, to.as_ref(), strict, false),
            Err(NoRestart::Refused(RestartRefusal::NotAllowed))
        );
        assert_eq!(
            rig.manager
                .may_restart(rig.acct, Some(&NetworkPolicy::Tor), strict, false),
            Ok(true)
        );
        assert!(matches!(rig.on_disk(), NetworkPolicy::Direct));
        // The actor still answers.
        stop("the actor stops", rig.handle.as_ref()).await;
    });
}

/// D134: a profile that is disconnected while its account restarts, by a
/// window that knows only the old handle, ends with nothing running.
#[test]
fn nothing_starts_in_a_profile_that_is_left() {
    run(async {
        for heard in [false, true] {
            let mut rig = Rig::new("left").await;
            // Under Tor, so that it may start again whatever is written.
            let answer = rig
                .restart(Some(NetworkPolicy::Tor), false)
                .expect("allowed");
            let old = Arc::clone(&rig.handle) as Arc<dyn AccountHandle>;
            let mut listing = None;
            if heard {
                listing = step("it starts again", answer).await.expect("answered");
                assert!(listing.is_some());
            }
            let ended = rig.manager.deactivate(
                DEFAULT_PROFILE,
                vec![old],
                &RestoreInputs::default(),
                seeds(vec![1]),
            );
            step("the profile stops", ended).await.expect("answered");
            if let Some(listing) = listing {
                rig.take(listing).await;
                // Without a helper it may have ended before, waiting for Tor.
                let (done, _stopped) = oneshot::channel();
                let told = rig.handle.command(Command::Stop { done });
                assert!(told.is_err(), "its actor has ended");
            }
            // It may be activated again: none of its stores is open.
            let again = rig.manager.restore_with(
                DEFAULT_PROFILE,
                RestoreInputs::default(),
                seeds(vec![1, 2]),
            );
            let mut again = step("the profile is active", again)
                .await
                .expect("the list");
            assert_eq!(again.len(), 1);
            let account = &mut again[0];
            while next_state(&mut account.events, STEP).await != Some(AccountState::WaitingForTor) {
            }
            // No helper runs in this test, so the actor now ends by itself
            // (AS-11). It takes this stop only if it comes before that.
            let (done, stopped) = oneshot::channel();
            if account.handle.command(Command::Stop { done }).is_ok() {
                step("the actor stops", stopped)
                    .await
                    .expect("the actor stopped");
            }
            assert!(
                rig.store
                    .get(kyubi_matrix::storage::SecretName::Session(rig.acct))
                    .expect("read")
                    .is_some()
            );
        }
    });
}
