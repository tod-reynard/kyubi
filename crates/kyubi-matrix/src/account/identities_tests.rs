// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an account says and holds back when an identity changes (D870 to
//! D873), with real cross-signing identities on matrix-sdk's
//! `MatrixMockServer`. Every identifier is synthetic.

use std::sync::Arc;
use std::time::Duration;

use kyubi_core::attachment::{NameMode, Unstrippable};
use kyubi_core::device_trust::DeviceTrust;
use kyubi_core::identity_change::{Answer, Outgoing, Seen};
use kyubi_core::moderation::{History, Warning};
use kyubi_core::person::{BlockAct, Cause};
use matrix_sdk::encryption::LocalTrust;
use matrix_sdk::ruma::events::room::member::RoomMemberEvent;
use matrix_sdk::ruma::events::{AnyStrippedStateEvent, AnySyncStateEvent, StateEventType};
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{RoomId, UserId, device_id, room_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk::test_utils::wiremock::matchers::{method, path_regex};
use matrix_sdk::test_utils::wiremock::{Mock, Request, ResponseTemplate};
use matrix_sdk::{Client, Room};
use matrix_sdk_test::event_factory::EventFactory;
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder};
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::task::JoinHandle;

use super::{Identities, IdentityChange, IdentityNotice, MEMBERS_WAIT, OWED_KEY};
use crate::account::SendTo;
use crate::account::actor::{AccountEvent, Busy, Command, StickerSend};
use crate::account::attachments::AttachmentSend;
use crate::account::broadcast::{BroadcastCommand, BroadcastSend};
use crate::account::crypto::{CryptoError, CryptoOutcome, watch_identities};
use crate::account::edits::{Change, ChangeMessage, Place};
use crate::account::image_packs::{PackImage, Stated};
use crate::account::membership::invitation;
use crate::account::mentions::DraftText;
use crate::account::moderation::{Failure, stopper};
use crate::account::person::{People, PersonCommand, PersonEvent, PersonIn, Verified};
use crate::account::pins::PinCommand;
use crate::account::poll_start::AnswerRef;
use crate::account::polls::{NewPollKind, PollCommand, PollNames};
use crate::account::previews::PreviewKey;
use crate::account::read_only::{HeldBack, ReadOnly};
use crate::account::resend_state::Parts;
use crate::account::room_admin::{EditAnswer, Question, RoomChange, RoomEdit, run_edits};
use crate::account::room_picture::NewPicture;
use crate::account::rows::{Keys, RoomKey, RowKey};
use crate::account::send_as::{SendAs, Target};
use crate::account::state_writes::{Seals, StateError, send_state};
use crate::account::steer::Turns;
use crate::account::threads::{ThreadCommand, ThreadKey};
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

    /// Whether Alice blocks every device of Bob's.
    async fn bob_gets_nothing(&self) -> bool {
        let devices = self.alice.encryption().get_user_devices(self.bob()).await;
        let devices = devices.expect("the store is open");
        assert!(devices.devices().count() > 0);
        devices.devices().all(|device| device.is_blacklisted())
    }

    /// Bob resets his identity, and Alice hears of it.
    async fn bob_resets(&self) {
        cross_sign(&self.bob).await;
        learn(&self.server, &self.alice, self.bob()).await;
    }

    /// The room's state is encrypted from now on, and the homeserver takes
    /// what is sent of it.
    async fn encrypts_state(&self) -> Room {
        let own = self.alice.user_id().expect("signed in").to_owned();
        let on: Raw<AnySyncStateEvent> = serde_json::from_value(json!({
            "type": "m.room.encryption",
            "state_key": "",
            "event_id": "$sealed:hs.test",
            "sender": own,
            "origin_server_ts": 1,
            "content": {
                "algorithm": "m.megolm.v1.aes-sha2",
                "io.element.msc4362.encrypt_state_events": true,
            },
        }))
        .expect("an event");
        let room = JoinedRoomBuilder::new(tea()).add_state_bulk([on]);
        let room = self.server.sync_room(&self.alice, room).await;
        assert!(room.encryption_state().is_state_encrypted());
        let f = EventFactory::new().room(tea());
        let both = [
            f.member(&own).sender(&own).into_raw(),
            f.member(self.bob()).sender(self.bob()).into_raw(),
        ];
        let members = self.server.mock_get_members();
        members.ok(both.into()).mount().await;
        self.takes_state().await;
        room
    }

    /// The homeserver takes the state that is sent to it.
    async fn takes_state(&self) {
        // The room's key goes to Bob's device first.
        for (path, answer) in [
            ("/state/", json!({ "event_id": "$sent" })),
            ("/sendToDevice/", json!({})),
        ] {
            Mock::given(path_regex(path))
                .and(method("PUT"))
                .respond_with(ResponseTemplate::new(200).set_body_json(answer))
                .mount(self.server.server())
                .await;
        }
    }

    /// The homeserver answers a question about the room's state.
    async fn says_of_state(&self, path: &str, answer: ResponseTemplate) {
        Mock::given(path_regex(path))
            .and(method("GET"))
            .respond_with(answer)
            .mount(self.server.server())
            .await;
    }

    /// Alice's account starts following identities, with the room open.
    fn start(&self, send_to: SendTo) -> Rig {
        self.start_in(self.room(), send_to)
    }

    fn start_in(&self, room: Room, send_to: SendTo) -> Rig {
        let (events, received) = mpsc::unbounded_channel();
        let keys = Keys::default();
        let (identities, watch) = Identities::new(
            self.alice.clone(),
            keys.clone(),
            send_to,
            events,
            Arc::clone(&self.key),
            None,
        );
        identities.opened(&room);
        Rig {
            identities,
            keys,
            received,
            task: tokio::spawn(watch.run()),
            room,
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

    /// The gate of Alice's account, which asks these identities.
    fn gate(&self, pair: &Pair) -> ReadOnly {
        let acct = AcctId::new_random();
        ReadOnly::new(pair.alice.clone(), self.keys.clone(), acct, None)
            .with_identities(self.identities.clone())
    }

    async fn check(&self, what: Outgoing) -> Result<(), HeldBack> {
        self.identities.check(what, &self.room).await
    }

    async fn answer(&self, answer: Answer, bob: &UserId, seen: Seen) {
        let done = self.asked(answer, bob, seen).await;
        done.expect("the store takes it");
    }

    /// The user goes on without the verification, and the room has said that
    /// nothing is left to settle.
    async fn goes_on(&mut self, bob: &UserId, seen: Seen) {
        self.answer(Answer::GoOn, bob, seen).await;
        while self.says().await.is_some() {}
    }

    async fn asked(&self, answer: Answer, bob: &UserId, seen: Seen) -> CryptoOutcome {
        let people = vec![(self.keys.user(bob), seen)];
        self.identities.answer(answer, people).await
    }

    /// Waits until everything heard so far was read, and says that nothing
    /// was told since.
    async fn quiet(&mut self) {
        let _checked = self.check(Outgoing::Message).await;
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
    let late = rig.asked(Answer::Dismiss, pair.bob(), first).await;
    assert!(matches!(
        late,
        Err(CryptoError::HeldBack(HeldBack::IdentityMoved))
    ));
    rig.quiet().await;
    // An answer for somebody verified before does not fit either.
    rig.answer(Answer::GoOn, pair.bob(), second).await;
    rig.quiet().await;
    rig.answer(Answer::Dismiss, pair.bob(), second).await;
    assert_eq!(rig.says().await, None);
    // A second press of the same button finds it done.
    rig.answer(Answer::Dismiss, pair.bob(), second).await;
}

/// Somebody verified: what is encrypted is held back under every value of
/// `security.encryption.send_to`, what is not goes on, and a room that is not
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

/// Blocking Bob settles what was said of him, a reset or a broken identity,
/// and opens the room; his device gets no key any more, nor does one of an
/// identity that comes later (D1301).
#[tokio::test(flavor = "multi_thread")]
async fn blocking_settles_the_change() {
    for (verified, change) in [
        (false, IdentityChange::Reset),
        (true, IdentityChange::Broken),
    ] {
        let pair = Pair::new(true).await;
        if verified {
            pair.verify().await;
        }
        let mut rig = pair.start(SendTo::AllDevices);
        rig.quiet().await;
        pair.bob_resets().await;
        let seen = rig.about_bob(change, verified).await;
        assert_eq!(rig.identities.blocks(pair.bob()).await, Some(false));
        let told = rig.identities.owed_changes();
        let people = vec![(rig.keys.user(pair.bob()), seen)];
        rig.identities
            .block(people)
            .await
            .expect("the store is open");
        assert_eq!(rig.says().await, None, "{change:?}");
        assert!(told.has_changed().expect("it runs"));
        assert_eq!(rig.check(Outgoing::Message).await, Ok(()));
        assert_eq!(rig.identities.blocks(pair.bob()).await, Some(true));
        assert!(pair.bob_gets_nothing().await);

        pair.bob_resets().await;
        let _seen = rig.about_bob(IdentityChange::Reset, false).await;
        assert!(pair.bob_gets_nothing().await);
        let bob = rig.keys.user(pair.bob());
        let lifted = rig.identities.block_person(bob, BlockAct::Lift).await;
        lifted.expect("the store is open");
        assert!(!pair.bob_gets_nothing().await);
    }
}

/// An answer about an identity that is no longer Bob's blocks nobody, and
/// one that cannot be stored leaves the warning and the room as they are.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_does_not_come_about_settles_nothing() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    let mut rig = pair.start(SendTo::AllDevices);
    rig.quiet().await;
    pair.bob_resets().await;
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let bob = rig.keys.user(pair.bob());
    let stale = Seen {
        key: seen.key + 1000,
        ..seen
    };
    let moved = rig.identities.block(vec![(bob, stale)]).await;
    assert!(
        matches!(moved, Err(CryptoError::NobodyBlocked)),
        "{moved:?}"
    );
    assert_eq!(rig.identities.blocks(pair.bob()).await, Some(false));
    assert!(!pair.bob_gets_nothing().await);

    let machine = pair.alice.olm_machine_for_testing().await.clone();
    let store = machine.expect("Alice is signed in").store().clone();
    let broken = store.set_custom_value("blocked_users.v1", b"?".to_vec());
    broken.await.expect("the store is open");
    let failed = rig.identities.block(vec![(bob, seen)]).await;
    assert!(
        matches!(failed, Err(CryptoError::Failed { .. })),
        "{failed:?}"
    );
    assert_eq!(rig.identities.blocks(pair.bob()).await, None);
    rig.quiet().await;
    assert_eq!(
        rig.check(Outgoing::Message).await,
        Err(HeldBack::IdentityBroken)
    );
}

/// The user took note of the change and then answered the same notice with a
/// block, before it went: nobody is blocked, and that is what they are told.
/// So they are where nothing is known of the person. Of two people the one who
/// stands as shown is blocked, and the answer says that it is not both.
#[tokio::test(flavor = "multi_thread")]
async fn a_block_that_comes_too_late_is_not_said_to_be_set() {
    let pair = Pair::new(true).await;
    let mut rig = pair.start(SendTo::AllDevices);
    rig.quiet().await;
    pair.bob_resets().await;
    let seen = rig.about_bob(IdentityChange::Reset, false).await;
    let bob = rig.keys.user(pair.bob());
    let stranger = rig.keys.user(ruma::user_id!("@nobody:example.org"));
    rig.answer(Answer::Dismiss, pair.bob(), seen).await;
    for who in [bob, stranger] {
        let late = rig.identities.block(vec![(who, seen)]).await;
        assert!(matches!(late, Err(CryptoError::NobodyBlocked)), "{late:?}");
    }
    assert_eq!(rig.identities.blocks(pair.bob()).await, Some(false));
    assert!(!pair.bob_gets_nothing().await);
    assert_eq!(rig.says().await, None);

    pair.bob_resets().await;
    let seen = rig.about_bob(IdentityChange::Reset, false).await;
    let both = vec![(stranger, seen), (bob, seen)];
    let part = rig.identities.block(both).await;
    assert!(matches!(part, Err(CryptoError::BlockedInPart)), "{part:?}");
    assert_eq!(rig.identities.blocks(pair.bob()).await, Some(true));
}

/// Another identity of Bob's that came in while the block was stored is not
/// settled with it: the user was not shown that one.
#[tokio::test(flavor = "multi_thread")]
async fn an_identity_that_comes_in_during_the_block_is_not_settled() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    let mut rig = pair.start(SendTo::AllDevices);
    rig.quiet().await;
    pair.bob_resets().await;
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    pair.bob_resets().await;
    let settled = rig.identities.settle_blocked(pair.bob(), seen).await;
    assert!(
        matches!(settled, Err(CryptoError::HeldBack(HeldBack::IdentityMoved))),
        "{settled:?}"
    );
    let now = rig.about_bob(IdentityChange::Broken, true).await;
    assert_ne!(now, seen);
    let settled = rig.identities.settle_blocked(pair.bob(), now).await;
    settled.expect("it is the one shown");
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
    assert!(matches!(
        refused.await,
        Err(CryptoError::HeldBack(HeldBack::IdentityMoved))
    ));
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

/// While a verification of Bob is owed his profile says that he has to be
/// verified again, though the SDK does not any more, and his new device is
/// not vouched for (D1300). Going on without ends that.
#[tokio::test(flavor = "multi_thread")]
async fn a_person_whose_verification_is_owed_is_not_trusted_again() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    let mut rig = pair.start(SendTo::AllDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let (events, mut received) = mpsc::unbounded_channel();
    let mut people = People::new(
        pair.alice.clone(),
        rig.keys.clone(),
        events,
        Busy::default(),
        SendTo::AllDevices,
    )
    .with_identities(rig.identities.clone());
    let person = PersonIn {
        room: rig.keys.room(tea()),
        user: rig.keys.user(pair.bob()),
    };
    let cause = Cause::Restored;
    people.command(PersonCommand::Open { person, cause });
    let mut read = async |wanted: Verified| {
        let read = async {
            loop {
                let event = received.recv().await.expect("he is followed");
                if let AccountEvent::Person(PersonEvent::Read {
                    details: Some(read),
                    ..
                }) = event
                    && read.verified == wanted
                {
                    return read.devices[0].trust;
                }
            }
        };
        let read = tokio::time::timeout(Duration::from_secs(20), read).await;
        read.expect("a reading in time")
    };
    assert_eq!(read(Verified::Changed).await, DeviceTrust::OwnerChanged);
    let asked = rig.identities.before_verifying(pair.bob(), None);
    asked.await.expect("the store takes it");
    // Opened anew, so that it is read after the SDK took it back.
    people.command(PersonCommand::Open { person, cause });
    let first = read(Verified::Changed).await;
    assert_eq!(first, DeviceTrust::OwnerChanged);
    rig.answer(Answer::GoOn, pair.bob(), seen).await;
    assert_eq!(read(Verified::No).await, DeviceTrust::Signed);
    people.stop().await;
}

/// The profile says that Bob is blocked as soon as he is, also where his
/// device was blocked before and nothing else changes, and again when he no
/// longer is (D1301).
#[tokio::test(flavor = "multi_thread")]
async fn a_profile_says_that_the_person_is_blocked() {
    let pair = Pair::new(true).await;
    let rig = pair.start(SendTo::AllDevices);
    let bobs = pair.alice.encryption().get_user_devices(pair.bob()).await;
    for device in bobs.expect("the store is open").devices() {
        let blocked = device.set_local_trust(LocalTrust::BlackListed).await;
        blocked.expect("the store is open");
    }
    let (events, mut received) = mpsc::unbounded_channel();
    let mut people = People::new(
        pair.alice.clone(),
        rig.keys.clone(),
        events,
        Busy::default(),
        SendTo::AllDevices,
    )
    .with_identities(rig.identities.clone());
    let user = rig.keys.user(pair.bob());
    let room = rig.keys.room(tea());
    people.command(PersonCommand::Open {
        person: PersonIn { room, user },
        cause: Cause::Restored,
    });
    let mut read = async |blocked: bool, trust: DeviceTrust| {
        let read = async {
            loop {
                let event = received.recv().await.expect("he is followed");
                if let AccountEvent::Person(PersonEvent::Read {
                    details: Some(read),
                    ..
                }) = event
                    && read.blocked == Some(blocked)
                    && read.devices[0].trust == trust
                {
                    return;
                }
            }
        };
        let read = tokio::time::timeout(Duration::from_secs(20), read).await;
        read.expect("a reading in time");
    };
    read(false, DeviceTrust::Blocked).await;
    for (act, blocked, trust) in [
        (BlockAct::Set, true, DeviceTrust::Blocked),
        (BlockAct::Lift, false, DeviceTrust::Signed),
    ] {
        let done = rig.identities.block_person(user, act).await;
        done.expect("the store is open");
        read(blocked, trust).await;
    }
    people.stop().await;
}

/// An invitation from Bob says that his identity changed while his new
/// verification is only asked for, and is told to be read again when that
/// ends (B1665).
#[tokio::test(flavor = "multi_thread")]
async fn an_invitation_warns_while_the_verification_is_owed() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    let house = room_id!("!house:hs.test");
    let own = pair.alice.user_id().expect("signed in");
    let invite: Raw<AnyStrippedStateEvent> = serde_json::from_value(json!({
        "type": "m.room.member",
        "state_key": own,
        "sender": pair.bob(),
        "content": { "membership": "invite" },
    }))
    .expect("an event");
    let invited = InvitedRoomBuilder::new(house).add_state_event(invite);
    pair.server.sync_room(&pair.alice, invited).await;
    let mut rig = pair.start(SendTo::AllDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let says = async || {
        let room = rig.keys.room(house);
        let read = invitation(&pair.alice, &rig.keys, Some(&rig.identities), room);
        read.await.expect("she is invited").verified
    };
    assert_eq!(says().await, Verified::Changed);
    let asked = rig.identities.before_verifying(pair.bob(), None);
    asked.await.expect("the store takes it");
    assert_eq!(says().await, Verified::Changed);

    let (events, mut told) = mpsc::unbounded_channel();
    let watch = watch_identities(pair.alice.clone(), Some(&rig.identities), events);
    let watch = tokio::spawn(watch);
    rig.answer(Answer::GoOn, pair.bob(), seen).await;
    let heard = tokio::time::timeout(Duration::from_secs(20), told.recv()).await;
    assert!(matches!(heard, Ok(Some(AccountEvent::Identities))));
    assert_eq!(says().await, Verified::No);
    watch.abort();
}

/// What is owed is told to who asks for it, each time it changes.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_of_what_is_owed_is_told() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    let mut rig = pair.start(SendTo::AllDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let mut told = rig.identities.owed_changes();
    let asked = rig.identities.before_verifying(pair.bob(), None);
    asked.await.expect("the store takes it");
    assert!(told.has_changed().expect("it runs"));
    told.mark_unchanged();
    rig.answer(Answer::GoOn, pair.bob(), seen).await;
    assert!(told.has_changed().expect("it runs"));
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
    let first = replaced(&mut rig).await.expect("it is said");
    rig.identities.resetting(true);
    assert_eq!(replaced(&mut rig).await, None);
    rig.identities.resetting(false);
    assert_eq!(replaced(&mut rig).await, Some(first));

    // Taking note of the first replacement says nothing of a second one.
    cross_sign(&other).await;
    learn(&pair.server, &pair.alice, own).await;
    let second = replaced(&mut rig).await.expect("it is said again");
    assert_ne!(first, second);
    let late = rig.identities.note_own(first).await;
    assert!(matches!(
        late,
        Err(CryptoError::HeldBack(HeldBack::IdentityMoved))
    ));
    let noted = rig.identities.note_own(second).await;
    noted.expect("the store takes it");
    assert_eq!(replaced(&mut rig).await, None);
}

