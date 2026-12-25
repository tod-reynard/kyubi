// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an account says and holds back when an identity changes (D870 to
//! D873), with real cross-signing identities on matrix-sdk's
//! `MatrixMockServer`. Every identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::identity_change::{Answer, Outgoing, Seen};
use matrix_sdk::ruma::{RoomId, UserId, device_id, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::{Client, Room};
use matrix_sdk_test::JoinedRoomBuilder;
use matrix_sdk_test::event_factory::EventFactory;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use super::{Identities, IdentityChange, IdentityNotice, OWED_KEY};
use crate::account::SendTo;
use crate::account::actor::AccountEvent;
use crate::account::crypto::CryptoError;
use crate::account::read_only::HeldBack;
use crate::account::rows::Keys;
use crate::storage::{AcctId, FileStore, StoreKey};

fn tea() -> &'static RoomId {
    room_id!("!tea:hs.test")
}

/// Gives `client`'s user a new cross-signing identity, which signs its
/// device. `bootstrap_cross_signing` would send the one it has again.
async fn cross_sign(client: &Client) {
    let made = client.encryption().reset_cross_signing().await;
    let asked = made.expect("the mock takes the keys");
    assert!(asked.is_none(), "the mock asks for no password");
}

/// Lets `client` hear that `user`'s keys changed, and ask for them.
async fn learn(server: &MatrixMockServer, client: &Client, user: &UserId) {
    for _ in 0..2 {
        server
            .mock_sync()
            .ok_and_run(client, |sync| {
                sync.add_change_device(user);
            })
            .await;
    }
}

/// Alice's account and Bob, who share `!tea`, each with an identity the
/// other's homeserver serves.
struct Pair {
    server: MatrixMockServer,
    alice: Client,
    bob: Client,
    key: Arc<StoreKey>,
}

impl Pair {
    async fn new(encrypted: bool) -> Self {
        let server = MatrixMockServer::new().await;
        server.mock_crypto_endpoints_preset().await;
        let (alice, bob) = server.set_up_alice_and_bob_for_encryption().await;
        let [alice_id, bob_id] = [&alice, &bob].map(|c| c.user_id().expect("signed in"));
        for client in [&alice, &bob] {
            cross_sign(client).await;
        }
        for user in [alice_id, bob_id] {
            learn(&server, &alice, user).await;
        }
        let f = EventFactory::new().room(tea()).sender(bob_id);
        let mut room = JoinedRoomBuilder::new(tea())
            .add_state_event(f.member(alice_id).sender(alice_id))
            .add_state_event(f.member(bob_id));
        if encrypted {
            room = room.add_state_event(f.room_encryption());
        }
        server.sync_room(&alice, room).await;
        let dir = std::env::temp_dir().join(format!("kyubi-identities-{}", AcctId::new_random()));
        let secrets = FileStore::new(&dir).expect("a fixture store");
        let key = StoreKey::create(&secrets, AcctId::new_random()).expect("a key");
        Self {
            server,
            alice,
            bob,
            key: Arc::new(key),
        }
    }

    fn bob(&self) -> &UserId {
        self.bob.user_id().expect("signed in")
    }

    fn room(&self) -> Room {
        self.alice.get_room(tea()).expect("Alice is in it")
    }

    /// Alice verifies Bob's present identity, and hears of it.
    async fn verify(&self) {
        let identity = self.alice.encryption().get_user_identity(self.bob()).await;
        let identity = identity.expect("the store is open").expect("known");
        identity.verify().await.expect("the mock takes it");
        learn(&self.server, &self.alice, self.bob()).await;
    }

    /// Bob resets his identity, and Alice hears of it.
    async fn bob_resets(&self) {
        cross_sign(&self.bob).await;
        learn(&self.server, &self.alice, self.bob()).await;
    }

    /// Alice's account starts following identities, with the room open.
    fn start(&self, send_to: SendTo) -> Rig {
        let (events, received) = mpsc::unbounded_channel();
        let keys = Keys::default();
        let (identities, watch) = Identities::new(
            self.alice.clone(),
            keys.clone(),
            send_to,
            events,
            Arc::clone(&self.key),
        );
        identities.opened(&self.room());
        Rig {
            identities,
            keys,
            received,
            task: tokio::spawn(watch.run()),
            room: self.room(),
        }
    }
}

struct Rig {
    identities: Identities,
    keys: Keys,
    received: mpsc::UnboundedReceiver<AccountEvent>,
    task: JoinHandle<()>,
    room: Room,
}

