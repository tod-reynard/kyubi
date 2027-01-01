// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! An independent test of the media rules (D77; what bug B61 asks for),
//! written on 2026-12-23 by neither Verus role and without the
//! specification, though its writer had read this module's code and the doc
//! comment of the core's `media_loads`. The reference ([`resolved`] and
//! [`loads`]) is written from these sentences:
//!
//! - the Matrix specification's two, as bug B61 gives them: the room's value
//!   is used when the event defines the property, and "Clients MUST treat any
//!   unrecognised value for either property as `off`";
//! - configuration.md, `m.media_preview_config`: "the room event's value,
//!   else the global event's, else `on`", from both the stable and the
//!   unstable event; "`off` means `never`; `private` means `never` unless the
//!   room is private by the spec's join-rule test; `on` imposes nothing.
//!   `invite_avatars = off` means no avatar loads for an invite";
//! - privacy-and-security.md, `privacy.media.autoload`: with `joined`, media
//!   waits "until the user joins or clicks", "a click always loads the item",
//!   and `autoload_other_servers` off "holds back what other servers than the
//!   account's own host until it is clicked".
//!
//! Two readings are not in those sentences: an event that could not be read
//! is `off` (Q630, open; its recommendation), and of one place's two events
//! the stable one is asked first, for each property on its own.
//!
//! Random events of every JSON type are put in the store of a client and
//! read back by [`MediaGate`], as avatars and previews read them, through
//! matrix-sdk, ruma's `Raw` and `serde_json`. They are written to the store
//! and not synced, since matrix-sdk drops some of them on the way (bug
//! B270). An error of the store itself is not made here.

use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{OwnedMxcUri, OwnedRoomId, RoomId};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_base::StateChanges;
use matrix_sdk_test::{InvitedRoomBuilder, JoinedRoomBuilder, LeftRoomBuilder};
use serde_json::json;

use super::*;

const KINDS: [&str; 2] = [
    "m.media_preview_config",
    "io.element.msc4278.media_preview_config",
];

/// A fixed-seed generator (`SplitMix64`), so every run sees the same events.
struct Seeded(u64);

impl Seeded {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^= z >> 31;
        usize::try_from(z % n as u64).expect("below n")
    }

    fn pick<T: Clone>(&mut self, of: &[T]) -> T {
        of[self.below(of.len())].clone()
    }

    /// A property's value: a known text half of the time, else any JSON.
    fn value(&mut self) -> Value {
        if self.below(2) == 0 {
            return json!(self.pick(&["on", "on", "private", "off"]));
        }
        self.pick(&[
            json!(null),
            json!(true),
            json!(false),
            json!(0),
            json!(1.5),
            json!(""),
            json!("ON"),
            json!(" on"),
            json!("invite"),
            json!([]),
            json!(["on"]),
            json!({ "media_previews": "on", "invite_avatars": "on" }),
        ])
    }

    /// An event but for its type; `None` for one that is not there.
    fn event(&mut self) -> Option<Value> {
        match self.below(12) {
            0..5 => None,
            // One that cannot be read: no content, or content that is no
            // object.
            5 => Some(self.pick(&[
                json!({}),
                json!({ "content": null }),
                json!({ "content": "on" }),
                json!({ "content": ["on"] }),
                json!({ "content": 1 }),
            ])),
            _ => {
                let mut content = Map::new();
                for name in ["media_previews", "invite_avatars", "Media_Previews"] {
                    if self.below(2) == 0 {
                        content.insert(name.to_owned(), self.value());
                    }
                }
                Some(json!({ "content": content }))
            }
        }
    }
}

/// The reference for the property `name`, whose recognised values are
/// `known`: the first event that defines it decides, and `on` where none does.
fn resolved(events: [&Option<Value>; 4], name: &str, known: &[&'static str]) -> &'static str {
    for event in events.into_iter().flatten() {
        let Some(content) = event.get("content").and_then(Value::as_object) else {
            return "off";
        };
        if let Some(value) = content.get(name) {
            let same = known.iter().find(|text| *value == json!(text));
            return same.copied().unwrap_or("off");
        }
    }
    "on"
}

/// One room of the account, its events and its settings.
#[derive(Debug)]
struct Place {
    id: OwnedRoomId,
    membership: &'static str,
    /// `None` for a room whose join rule the account does not know.
    join_rule: Option<&'static str>,
    events: [Option<Value>; 2],
    autoload: &'static str,
    other_servers: bool,
}

/// The reference for one item that nobody clicked.
fn loads(place: &Place, previews: &str, invites: &str, avatar: bool, own_server: bool) -> bool {
    let private = ["invite", "knock", "restricted", "knock_restricted"];
    let allowed = match previews {
        "on" => true,
        "private" => place.join_rule.is_some_and(|rule| private.contains(&rule)),
        _ => false,
    };
    let here = match place.autoload {
        "all" => !(avatar && place.membership == "invite" && invites == "off"),
        "joined" => place.membership == "join",
        _ => false,
    };
    allowed && here && (own_server || place.other_servers)
}

fn place(random: &mut Seeded, index: usize) -> Place {
    let membership = random.pick(&["join", "join", "join", "invite", "invite", "leave"]);
    // Nothing is known of an account's own events of a room it is invited to.
    let events = match membership {
        "invite" => [None, None],
        _ => [random.event(), random.event()],
    };
    let rules = ["invite", "knock", "restricted", "knock_restricted"];
    let join_rule = match random.below(3) {
        0 => random.pick(&[Some("public"), Some("private"), Some("test.other"), None]),
        _ => Some(random.pick(&rules)),
    };
    Place {
        id: RoomId::parse(format!("!room{index}:hs.test")).expect("a room ID"),
        membership,
        join_rule,
        events,
        autoload: random.pick(&["joined", "joined", "all", "all", "never"]),
        other_servers: random.below(3) != 0,
    }
}

/// A settings route that answers the two media settings of `place`.
fn settings(place: &Place) -> RoomSettingsLookups {
    let (autoload, other_servers) = (json!(place.autoload), json!(place.other_servers));
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            if let Some(lookup) = request.into_lookup() {
                let answer = lookup.keys.iter().map(|key| match key.as_str() {
                    "privacy.media.autoload" => Some(autoload.clone()),
                    "privacy.media.autoload_other_servers" => Some(other_servers.clone()),
                    _ => None,
                });
                let answer = answer.collect();
                let _answered = lookup.reply.send(answer);
            }
        }
    });
    route
}