/// A record of what is owed that does not open is not read as none: it was
/// all that held the room back.
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_record_of_what_is_owed_holds_back() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    let mut rig = pair.start(SendTo::AllDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let asked = rig.identities.before_verifying(pair.bob(), Some(seen));
    asked.await.expect("the store takes it");
    drop(rig);
    let store = pair.alice.state_store();
    let sealed = store.get_custom_value(OWED_KEY).await;
    let mut sealed = sealed.expect("the store is open").expect("written");
    if let Some(last) = sealed.last_mut() {
        *last ^= 1;
    }
    let written = store.set_custom_value(OWED_KEY, sealed).await;
    written.expect("the store takes it");
    let rig = pair.start(SendTo::AllDevices);
    let refused = Err(HeldBack::IdentityUnread);
    assert_eq!(rig.check(Outgoing::Message).await, refused);
    assert_eq!(rig.check(Outgoing::Message).await, refused);
    assert_eq!(rig.check(Outgoing::Reaction).await, Ok(()));
}

/// Where the user's press reads a changed identity before the task does,
/// the room is told all the same.
#[tokio::test(flavor = "multi_thread")]
async fn what_a_press_reads_first_is_said_too() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    let mut rig = pair.start(SendTo::CrossSignedDevices);
    rig.quiet().await;
    // The turn goes round in the order it was asked for.
    let identities = rig.identities.clone();
    let turn = identities.turn.lock().await;
    let press = tokio::spawn({
        let (identities, bob) = (rig.identities.clone(), pair.bob().to_owned());
        async move { identities.before_verifying(&bob, None).await }
    });
    tokio::time::sleep(Duration::from_millis(100)).await;
    pair.bob_resets().await;
    drop(turn);
    let pressed = press.await.expect("no panic");
    pressed.expect("the store takes it");
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
}

