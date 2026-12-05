// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of the writer of `matrix.to` links and of the constructors of
//! `kyubi_core::ids::MatrixUri` from typed identifiers (component 4 of
//! verification.md, ID-13 and ID-14), kept here because the verified core
//! holds no tests
//! ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! A link kyubi writes into a message must be the link a plain
//! matrix-rust-sdk client writes (D23), so each is compared with what
//! ruma's `MatrixToUri` writes for the same identifiers, and read back by
//! kyubi's own parser and by ruma's.

use kyubi_core::ids::{EventId, MatrixUri, RoomAlias, RoomId, ServerName, UriKind, UserId};
use ruma::{MatrixToUri, OwnedServerName};

const USERS: [&str; 5] = [
    "@alice:example.org",
    "@alice:example.org:8448",
    "@a.b=c_d-e/f+g:matrix.example.org",
    "@alice:[2001:db8::1]:8448",
    "@ünï¢ødé:example.org",
];

const ALIASES: [&str; 3] = [
    "#somewhere:example.org",
    "#a room with spaces:example.org",
    "#räume?<>{}:example.org",
];

const ROOMS: [&str; 3] = [
    "!somewhere:example.org",
    "!opaque~id_with.marks:example.org:8448",
    "!31hneApxJ_1o-63DmFrpeqnkFfWppnzWso1JvH3ogLM",
];

const EVENTS: [&str; 3] = [
    "$event:example.org",
    "$Rqnc-F-dvnEYJTyHq_iKxU2bZ1CI92-kuZq3a5lr5Zg",
    "$acR1l0raoZnm60CBwAVgqbZqoO/mYU81xysh1u7XcJk",
];

const VIAS: [&[&str]; 3] = [
    &[],
    &["example.org"],
    &["example.org", "other.example:8448", "[2001:db8::1]"],
];

fn servers(names: &[&str]) -> Vec<ServerName> {
    names
        .iter()
        .map(|name| ServerName::parse(name).expect("a server name"))
        .collect()
}

fn ruma_servers(names: &[&str]) -> Vec<OwnedServerName> {
    names
        .iter()
        .map(|name| OwnedServerName::try_from(*name).expect("a server name ruma accepts"))
        .collect()
}

/// The link kyubi writes for `uri` reads back, through kyubi's parser, as
/// what `uri` names without an action (ID-13), and ruma reads it as a
/// `matrix.to` link too.
fn assert_reads_back(uri: &MatrixUri, link: &str) {
    let read = MatrixUri::parse_matrix_to(link).expect("kyubi reads its own link");
    assert_eq!(read.kind(), uri.kind(), "{link}");
    assert_eq!(read.id(), uri.id(), "{link}");
    assert_eq!(read.event(), uri.event(), "{link}");
    assert_eq!(read.action(), None, "{link}");
    assert_eq!(read.via(), uri.via(), "{link}");
    assert!(MatrixToUri::parse(link).is_ok(), "{link}");
}

/// ID-13, ID-14, D23: a link to a user and a link to a room by an alias are
/// written as ruma writes them.
#[test]
fn id13_user_and_alias_links_are_the_ones_ruma_writes() {
    for text in USERS {
        let uri = MatrixUri::of_user(&UserId::parse(text).expect("a user ID"));
        assert_eq!(uri.kind(), UriKind::User);
        assert_eq!(uri.id(), text.as_bytes());
        let link = uri.format_matrix_to();
        let ruma = <&ruma::UserId>::try_from(text).expect("a user ID ruma accepts");
        assert_eq!(link, ruma.matrix_to_uri().to_string());
        assert_reads_back(&uri, &link);
    }
    for text in ALIASES {
        let uri = MatrixUri::of_alias(&RoomAlias::parse(text).expect("an alias"));
        assert_eq!(uri.kind(), UriKind::RoomAlias);
        let link = uri.format_matrix_to();
        let ruma = <&ruma::RoomAliasId>::try_from(text).expect("an alias ruma accepts");
        assert_eq!(link, ruma.matrix_to_uri().to_string());
        assert_reads_back(&uri, &link);
    }
}

/// ID-13, ID-14, D23: a link to a room by its ID and a permalink to an
/// event, with every list of routing servers, are written as ruma writes
/// them.
#[test]
fn id13_room_and_event_links_are_the_ones_ruma_writes() {
    for room_text in ROOMS {
        let room = RoomId::parse(room_text).expect("a room ID");
        let ruma_room = <&ruma::RoomId>::try_from(room_text).expect("a room ID ruma accepts");
        for via in VIAS {
            let uri = MatrixUri::of_room(&room, &servers(via));
            assert_eq!(uri.kind(), UriKind::RoomId);
            assert_eq!(uri.via().len(), via.len());
            let link = uri.format_matrix_to();
            let want = ruma_room.matrix_to_uri_via(ruma_servers(via)).to_string();
            assert_eq!(link, want);
            assert_reads_back(&uri, &link);
            for event_text in EVENTS {
                let event = EventId::parse(event_text).expect("an event ID");
                let uri = MatrixUri::of_event(&room, &event, &servers(via));
                assert_eq!(uri.event(), Some(event_text.as_bytes()));
                let link = uri.format_matrix_to();
                let ruma_event =
                    <&ruma::EventId>::try_from(event_text).expect("an event ID ruma accepts");
                let want = ruma_room
                    .matrix_to_event_uri_via(ruma_event, ruma_servers(via))
                    .to_string();
                assert_eq!(link, want);
                assert_reads_back(&uri, &link);
            }
        }
    }
}

/// ID-13: a `%` in an identifier is written as `%25`, where ruma leaves it,
/// so that the link reads back as the identifier; and a value read from a
/// `matrix:` URI with an action is written without it.
#[test]
fn id13_a_percent_sign_is_encoded_and_an_action_is_dropped() {
    let text = "@50%off:example.org";
    let uri = MatrixUri::of_user(&UserId::parse(text).expect("a user ID"));
    let link = uri.format_matrix_to();
    assert_eq!(link, "https://matrix.to/#/@50%25off:example.org");
    assert_reads_back(&uri, &link);

    let joined = MatrixUri::parse("matrix:r/somewhere:example.org?action=join&via=a.example")
        .expect("a matrix: URI");
    assert!(joined.action().is_some());
    let link = joined.format_matrix_to();
    assert_eq!(
        link,
        "https://matrix.to/#/%23somewhere:example.org?via=a.example"
    );
    assert_reads_back(&joined, &link);
}

/// ID-11, ID-14: a value made from typed identifiers is written as a
/// `matrix:` URI that reads back as the same value.
#[test]
fn id14_a_constructed_value_round_trips_as_a_matrix_uri() {
    let room = RoomId::parse(ROOMS[0]).expect("a room ID");
    let event = EventId::parse(EVENTS[2]).expect("an event ID");
    let uri = MatrixUri::of_event(&room, &event, &servers(VIAS[2]));
    let read = MatrixUri::parse(&uri.format()).expect("kyubi reads its own URI");
    assert_eq!(read.kind(), uri.kind());
    assert_eq!(read.id(), uri.id());
    assert_eq!(read.event(), uri.event());
    assert_eq!(read.action(), None);
    assert_eq!(read.via(), uri.via());
}