/// A client of `server` that knows `places`, with their events and the
/// account's `global` ones in its store.
async fn client(
    server: &MatrixMockServer,
    places: &[Place],
    global: &[Option<Value>; 2],
) -> Client {
    fn raw<T>(value: &Value) -> Raw<T> {
        Raw::new(value).expect("JSON").cast_unchecked()
    }
    fn typed<T>(event: Option<&Value>, kind: &str) -> Option<Raw<T>> {
        let mut event = event?.clone();
        event["type"] = json!(kind);
        Some(raw(&event))
    }
    let client = server.client_builder().build().await;
    let sync = server.mock_sync();
    sync.ok_and_run(&client, |builder| {
        for place in places {
            let id = place.id.clone();
            let state = place.join_rule.map(|rule| {
                json!({
                    "type": "m.room.join_rules", "state_key": "", "sender": "@carol:hs.test",
                    "event_id": "$rule:hs.test", "origin_server_ts": 1,
                    "content": { "join_rule": rule, "allow": [] },
                })
            });
            let state = state.iter();
            match place.membership {
                "join" => builder
                    .add_joined_room(JoinedRoomBuilder::new(id).add_state_bulk(state.map(raw))),
                "invite" => builder
                    .add_invited_room(InvitedRoomBuilder::new(id).add_state_bulk(state.map(raw))),
                _ => builder.add_left_room(LeftRoomBuilder::new(id).add_state_bulk(state.map(raw))),
            };
        }
    })
    .await;
    let mut changes = StateChanges::default();
    for (event, kind) in global.iter().zip(KINDS) {
        let event = typed(event.as_ref(), kind).map(|event| (kind.into(), event));
        changes.account_data.extend(event);
    }
    for place in places {
        let events = place.events.iter().zip(KINDS);
        let events =
            events.filter_map(|(event, kind)| Some((kind.into(), typed(event.as_ref(), kind)?)));
        let events = events.collect();
        changes.room_account_data.insert(place.id.clone(), events);
    }
    let saved = client.state_store().save_changes(&changes).await;
    saved.expect("the store takes them");
    client
}

/// Judges the rules and the loads of random accounts by the reference.
#[tokio::test(flavor = "multi_thread")]
async fn a_random_media_setting_is_read_as_the_specification_says() {
    // Unconstrained, or a dropped `MockGuard`, one for each account, can
    // spin for ever: it waits for its lock inside this poll, which tokio
    // stops serving once the poll has used its budget up.
    tokio::task::unconstrained(judge_random_settings()).await;
}

async fn judge_random_settings() {
    let server = MatrixMockServer::new().await;
    let mut random = Seeded(61);
    let mut seen = [0_usize; 2];
    for _ in 0..50 {
        let global = [random.event(), random.event()];
        let places: Vec<Place> = (0..20).map(|index| place(&mut random, index)).collect();
        let client = client(&server, &places, &global).await;
        for place in &places {
            let case = format!("{place:?}, account {global:?}");
            let ([a, b], [c, d]) = (&place.events, &global);
            let previews = resolved([a, b, c, d], "media_previews", &["off", "private", "on"]);
            let invites = resolved([a, b, c, d], "invite_avatars", &["off", "on"]);
            let keys = Keys::default();
            let room = keys.room(&place.id);
            let acct = AcctId::new_random();
            let gate = MediaGate::new(client.clone(), acct, keys, Some(settings(place)));
            let rules = gate.rules(Some(room)).await.expect("a known room");
            let given = match rules.previews {
                MediaPreviews::Off => "off",
                MediaPreviews::Private => "private",
                MediaPreviews::On => "on",
            };
            assert_eq!(given, previews, "media_previews of {case}");
            let given = match rules.invite_avatars {
                InviteAvatars::Off => "off",
                InviteAvatars::On => "on",
            };
            assert_eq!(given, invites, "invite_avatars of {case}");
            for (avatar, own) in [(false, false), (false, true), (true, false), (true, true)] {
                let kind = if avatar {
                    MediaKind::Avatar
                } else {
                    MediaKind::Media
                };
                // The mock client's user is of `localhost`.
                let host = if own { "localhost" } else { "other.test" };
                let uri = OwnedMxcUri::from(format!("mxc://{host}/item"));
                let expected = loads(place, previews, invites, avatar, own);
                let given = gate.allows(kind, &uri, &rules, false);
                assert_eq!(given, expected, "avatar {avatar}, own {own}: {case}");
                assert!(gate.allows(kind, &uri, &rules, true), "clicked: {case}");
                seen[usize::from(expected)] += 1;
            }
        }
    }
    // On a thread of its own, where tokio counts no budget: dropped in the
    // test's poll it can spin for good (tests/mock_server.rs).
    let dropped = std::thread::spawn(move || drop(server)).join();
    dropped.expect("the server stops");
    assert!(seen.iter().all(|n| *n > 100), "one-sided: {seen:?}");
}