/// The SDK says nothing of an identity it had stored before it followed
/// the person. The room's members are read all the same, as it is opened
/// and as something is sent there.
#[tokio::test(flavor = "multi_thread")]
async fn a_member_the_sdk_never_told_of_is_read() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    let mut rig = pair.start(SendTo::AllDevices);
    rig.quiet().await;
    pair.bob_resets().await;
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
    let forget = |rig: &Rig| {
        let mut state = rig.identities.state();
        state.people.clear();
        state.read.clear();
        state.rooms.clear();
    };
    forget(&rig);
    assert_eq!(
        rig.check(Outgoing::Message).await,
        Err(HeldBack::IdentityBroken)
    );
    forget(&rig);
    rig.identities.shown(&rig.room);
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
    forget(&rig);
    rig.identities.opened(&rig.room);
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
}

/// A room that is shown before its account's turn asks for none of its
/// members, though somebody is warned of (D333, B1452).
#[tokio::test(flavor = "multi_thread")]
async fn a_room_shown_before_its_turn_asks_for_no_members() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    let mut rig = pair.start(SendTo::AllDevices);
    rig.quiet().await;
    pair.bob_resets().await;
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;

    let coffee = room_id!("!coffee:hs.test");
    let own = pair.alice.user_id().expect("signed in");
    let f = EventFactory::new().room(coffee).sender(own);
    let room = JoinedRoomBuilder::new(coffee)
        .add_state_event(f.member(own))
        .add_state_event(f.room_encryption());
    pair.server.sync_room(&pair.alice, room).await;
    let asked = async || {
        let requests = pair.server.server().received_requests().await;
        let requests = requests.unwrap_or_default();
        let members =
            |r: &&Request| r.url.path().contains("coffee") && r.url.path().ends_with("/members");
        requests.iter().filter(members).count()
    };
    let room = pair.alice.get_room(coffee).expect("Alice is in it");
    rig.identities.shown(&room);
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(asked().await, 0);
    rig.identities.opened(&room);
    tokio::time::timeout(Duration::from_secs(10), async {
        while asked().await == 0 {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .expect("its turn came");
}

/// The members of a room, which the homeserver gives slowly, are asked for
/// once, however many messages wait for them. The first is refused for
/// that, and nobody else's room for longer. Once they are there the room
/// says why it holds back.
#[tokio::test(flavor = "multi_thread")]
async fn slow_members_are_waited_for_once() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    let mut rig = pair.start(SendTo::AllDevices);
    rig.quiet().await;
    pair.bob_resets().await;
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
    drop(rig);

    let coffee = room_id!("!coffee:hs.test");
    let own = pair.alice.user_id().expect("signed in");
    let f = EventFactory::new().room(coffee).sender(own);
    let room = JoinedRoomBuilder::new(coffee)
        .add_state_event(f.member(own))
        .add_state_event(f.room_encryption());
    pair.server.sync_room(&pair.alice, room).await;
    let members = vec![
        f.member(own).into_raw::<RoomMemberEvent>(),
        f.member(pair.bob()).sender(pair.bob()).into_raw(),
    ];
    let slow = ResponseTemplate::new(200)
        .set_body_json(json!({ "chunk": members }))
        .set_delay(MEMBERS_WAIT + Duration::from_secs(2));
    Mock::given(method("GET"))
        .and(path_regex(r"/rooms/.*coffee.*/members"))
        .respond_with(slow)
        .expect(1)
        .mount(pair.server.server())
        .await;
    let room = pair.alice.get_room(coffee).expect("Alice is in it");
    let mut rig = pair.start_in(room, SendTo::AllDevices);
    assert_eq!(
        rig.check(Outgoing::Message).await,
        Err(HeldBack::IdentityUnread)
    );
    assert_eq!(
        rig.check(Outgoing::Message).await,
        Err(HeldBack::IdentityBroken)
    );
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
}

/// The gate every command of the window passes asks for each of them:
/// what is encrypted is refused while Bob's identity is broken, and what is
/// not goes on (CK-4).
#[tokio::test(flavor = "multi_thread")]
async fn the_gate_refuses_what_is_encrypted() {
    let pair = Pair::new(true).await;
    pair.verify().await;
    pair.bob_resets().await;
    let mut rig = pair.start(SendTo::AllDevices);
    let _seen = rig.about_bob(IdentityChange::Broken, true).await;
    let acct = AcctId::new_random();
    let gate = ReadOnly::new(pair.alice.clone(), rig.keys.clone(), acct, None)
        .with_identities(rig.identities.clone());
    let commands = commands(acct, rig.keys.room(tea()));
    for (name, held, command) in commands {
        let admitted = gate.admit(command, |_| None).await.is_some();
        assert_eq!(admitted, !held, "{name}");
    }
}

/// What leaves encrypted of a room's state is held back as a message is, and
/// what leaves in the clear goes on. Once the user goes on without the
/// verification, all of it goes (D1097, B1425).
#[tokio::test(flavor = "multi_thread")]
async fn a_state_that_leaves_encrypted_is_held_back() {
    let pair = Pair::new(true).await;
    let server = &pair.server;
    let room = pair.encrypts_state().await;
    pair.verify().await;
    pair.bob_resets().await;
    // The one value under which the SDK holds nothing back by itself.
    let mut rig = pair.start(SendTo::AllDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let gate = rig.gate(&pair);
    let sends = async |kind: StateEventType, content: Value| {
        let content = Raw::new(&content).expect("JSON").cast_unchecked();
        let seals = Seals {
            on: true,
            gate: &gate,
        };
        send_state(&room, (&kind, ""), content, seals, None).await
    };
    for (kind, content) in [
        (StateEventType::RoomName, json!({ "name": "Tea" })),
        (StateEventType::RoomTopic, json!({ "topic": "Leaves" })),
        (StateEventType::RoomPinnedEvents, json!({ "pinned": [] })),
    ] {
        let held = sends(kind.clone(), content).await;
        assert!(
            matches!(held, Err(StateError::HeldBack(HeldBack::IdentityBroken))),
            "{kind}: {held:?}"
        );
    }
    let levels = json!({ "users_default": 0 });
    let plain = sends(StateEventType::RoomPowerLevels, levels).await;
    plain.expect("a homeserver acts on it, so it leaves in the clear");
    assert_eq!(states(server).await, ["m.room.power_levels"]);

    rig.goes_on(pair.bob(), seen).await;
    let name = sends(StateEventType::RoomName, json!({ "name": "Tea" })).await;
    name.expect("nothing holds it back");
    assert_eq!(
        states(server).await,
        ["m.room.power_levels", "m.room.encrypted"]
    );
}

/// Encrypting a room's name and topic can't be taken back, and they go out
/// again right after it. While they would be held back nothing is changed and
/// nothing asked, in a dry run and in a room that encrypts nothing yet too
/// (D1144, Q1346).
#[tokio::test(flavor = "multi_thread")]
async fn a_name_is_not_to_be_encrypted_while_it_would_be_held_back() {
    for encrypted in [true, false] {
        let pair = Pair::new(encrypted).await;
        let own = pair.alice.user_id().expect("signed in");
        let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
        let levels = json!({ "users": { own.to_string(): 100 } });
        pair.says_of_state(r"/state/m\.room\.power_levels/", ok(levels))
            .await;
        let now = if encrypted {
            ok(json!({ "algorithm": "m.megolm.v1.aes-sha2" }))
        } else {
            let none = json!({ "errcode": "M_NOT_FOUND", "error": "none" });
            ResponseTemplate::new(404).set_body_json(none)
        };
        pair.says_of_state(r"/state/m\.room\.encryption/", now)
            .await;
        let history = json!({ "history_visibility": "shared" });
        pair.says_of_state(r"/state/m\.room\.history_visibility/", ok(history))
            .await;
        let name = json!([{
            "type": "m.room.name",
            "state_key": "",
            "event_id": "$name:hs.test",
            "room_id": tea(),
            "sender": own,
            "origin_server_ts": 2,
            "content": { "name": "Tea" },
        }]);
        pair.says_of_state("/state$", ok(name)).await;
        pair.takes_state().await;
        let f = EventFactory::new().room(tea());
        let both = [
            f.member(own).sender(own).into_raw(),
            f.member(pair.bob()).sender(pair.bob()).into_raw(),
        ];
        let members = pair.server.mock_get_members();
        members.ok(both.into()).mount().await;
        pair.verify().await;
        pair.bob_resets().await;
        let mut rig = pair.start(SendTo::AllDevices);
        let question = Question::Setting(Warning::CannotUndo);

        let held = EditAnswer::Failed(Failure::HeldBack(HeldBack::IdentityBroken));
        for (agreed, dry) in [(None, true), (None, false), (Some(&question), false)] {
            let answers = turned_on(&pair, &rig, agreed, dry).await;
            assert_eq!(answers[0], held, "encrypted {encrypted}, dry {dry}");
            // What was to be saved with it doesn't go out alone.
            let other = if dry { &EditAnswer::Ready } else { &held };
            assert_eq!(&answers[1], other, "encrypted {encrypted}, dry {dry}");
        }
        assert_eq!(states(&pair.server).await, [""; 0]);
        if !encrypted {
            continue;
        }

        let seen = rig.about_bob(IdentityChange::Broken, true).await;
        rig.goes_on(pair.bob(), seen).await;
        let asks = turned_on(&pair, &rig, None, true).await;
        assert_eq!(asks[0], EditAnswer::Asks(question.clone()));
        let answers = turned_on(&pair, &rig, Some(&question), false).await;
        assert_eq!(answers, [EditAnswer::Done, EditAnswer::Done]);
        assert_eq!(
            states(&pair.server).await,
            [
                "m.room.encryption",
                "m.room.encrypted",
                "m.room.history_visibility"
            ]
        );
    }
}

/// What comes of encrypting the name and the topic of `!tea`, and of another
/// change that is saved with it.
async fn turned_on(
    pair: &Pair,
    rig: &Rig,
    agreed: Option<&Question>,
    dry: bool,
) -> Vec<EditAnswer> {
    let room = rig.keys.room(tea());
    let edits = [
        (RoomEdit::EncryptState, agreed.cloned()),
        (RoomEdit::History(History::Joined), None),
    ];
    let changes = edits.map(|(edit, agreed)| RoomChange { room, edit, agreed });
    let (answers, mut heard) = mpsc::unbounded_channel();
    let (_stopper, stop) = stopper();
    let gate = rig.gate(pair);
    run_edits(&pair.alice, &rig.keys, &gate, &changes, dry, stop, &answers).await;
    drop(answers);
    let mut all = Vec::new();
    while let Some((_, answer)) = heard.recv().await {
        all.push(answer);
    }
    all
}

/// An upload can't be taken back. So while the event that is to name a
/// room's new picture would be held back, the picture is not uploaded, and
/// once it goes out, it goes encrypted (D1264).
#[tokio::test(flavor = "multi_thread")]
async fn a_picture_is_not_uploaded_while_its_event_would_be_held_back() {
    let pair = Pair::new(true).await;
    let server = &pair.server;
    let _room = pair.encrypts_state().await;
    let own = pair.alice.user_id().expect("signed in");
    let ok = |body: Value| ResponseTemplate::new(200).set_body_json(body);
    let none = json!({ "errcode": "M_NOT_FOUND", "error": "none" });
    for (path, answer) in [
        (
            "/state/m\\.room\\.power_levels/",
            ok(json!({ "users": { own.to_string(): 100 } })),
        ),
        ("/state$", ok(json!([]))),
        (
            "/state/m\\.room\\.avatar/",
            ResponseTemplate::new(404).set_body_json(none),
        ),
        ("/media/config$", ok(json!({ "m.upload.size": 1_000_000 }))),
    ] {
        pair.says_of_state(path, answer).await;
    }
    Mock::given(path_regex("/_matrix/media/[^/]+/upload"))
        .respond_with(ok(json!({ "content_uri": "mxc://a.example/new" })))
        .mount(server.server())
        .await;
    pair.verify().await;
    pair.bob_resets().await;
    let mut rig = pair.start(SendTo::AllDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;

    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbaImage::from_pixel(8, 8, image::Rgba([30, 120, 60, 255]))
        .write_to(&mut png, image::ImageFormat::Png)
        .expect("a picture");
    let settings = kyubi_media::Settings {
        strip: true,
        original_quality: false,
        unstrippable: Unstrippable::Refuse,
        max_dimension: 1024,
        jpeg_quality: 85,
    };
    let item = kyubi_media::Prepared::new(png.into_inner(), &settings).expect("clean");
    let picture = NewPicture::new(AcctId::new_random(), item);
    let edit = async |rig: &Rig| {
        let changes = [RoomChange {
            room: rig.keys.room(tea()),
            edit: RoomEdit::Picture(Some(picture.clone())),
            agreed: None,
        }];
        let (answers, mut heard) = mpsc::unbounded_channel();
        let (_stopper, stop) = stopper();
        let gate = rig.gate(&pair);
        run_edits(
            &pair.alice,
            &rig.keys,
            &gate,
            &changes,
            false,
            stop,
            &answers,
        )
        .await;
        heard.recv().await.expect("an answer").1
    };
    let uploads = async || {
        let requests = server.server().received_requests().await;
        let requests = requests.expect("they are kept");
        let media = |path: &str| path.starts_with("/_matrix/media/");
        requests.iter().filter(|r| media(r.url.path())).count()
    };
    let held = EditAnswer::Failed(Failure::HeldBack(HeldBack::IdentityBroken));
    assert_eq!(edit(&rig).await, held);
    assert_eq!(uploads().await, 0);
    assert_eq!(states(server).await, [""; 0]);

    rig.goes_on(pair.bob(), seen).await;
    assert_eq!(edit(&rig).await, EditAnswer::Done);
    assert_eq!(uploads().await, 1);
    assert_eq!(states(server).await, ["m.room.encrypted"]);
}

/// Whoever the user has invited waits for the room's state for as long as it
/// is held back, however many tries that takes: a reaction, which is not held
/// back, counts as a message there. It goes once the user has settled it.
#[tokio::test(flavor = "multi_thread")]
async fn who_waits_for_the_state_outlasts_what_holds_it_back() {
    let pair = Pair::new(true).await;
    let server = &pair.server;
    let _room = pair.encrypts_state().await;
    let own = pair.alice.user_id().expect("signed in").to_owned();
    let name = json!([{
        "type": "m.room.name",
        "state_key": "",
        "event_id": "$name:hs.test",
        "room_id": tea(),
        "sender": own.clone(),
        "origin_server_ts": 2,
        "content": { "name": "Tea" },
    }]);
    let levels = json!({ "users": { own.to_string(): 100 } });
    for (path, answer) in [
        ("/state/m\\.room\\.member/", json!({ "membership": "join" })),
        ("/state/m\\.room\\.power_levels/", levels),
        ("/state$", name),
    ] {
        Mock::given(path_regex(path))
            .and(method("GET"))
            .respond_with(ResponseTemplate::new(200).set_body_json(answer))
            .mount(server.server())
            .await;
    }
    pair.verify().await;
    pair.bob_resets().await;
    let mut rig = pair.start(SendTo::AllDevices);
    let seen = rig.about_bob(IdentityChange::Broken, true).await;
    let (events, _received) = mpsc::unbounded_channel();
    let parts = Parts {
        client: pair.alice.clone(),
        keys: rig.keys.clone(),
        read_only: rig.gate(&pair),
        turns: Turns::default(),
        events,
    };
    let keys = rig.keys.clone();
    let sealed = keys.sealed_state();
    sealed.wait_for(tea(), pair.bob().to_owned());
    let mut failed = 0;
    for _ in 0..5 {
        parts.catch_up(tea(), &mut failed).await;
    }
    assert!(sealed.waiting(tea()).contains(pair.bob()));
    assert_eq!(states(server).await, [""; 0]);

    rig.goes_on(pair.bob(), seen).await;
    parts.catch_up(tea(), &mut failed).await;
    assert_eq!(states(server).await, ["m.room.encrypted"]);
    assert_eq!(sealed.waiting(tea()).len(), 0);
}

/// The types of the states that were sent, in their order.
async fn states(server: &MatrixMockServer) -> Vec<String> {
    let requests = server.server().received_requests().await;
    let requests = requests.expect("they are kept").into_iter();
    let sent = requests.filter(|request| request.method.as_str() == "PUT");
    let kinds = sent.filter_map(|request| {
        let (_, state) = request.url.path().split_once("/state/")?;
        state.split('/').next().map(str::to_owned)
    });
    kinds.collect()
}

/// Every kind of thing a command sends into `room`, by name, and whether
/// it is encrypted there.
fn commands(acct: AcctId, room: RoomKey) -> Vec<(&'static str, bool, Command)> {
    let send_as = SendAs::new(acct);
    let target = Target { acct, room };
    let row = RowKey(1);
    let names = PollNames::Unstable;
    let body = || DraftText::from("hello");
    let change = |change| {
        Command::ChangeMessage(ChangeMessage {
            send_as,
            target,
            place: Place {
                room,
                thread: None,
                row,
            },
            change,
            done: oneshot::channel().0,
        })
    };
    let edit = Change::Edit {
        text: "hello".into(),
        markdown: false,
    };
    let delete = Change::Delete {
        confirmed: true,
        unsent: false,
        reason: None,
    };
    let sticker = PackImage {
        uri: "mxc://hs.test/nap".into(),
        picture: PreviewKey(1),
        shortcode: "nap".into(),
        description: "a nap".into(),
        emoji: false,
        sticker: true,
        stated: Stated::default(),
    };
    vec![
        (
            "text",
            true,
            Command::SendText {
                send_as,
                room,
                body: body(),
                done: oneshot::channel().0,
            },
        ),
        (
            "attachment",
            true,
            Command::SendAttachment {
                send_as,
                room,
                target,
                thread: None,
                answers: None,
                notify: true,
                confirmed: true,
                send: AttachmentSend {
                    item: 1,
                    caption: None,
                    name: NameMode::Neutral,
                    confirmed: Vec::new(),
                },
                done: oneshot::channel().0,
            },
        ),
        (
            "reply",
            true,
            Command::SendReply {
                send_as,
                room,
                thread: None,
                row,
                target,
                body: body(),
                notify: true,
                confirmed: true,
                done: oneshot::channel().0,
            },
        ),
        (
            "thread reply",
            true,
            Command::Threads(ThreadCommand::Send {
                send_as,
                target,
                room,
                thread: ThreadKey(1),
                body: body(),
                confirmed: true,
                done: oneshot::channel().0,
            }),
        ),
        (
            "message to several rooms",
            true,
            Command::Broadcast(BroadcastCommand::Send(BroadcastSend {
                send_as,
                room,
                thread: None,
                body: body(),
                again: false,
                file: None,
                done: oneshot::channel().0,
            })),
        ),
        (
            "sticker",
            true,
            Command::SendSticker(StickerSend {
                send_as,
                room,
                target,
                thread: None,
                answers: None,
                image: Box::new(sticker),
                notify: true,
                confirmed: true,
                done: oneshot::channel().0,
            }),
        ),
        ("edit", true, change(edit)),
        ("sending again", true, change(Change::SendAgain { held: 1 })),
        ("deletion", false, change(delete)),
        (
            "poll",
            true,
            Command::Polls(PollCommand::Create {
                send_as,
                room,
                names,
                question: body().text,
                answers: vec![body().text],
                kind: NewPollKind::Disclosed,
                max_selections: 1,
                done: oneshot::channel().0,
            }),
        ),
        (
            "vote",
            true,
            Command::Polls(PollCommand::Respond {
                send_as,
                target,
                room,
                thread: None,
                row,
                names,
                answer: AnswerRef::Number(1),
                done: oneshot::channel().0,
            }),
        ),
        (
            "end of a poll",
            true,
            Command::Polls(PollCommand::End {
                send_as,
                target,
                room,
                thread: None,
                row,
                names,
                done: oneshot::channel().0,
            }),
        ),
        (
            "reaction",
            false,
            Command::React {
                send_as,
                room,
                thread: None,
                row,
                target,
                key: "+".to_owned(),
                confirmed: true,
                done: oneshot::channel().0,
            },
        ),
        (
            "pin",
            false,
            Command::Pins(PinCommand::Pin {
                room,
                rows: vec![row],
                confirmed: true,
                done: oneshot::channel().0,
            }),
        ),
    ]
}