impl Drop for Rig {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Rig {
    async fn event(&mut self) -> AccountEvent {
        tokio::time::timeout(Duration::from_secs(20), self.received.recv())
            .await
            .expect("something is said")
            .expect("the task runs")
    }

    /// The next thing the room says.
    async fn says(&mut self) -> Option<IdentityNotice> {
        match self.event().await {
            AccountEvent::IdentityNotice { notice, .. } => notice,
            other => panic!("the room says something, not {other:?}"),
        }
    }

    /// The next notice, which is about Bob alone.
    async fn about_bob(&mut self, change: IdentityChange, holds: bool) -> Seen {
        let notice = self.says().await.expect("there is something to say");
        assert_eq!((notice.change, notice.holds), (change, holds));
        assert_eq!(notice.people.len(), 1);
        notice.people[0].seen
    }

    async fn check(&self, what: Outgoing) -> Result<(), HeldBack> {
        self.identities.check(what, &self.room).await
    }

    async fn answer(&self, answer: Answer, bob: &UserId, seen: Seen) {
        let people = vec![(self.keys.user(bob), seen)];
        let done = self.identities.answer(answer, people).await;
        done.expect("the store takes it");
    }

    /// Waits until everything heard so far was read, and says that nothing
    /// was told since.
    async fn quiet(&mut self) {
        self.check(Outgoing::Message).await.ok();
        tokio::time::sleep(Duration::from_millis(300)).await;
        let said = self.received.try_recv();
        assert!(said.is_err(), "nothing is said: {said:?}");
    }
}

/// Somebody never verified: the room says so and holds nothing back, until
/// the user dismisses the very identity that was shown.
#[tokio::test(flavor = "multi_thread")]
async fn a_reset_is_said_until_it_is_dismissed() {
    let pair = Pair::new(true).await;
    let mut rig = pair.start(SendTo::CrossSignedDevices);
    rig.quiet().await;
    pair.bob_resets().await;
    let first = rig.about_bob(IdentityChange::Reset, false).await;
    assert_eq!(rig.check(Outgoing::Message).await, Ok(()));

    pair.bob_resets().await;
    let second = rig.about_bob(IdentityChange::Reset, false).await;
    assert_ne!(first, second);
    rig.answer(Answer::Dismiss, pair.bob(), first).await;
    rig.quiet().await;
    // An answer for somebody verified before does not fit either.
    rig.answer(Answer::GoOn, pair.bob(), second).await;
    rig.quiet().await;
    rig.answer(Answer::Dismiss, pair.bob(), second).await;
    assert_eq!(rig.says().await, None);
}

/// Somebody verified: what is encrypted is held back under every value of
/// `encryption.send_to`, what is not goes on, and a room that is not
/// encrypted says and holds back nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_verified_persons_change_holds_the_room_back() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    for send_to in [
        SendTo::AllDevices,
        SendTo::CrossSignedDevices,
        SendTo::VerifiedDevices,
    ] {
        let mut rig = pair.start(send_to);
        let _seen = rig.about_bob(IdentityChange::Broken, true).await;
        for what in [Outgoing::Message, Outgoing::File, Outgoing::Vote] {
            assert_eq!(rig.check(what).await, Err(HeldBack::IdentityBroken));
        }
        for what in [Outgoing::Reaction, Outgoing::Deletion, Outgoing::Pin] {
            assert_eq!(rig.check(what).await, Ok(()));
        }
    }

    let pair = Pair::new(false).await;
    pair.verify().await;
    pair.bob_resets().await;
    // Not known yet counts as encrypted (CK-2, CK-5).
    let mut rig = pair.start(SendTo::AllDevices);
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
    let asked = pair
        .server
        .mock_room_state_encryption()
        .expect_any_access_token()
        .plain();
    asked.mount().await;
    let state = pair.room().latest_encryption_state().await;
    assert!(!state.expect("the mock answers").is_unknown());
    let mut rig = pair.start(SendTo::AllDevices);
    rig.quiet().await;
    assert_eq!(rig.check(Outgoing::Message).await, Ok(()));
}

/// Going on without the verification opens the room, and matrix-sdk then
/// counts Bob as anybody else.
#[tokio::test(flavor = "multi_thread")]
async fn going_on_without_opens_the_room() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    let mut rig = pair.start(SendTo::CrossSignedDevices);
    rig.quiet().await;
    pair.bob_resets().await;
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    rig.answer(Answer::GoOn, pair.bob(), seen).await;
    assert_eq!(rig.says().await, None);
    assert_eq!(rig.check(Outgoing::Message).await, Ok(()));
    pair.bob_resets().await;
    let _seen = rig.about_bob(IdentityChange::Reset, false).await;
}

