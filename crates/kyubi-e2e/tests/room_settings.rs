// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T1a, room-scope settings through the account actor against the
//! throwaway tuwunel ([D54](../../../docs/architecture.md#decision-records)):
//! `peer-a` makes two rooms and invites kyubi-a. kyubi-a's actor turns the
//! polls module's flag off in one room, in the account's sealed room
//! settings (D146). It watches both rooms with the flag's key, reads each room's inputs from
//! its client, and sends them to a real settings store, served here as the
//! `kyubi` binary serves it on the window's thread. The answers come back
//! by `RoomKey` alone: the flag is off in that room and on in the other.
//!
//! Like `real.rs`, every test is `#[ignore]`d and runs through `just e2e`.

use kyubi_core::egress::NetworkPolicy;
use kyubi_e2e_peer::Peer;
use kyubi_matrix::account::actor::{AccountHandle as _, Command};
use kyubi_matrix::account::room_settings::{
    RoomChange, RoomEditKind, RoomRefusal, RoomRequest, RoomSettingsLookups, RoomsOwn, SpaceSetting,
};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::storage::rooms::RoomsRead;
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::RoomsText;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Options, Settings};
use kyubi_settings::write::{Edit, Target};
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::real::{Kyubi, fixture};

/// A setting that a room may have for itself, on by default.
const SETTING: &str = "writing.composer.markdown";

/// The setting's last value kyubi's actor reported for `room`.
fn flag_in(kyubi: &Kyubi, room: RoomKey) -> Option<Value> {
    kyubi
        .room_settings
        .iter()
        .rev()
        .find(|(r, _)| *r == room)
        .and_then(|(_, values)| values.get(SETTING).cloned())
}

async fn join(kyubi: &mut Kyubi, name: &str) -> RoomKey {
    kyubi
        .until("the invite in the room list", |k| {
            k.rooms.iter().any(|e| e.name == name)
        })
        .await;
    let room = kyubi
        .rooms
        .iter()
        .find(|e| e.name == name)
        .map(|e| e.room)
        .expect("the room is listed");
    let (done, joined) = oneshot::channel();
    kyubi
        .handle
        .command(Command::Join { room, done })
        .expect("the actor takes commands");
    joined
        .await
        .expect("the actor answers")
        .expect("kyubi-a joins the room");
    room
}

/// Serves one request of the actor's as the binary does.
fn serve(settings: &mut Settings, request: RoomRequest) {
    match request {
        RoomRequest::Lookup(lookup) => {
            let values = match &lookup.room_id {
                Some(room) => settings.room_values(
                    &lookup.account,
                    room.as_str(),
                    lookup.facts,
                    &lookup.graph,
                    &lookup.keys,
                ),
                None => settings.account_values(&lookup.account, &lookup.keys),
            };
            let _gone = lookup.reply.send(values);
        }
        RoomRequest::Given(given) => {
            settings.set_account(
                &given.account,
                AccountInfo {
                    profile: "default".to_owned(),
                    network: NetworkPolicy::Direct,
                },
            );
            let rooms = match given.rooms {
                RoomsRead::Missing => RoomsText::Missing,
                RoomsRead::Text(text) => RoomsText::Text(text.to_string()),
                RoomsRead::Unread => RoomsText::Unread,
            };
            settings
                .set_rooms(&given.account, rooms)
                .expect("the store takes them");
            let _gone = given.taken.send(None);
        }
        // This test asks for no report, clears no room and moves no space.
        RoomRequest::Report(_) | RoomRequest::EditSpaces(_) => {}
        RoomRequest::Edit(edit) => {
            let RoomEditKind::Change(changes) = &edit.kind else {
                return;
            };
            let edits: Vec<Edit> = changes
                .iter()
                .map(|change| Edit {
                    target: if edit.space {
                        Target::Space {
                            account: edit.account.clone(),
                            space: edit.room_id.to_string(),
                        }
                    } else {
                        Target::Room {
                            account: edit.account.clone(),
                            room: edit.room_id.to_string(),
                        }
                    },
                    condition: None,
                    key: change.key.clone(),
                    op: change.value.clone().map_or(EditOp::Remove, EditOp::Set),
                })
                .collect();
            let text = settings
                .edit_rooms(&edit.account, &edits)
                .map(Into::into)
                .map_err(|refused| RoomRefusal::Because(refused.to_string()));
            let _gone = edit.reply.send(text);
        }
        RoomRequest::Spaces(lookup) => {
            let spaces: Vec<_> = lookup
                .spaces
                .iter()
                .map(|(space, facts)| (space.as_str(), *facts))
                .collect();
            let values = settings
                .in_spaces(&lookup.account, &spaces, &lookup.graph, &lookup.key)
                .into_iter()
                .zip(&lookup.spaces)
                .map(|((own, applies), (space, _))| SpaceSetting {
                    own,
                    applies,
                    beside: settings.beside_in_space(&lookup.account, space.as_str(), &lookup.key),
                });
            let _gone = lookup.reply.send(values.collect());
        }
        RoomRequest::Rooms(lookup) => {
            let rooms: Vec<_> = lookup
                .rooms
                .iter()
                .map(|(room, facts)| (room.as_str(), *facts))
                .collect();
            let values = settings
                .in_rooms(&lookup.account, &rooms, &lookup.graph, &lookup.key)
                .into_iter()
                .map(|found| {
                    found.map(|found| RoomsOwn {
                        value: found.value,
                        own: found.own,
                        locked: found.locked,
                        certain: found.certain,
                    })
                });
            let _gone = lookup.reply.send(values.collect());
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs the T1a homeserver; run it through `just e2e`"]
async fn a_rooms_own_flag_value_comes_back_by_room_key() {
    let fixture = fixture();
    let peer_user = fixture.user("peer-a").expect("peer-a");
    let kyubi_id = fixture.user("kyubi-a").expect("kyubi-a").user_id.clone();
    let peer = Peer::login(
        &fixture.homeserver,
        &peer_user.localpart,
        &peer_user.password,
        None,
    )
    .await
    .expect("peer-a logs in");
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let off_name = format!("settings-off-{}-{stamp}", fixture.run_id);
    let on_name = format!("settings-on-{}-{stamp}", fixture.run_id);
    peer.create_room(&off_name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("peer-a creates the first room");
    peer.create_room(&on_name, std::slice::from_ref(&kyubi_id))
        .await
        .expect("peer-a creates the second room");

    // The settings: it is on for every room in the application file. It
    // is turned off for the first room below, through the actor.
    let config = std::env::temp_dir().join(format!(
        "kyubi-t1a-room-settings-{}-{stamp}",
        fixture.run_id
    ));
    std::fs::create_dir_all(&config).expect("the config directory is created");
    std::fs::write(
        config.join("settings.jsonc"),
        json!({ SETTING: true }).to_string(),
    )
    .expect("the application file is written");
    // The store lives on one thread, as it does on the window's. It serves
    // before the account starts, which waits until the store has taken its
    // sealed text; that first request names the account.
    let (lookups, mut served) = RoomSettingsLookups::channel();
    let server_config = config.clone();
    let server = std::thread::spawn(move || {
        let mut settings = Settings::load(Options {
            config: server_config,
            machine_policy: None,
            env: kyubi_core::network::EnvFindings {
                whonix_workstation_file: false,
                whonix_marker_file: false,
                tails_version_file: false,
                tor_socks_vars: false,
            },
            new_file_format: FileFormat::Jsonc,
        })
        .expect("the store loads")
        .with_memory_accounts();
        while let Some(request) = served.blocking_recv() {
            serve(&mut settings, request);
        }
    });

    let mut kyubi = Kyubi::login_full(
        &fixture,
        "kyubi-a",
        "room-settings",
        kyubi_matrix::account::Threading::Off,
        Some(lookups),
    )
    .await;

    let off = join(&mut kyubi, &off_name).await;
    let on = join(&mut kyubi, &on_name).await;
    for room in [off, on] {
        kyubi
            .handle
            .command(Command::WatchRoomFacts {
                room,
                send: Vec::new(),
                settings: vec![SETTING.to_owned()],
            })
            .expect("the actor takes commands");
    }
    kyubi
        .until("both rooms' settings", |k| {
            flag_in(k, off) == Some(json!(true)) && flag_in(k, on) == Some(json!(true))
        })
        .await;
    // The first room's own value, sealed by the account (D146).
    let (done, changed) = oneshot::channel();
    kyubi
        .handle
        .command(Command::ChangeRoomSettings {
            room: off,
            changes: vec![RoomChange {
                key: SETTING.to_owned(),
                value: Some(json!(false)),
            }],
            done,
        })
        .expect("the actor takes commands");
    changed
        .await
        .expect("the actor answers")
        .expect("the change is made");
    kyubi
        .until("the first room's own value", |k| {
            flag_in(k, off) == Some(json!(false)) && flag_in(k, on) == Some(json!(true))
        })
        .await;

    // A settings change asks again; the answers stay the same.
    let before = kyubi.room_settings.len();
    kyubi
        .handle
        .command(Command::RefreshRoomSettings)
        .expect("the actor takes commands");
    kyubi
        .until("the answers after the refresh", |k| {
            k.room_settings.len() >= before + 2
        })
        .await;
    assert_eq!(flag_in(&kyubi, off), Some(json!(false)));
    assert_eq!(flag_in(&kyubi, on), Some(json!(true)));

    // The serving thread ends with the test process, as the route's sender
    // lives in the actor.
    drop(server);
    let _removed = std::fs::remove_dir_all(&config);
}