/// D873: once a new verification is asked for, matrix-sdk no longer refuses
/// Bob, and the room is held back all the same: after a restart too, until
/// he is verified.
#[tokio::test(flavor = "multi_thread")]
async fn a_verification_is_owed_until_it_is_through() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    let mut rig = pair.start(SendTo::CrossSignedDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let violated = async || {
        let identity = pair.alice.encryption().get_user_identity(pair.bob()).await;
        let identity = identity.expect("the store is open").expect("known");
        identity.has_verification_violation()
    };
    assert!(violated().await);
    let stale = Seen {
        key: seen.key + 1000,
        ..seen
    };
    let refused = rig.identities.before_verifying(pair.bob(), Some(stale));
    assert!(matches!(refused.await, Err(CryptoError::IdentityMoved)));
    assert!(violated().await);
    let asked = rig.identities.before_verifying(pair.bob(), Some(seen));
    asked.await.expect("the store takes it");
    assert!(!violated().await);
    rig.quiet().await;
    assert_eq!(
        rig.check(Outgoing::Message).await,
        Err(HeldBack::IdentityBroken)
    );
    drop(rig);

    let mut rig = pair.start(SendTo::CrossSignedDevices);
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
    let owed = async || pair.alice.state_store().get_custom_value(OWED_KEY).await;
    let sealed = owed().await.expect("the store is open").expect("written");
    let sealed = String::from_utf8_lossy(&sealed).into_owned();
    assert!(!sealed.contains(pair.bob().localpart()));
    pair.verify().await;
    assert_eq!(rig.says().await, None);
    assert_eq!(rig.check(Outgoing::Message).await, Ok(()));
    assert_eq!(owed().await.expect("the store is open"), None);
}

/// Going on without ends what is owed.
#[tokio::test(flavor = "multi_thread")]
async fn going_on_without_ends_what_is_owed() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    let mut rig = pair.start(SendTo::CrossSignedDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let asked = rig.identities.before_verifying(pair.bob(), None);
    asked.await.expect("the store takes it");
    rig.answer(Answer::GoOn, pair.bob(), seen).await;
    assert_eq!(rig.says().await, None);
    drop(rig);
    let mut rig = pair.start(SendTo::CrossSignedDevices);
    rig.quiet().await;
}

/// After Alice's own reset Bob's verification has lapsed, not broken, also
/// where she had verified his present identity while kyubi did not run. It
/// holds the room back where matrix-sdk refuses to send. Her own reset on
/// this device raises no alert.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_reset_makes_verifications_lapse() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    pair.verify().await;
    let mut rig = pair.start(SendTo::CrossSignedDevices);
    rig.quiet().await;
    cross_sign(&pair.alice).await;
    learn(&pair.server, &pair.alice, pair.alice.user_id().expect("in")).await;
    let seen = rig.about_bob(IdentityChange::Lapsed, true).await;
    assert_eq!(
        rig.check(Outgoing::Message).await,
        Err(HeldBack::VerificationLapsed)
    );
    drop(rig);

    let mut rig = pair.start(SendTo::AllDevices);
    let again = rig.about_bob(IdentityChange::Lapsed, false).await;
    assert_ne!(seen.key, again.key, "no number is given twice");
    assert_eq!(rig.check(Outgoing::Message).await, Ok(()));
}

/// Another device replaces Alice's identity: this one says so until she
/// takes note, and not while a reset runs here.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_identity_replaced_elsewhere_is_said() {
    let pair = Pair::new(true).await;
    let mut rig = pair.start(SendTo::CrossSignedDevices);
    rig.quiet().await;
    let own = pair.alice.user_id().expect("signed in");
    let other = pair
        .server
        .set_up_new_device_for_encryption(&pair.alice, device_id!("OTHER"), vec![])
        .await;
    cross_sign(&other).await;
    learn(&pair.server, &pair.alice, own).await;
    let replaced = async |rig: &mut Rig| match rig.event().await {
        AccountEvent::OwnIdentity { replaced } => replaced,
        said => panic!("the alert is told, not {said:?}"),
    };
    assert!(replaced(&mut rig).await);
    rig.identities.resetting(true);
    assert!(!replaced(&mut rig).await);
    rig.identities.resetting(false);
    assert!(replaced(&mut rig).await);
    rig.identities.note_own().await.expect("the store takes it");
    assert!(!replaced(&mut rig).await);
}
