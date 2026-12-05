// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Tests of `kyubi_core::ids::MatrixUri` (component 4 of verification.md,
//! ID-9, ID-11 and ID-12), kept here because the verified core holds no
//! tests ([verification.md, Property tests in the shell](../../../docs/verification.md#property-tests-in-the-shell)).
//! They check that the specification says what was meant: the examples of
//! the Matrix specification v1.19 (appendices, *URIs*) are read as what they
//! name, texts that are no Matrix link get the reason their defect has, and
//! percent-decoded bytes are accepted exactly when the standard library
//! calls them UTF-8.
//!
//! Also here: what a Matrix link opens, and the action of a link in a
//! panel whose network policy is not known (component 13, LA-8 to LA-11).

use std::fmt::Write as _;

use kyubi_core::egress::{
    HeldRoom, LinkAction, LinkFacts, LinkOpens, NetworkPolicy, PanelPolicy, link_action,
    link_action_for, link_opens,
};
use kyubi_core::ids::{MatrixUri, UriAction, UriError, UriKind};

/// What a link is expected to name.
struct Named {
    kind: UriKind,
    id: &'static str,
    event: Option<&'static str>,
    action: Option<UriAction>,
    via: &'static [&'static str],
}

fn assert_names(uri: &MatrixUri, want: &Named, text: &str) {
    assert_eq!(uri.kind(), want.kind, "{text}");
    assert_eq!(uri.id(), want.id.as_bytes(), "{text}");
    assert_eq!(uri.event(), want.event.map(str::as_bytes), "{text}");
    assert_eq!(uri.action(), want.action, "{text}");
    let via: Vec<&[u8]> = uri.via().iter().map(Vec::as_slice).collect();
    let wanted: Vec<&[u8]> = want.via.iter().map(|name| name.as_bytes()).collect();
    assert_eq!(via, wanted, "{text}");
}

const ALIAS: Named = Named {
    kind: UriKind::RoomAlias,
    id: "#somewhere:example.org",
    event: None,
    action: None,
    via: &[],
};
const ROOM: Named = Named {
    kind: UriKind::RoomId,
    id: "!somewhere:example.org",
    event: None,
    action: None,
    via: &["elsewhere.ca"],
};

/// ID-9: the four `matrix:` examples of the specification.
#[test]
fn the_specifications_matrix_uris_are_read() {
    let event = Named {
        event: Some("$event"),
        ..ROOM
    };
    let chat = Named {
        kind: UriKind::User,
        id: "@alice:example.org",
        event: None,
        action: Some(UriAction::Chat),
        via: &[],
    };
    for (text, want) in [
        ("matrix:r/somewhere:example.org", &ALIAS),
        (
            "matrix:roomid/somewhere:example.org?via=elsewhere.ca",
            &ROOM,
        ),
        (
            "matrix:roomid/somewhere:example.org/e/event?via=elsewhere.ca",
            &event,
        ),
        ("matrix:u/alice:example.org?action=chat", &chat),
    ] {
        let uri = MatrixUri::parse(text).expect(text);
        assert_names(&uri, want, text);
        assert!(!uri.deprecated(), "{text}");
        // ID-11: each example is written as `format` writes it.
        assert_eq!(uri.format(), text);
    }
}

/// ID-12: the eight `matrix.to` examples of the specification, with the
/// sigil and the colon as themselves and percent-encoded.
#[test]
fn the_specifications_matrix_to_links_are_read() {
    let event = Named {
        event: Some("$event:example.org"),
        ..ROOM
    };
    let user = Named {
        kind: UriKind::User,
        id: "@alice:example.org",
        event: None,
        action: None,
        via: &[],
    };
    for (text, want) in [
        ("https://matrix.to/#/%23somewhere:example.org", &ALIAS),
        (
            "https://matrix.to/#/!somewhere:example.org?via=elsewhere.ca",
            &ROOM,
        ),
        (
            "https://matrix.to/#/!somewhere:example.org/$event:example.org?via=elsewhere.ca",
            &event,
        ),
        ("https://matrix.to/#/@alice:example.org", &user),
        ("https://matrix.to/#/%23somewhere%3Aexample.org", &ALIAS),
        (
            "https://matrix.to/#/%21somewhere%3Aexample.org?via=elsewhere.ca",
            &ROOM,
        ),
        (
            "https://matrix.to/#/%21somewhere%3Aexample.org/%24event%3Aexample.org?via=elsewhere.ca",
            &event,
        ),
        ("https://matrix.to/#/%40alice%3Aexample.org", &user),
        // "Historically, clients have not produced URIs which are fully
        // encoded": an alias with its `#` as itself.
        ("https://matrix.to/#/#somewhere:example.org", &ALIAS),
        ("HTTPS://Matrix.To/#/@alice:example.org", &user),
    ] {
        let uri = MatrixUri::parse_matrix_to(text).expect(text);
        assert_names(&uri, want, text);
        // HS-3: `parse_link` reads the same.
        let link = MatrixUri::parse_link(text).expect(text);
        assert_names(&link, want, text);
        assert!(MatrixUri::parse(text).is_err(), "{text}");
    }
}

/// ID-9: the readings verification.md records for a `matrix:` URI.
#[test]
fn matrix_uris_are_read_as_the_readings_say() {
    let user = Named {
        kind: UriKind::User,
        id: "@alice:example.org",
        event: None,
        action: None,
        via: &[],
    };
    for text in [
        // The scheme in any case, an authority and a fragment.
        "MATRIX:u/alice:example.org",
        "matrix://example.com/u/alice:example.org",
        "matrix:u/alice:example.org#fragment",
        // The drafts' type.
        "matrix:user/alice:example.org",
        // Percent-encoding where none is needed.
        "matrix:u/%61lice%3Aexample.org",
        // Unknown items, an action that does not fit, an empty query.
        "matrix:u/alice:example.org?org.example.item=1&novalue&&action=join",
        "matrix:u/alice:example.org?",
        "matrix:u/alice:example.org?action=dance#action=chat",
    ] {
        let uri = MatrixUri::parse(text).expect(text);
        assert_names(&uri, &user, text);
        assert_eq!(uri.format(), "matrix:u/alice:example.org", "{text}");
    }
    // The first action that kyubi knows decides, and only where it fits.
    let join = MatrixUri::parse("matrix:r/a:example.org?action=join&action=chat").expect("join");
    assert_eq!(join.action(), Some(UriAction::Join));
    let lost = MatrixUri::parse("matrix:r/a:example.org?action=chat&action=join").expect("lost");
    assert_eq!(lost.action(), None);
    // An event after an alias is read and flagged.
    let old = MatrixUri::parse("matrix:room/a:example.org/event/abc").expect("old");
    assert!(old.deprecated());
    assert_eq!(old.event(), Some("$abc".as_bytes()));
    assert_eq!(old.format(), "matrix:r/a:example.org/e/abc");
    // A `matrix.to` link names no action.
    let to = MatrixUri::parse_matrix_to("https://matrix.to/#/@alice:example.org?action=chat")
        .expect("to");
    assert_eq!(to.action(), None);
}

/// ID-9, ID-12: a text that is no Matrix link gets the reason its defect
/// has.
#[test]
fn refusals_name_their_defect() {
    for (text, reason) in [
        ("", UriError::Scheme),
        ("matrix", UriError::Scheme),
        ("https://example.org/", UriError::Scheme),
        ("matrix:", UriError::Path),
        ("matrix:u", UriError::Path),
        ("matrix:/u/alice:example.org", UriError::Path),
        ("matrix://example.com", UriError::Path),
        ("matrix:x/alice:example.org", UriError::Path),
        ("matrix:U/alice:example.org", UriError::Path),
        ("matrix:e/abc", UriError::Path),
        ("matrix:u/alice:example.org/", UriError::Path),
        ("matrix:u/alice:example.org/e/abc", UriError::Path),
        ("matrix:roomid/a:example.org/u/abc", UriError::Path),
        ("matrix:roomid/a:example.org/e/abc/x", UriError::Path),
        ("matrix:roomid/a:example.org/e", UriError::Path),
        ("matrix:u/alice", UriError::Identifier),
        ("matrix:u/", UriError::Identifier),
        ("matrix:u/%zz:example.org", UriError::Identifier),
        ("matrix:u/%4:example.org", UriError::Identifier),
        ("matrix:u/a%00b:example.org", UriError::Identifier),
        ("matrix:u/%FF:example.org", UriError::Identifier),
        ("matrix:roomid/a:example.org/e/", UriError::Identifier),
        ("matrix:roomid/a:example.org?via=not a name", UriError::Via),
        ("matrix:roomid/a:example.org?via=", UriError::Via),
        (
            "matrix:roomid/a:example.org?via=example.org:99999",
            UriError::Via,
        ),
        ("matrix:roomid/a:example.org?via=%zz", UriError::Via),
    ] {
        assert_eq!(MatrixUri::parse(text).err(), Some(reason), "{text}");
    }
    for (text, reason) in [
        ("matrix:u/alice:example.org", UriError::Scheme),
        ("http://matrix.to/#/@alice:example.org", UriError::Scheme),
        ("https://matrix.to/@alice:example.org", UriError::Scheme),
        ("https://matrix.to/#/", UriError::Identifier),
        (
            "https://matrix.to/#/alice:example.org",
            UriError::Identifier,
        ),
        // A group of the old kind is no identifier kyubi reads.
        (
            "https://matrix.to/#/+group:example.org",
            UriError::Identifier,
        ),
        ("https://matrix.to/#/$event", UriError::Identifier),
        (
            "https://matrix.to/#/@alice:example.org/$event",
            UriError::Path,
        ),
        (
            "https://matrix.to/#/!a:example.org/$event/more",
            UriError::Path,
        ),
        ("https://matrix.to/#/!a:example.org/", UriError::Identifier),
        (
            "https://matrix.to/#/!a:example.org/event",
            UriError::Identifier,
        ),
        ("https://matrix.to/#/!a:example.org?via=x y", UriError::Via),
    ] {
        assert_eq!(
            MatrixUri::parse_matrix_to(text).err(),
            Some(reason),
            "{text}"
        );
    }
    for text in [
        "https://example.org/",
        "mailto:a@example.org",
        "matrix:x/y",
        "",
    ] {
        assert!(MatrixUri::parse_link(text).is_none(), "{text}");
    }
}

/// ID-11: what `format` writes is read back as the same value, for values
/// with bytes that need encoding.
#[test]
fn format_is_read_back() {
    for text in [
        "matrix:r/caf%C3%A9:example.org",
        "matrix:u/a%2Fb%3Dc%2Bd:example.org",
        "matrix:u/:example.org",
        "matrix:roomid/abc%3Aexample.org/e/a%2Fb%2Bc?via=%5B::1%5D:8448&via=example.org&action=join",
        "matrix:roomid/opaque",
        "matrix:r/a%20b%25c%23d%3Fe%26f:example.org?via=example.org",
    ] {
        let uri = MatrixUri::parse(text).expect(text);
        let written = uri.format();
        let again = MatrixUri::parse(&written).expect(&written);
        assert_eq!(again.kind(), uri.kind(), "{text}");
        assert_eq!(again.id(), uri.id(), "{text}");
        assert_eq!(again.event(), uri.event(), "{text}");
        assert_eq!(again.action(), uri.action(), "{text}");
        assert_eq!(again.via(), uri.via(), "{text}");
        assert_eq!(again.format(), written, "{text}");
        assert!(written.is_ascii(), "{text}");
    }
    let alias = MatrixUri::parse("matrix:r/caf%c3%a9:example.org").expect("alias");
    assert_eq!(alias.id(), "#café:example.org".as_bytes());
    assert_eq!(alias.format(), "matrix:r/caf%C3%A9:example.org");
}

/// ID-9: the bytes an identifier decodes to are accepted exactly when the
/// standard library calls them UTF-8. An alias's localpart takes any bytes
/// but `:` and NUL, so it shows what the UTF-8 check alone decides.
#[test]
fn decoded_bytes_are_utf8_exactly_when_std_says_so() {
    let check = |bytes: &[u8]| {
        let mut text = String::from("matrix:r/");
        for byte in bytes {
            write!(text, "%{byte:02X}").expect("a String takes any text");
        }
        text.push_str(":example.org");
        let expected =
            std::str::from_utf8(bytes).is_ok() && !bytes.contains(&b':') && !bytes.contains(&0);
        let read = MatrixUri::parse(&text);
        assert_eq!(read.is_ok(), expected, "{bytes:02X?}");
        if let Ok(uri) = read {
            assert_eq!(&uri.id()[1..=bytes.len()], bytes, "{bytes:02X?}");
            assert!(std::str::from_utf8(uri.id()).is_ok(), "{bytes:02X?}");
        }
    };
    // The edges of every range the encoding has.
    for bytes in [
        &[0x7f][..],
        &[0x80],
        &[0xc1, 0xbf],
        &[0xc2, 0x80],
        &[0xdf, 0xbf],
        &[0xc2],
        &[0xe0, 0x9f, 0xbf],
        &[0xe0, 0xa0, 0x80],
        &[0xed, 0x9f, 0xbf],
        &[0xed, 0xa0, 0x80],
        &[0xee, 0x80, 0x80],
        &[0xef, 0xbf, 0xbf],
        &[0xf0, 0x8f, 0xbf, 0xbf],
        &[0xf0, 0x90, 0x80, 0x80],
        &[0xf4, 0x8f, 0xbf, 0xbf],
        &[0xf4, 0x90, 0x80, 0x80],
        &[0xf5, 0x80, 0x80, 0x80],
        &[0xf0, 0x9f, 0xa6],
        &[0xf0, 0x9f, 0xa6, 0x8a],
        &[0xff],
    ] {
        check(bytes);
    }
    // Pseudo-random strings of the bytes at those edges.
    let alphabet = [
        0x41, 0x7f, 0x80, 0x8f, 0x90, 0x9f, 0xa0, 0xbf, 0xc0, 0xc1, 0xc2, 0xdf, 0xe0, 0xe1, 0xec,
        0xed, 0xee, 0xef, 0xf0, 0xf1, 0xf3, 0xf4, 0xf5, 0xf8, 0xff,
    ];
    let mut state: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut next = || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(state >> 33).expect("31 bits fit")
    };
    for _ in 0..20_000 {
        let len = 1 + next() % 5;
        let bytes: Vec<u8> = (0..len)
            .map(|_| alphabet[next() % alphabet.len()])
            .collect();
        check(&bytes);
    }
}

/// The rooms an account's client holds for a link, by whether it has
/// joined each: room 10, room 11, and so on.
fn held(joined: &[bool]) -> Vec<HeldRoom> {
    joined
        .iter()
        .zip(10_u64..)
        .map(|(joined, room)| HeldRoom {
            room,
            joined: *joined,
        })
        .collect()
}

/// LA-8 to LA-10: a link opens the first room the account has joined among
/// those its client holds for it, whatever else the link says; with none
/// joined it asks before a join or a chat, and answers the join or the
/// chat only after the user's confirmation. The rule is written here apart
/// from the specification.
#[test]
fn la8_la9_la10_a_joined_room_opens_and_nothing_starts_without_asking() {
    let links = [
        ("matrix:r/somewhere:example.org", false, false),
        ("matrix:r/somewhere:example.org?action=join", false, false),
        (
            "matrix:roomid/somewhere:example.org?via=elsewhere.ca",
            false,
            false,
        ),
        (
            "matrix:roomid/somewhere:example.org/e/event?via=elsewhere.ca",
            false,
            true,
        ),
        ("https://matrix.to/#/%23somewhere:example.org", false, false),
        ("matrix:u/alice:example.org", true, false),
        ("matrix:u/alice:example.org?action=chat", true, false),
        ("https://matrix.to/#/@alice:example.org", true, false),
    ];
    let rooms: [&[bool]; 7] = [
        &[],
        &[false],
        &[true],
        &[false, false],
        &[false, true],
        &[true, true],
        &[false, true, true],
    ];
    for (text, user, event) in links {
        let uri = MatrixUri::parse_link(text).expect(text);
        for joined in rooms {
            for confirmed in [false, true] {
                let want = match joined.iter().position(|joined| *joined) {
                    Some(first) => LinkOpens::Room {
                        room: 10 + u64::try_from(first).expect("a small place"),
                        event,
                    },
                    None => match (user, confirmed) {
                        (true, false) => LinkOpens::AskChat,
                        (true, true) => LinkOpens::Chat,
                        (false, false) => LinkOpens::AskJoin,
                        (false, true) => LinkOpens::Join,
                    },
                };
                assert_eq!(
                    link_opens(&uri, &held(joined), confirmed),
                    want,
                    "{text} {joined:?} {confirmed}"
                );
            }
        }
    }
}

/// LA-11: a panel whose network policy is not known gets the answer of the
/// strictest policy. No link is confirmed, a Matrix link still opens in
/// the app, and under every policy the panel might have the answer is that
/// policy's own, except that a confirmation becomes a copy.
#[test]
fn la11_a_panel_of_unknown_policy_gets_the_strictest_answer() {
    let policies = [
        NetworkPolicy::Tor,
        NetworkPolicy::TorExternal,
        NetworkPolicy::Proxy,
        NetworkPolicy::Direct,
    ];
    for scheme in [
        "https", "HTTP", "ftp", "mailto", "magnet", "file", "matrix", "tel", "",
    ] {
        for matrix in [false, true] {
            for unc_path in [false, true] {
                let facts = LinkFacts {
                    scheme: scheme.to_owned(),
                    matrix,
                    unc_path,
                };
                let unknown = link_action_for(&facts, PanelPolicy::Unknown);
                assert!(!matches!(unknown, LinkAction::Confirm { .. }), "{facts:?}");
                assert_eq!(unknown == LinkAction::OpenInApp, matrix, "{facts:?}");
                assert_eq!(unknown, link_action(&facts, NetworkPolicy::Tor, true));
                for policy in policies {
                    for require_tor in [false, true] {
                        let known = link_action(&facts, policy, require_tor);
                        assert_eq!(
                            link_action_for(
                                &facts,
                                PanelPolicy::Known {
                                    policy,
                                    require_tor
                                }
                            ),
                            known
                        );
                        let want = if matches!(known, LinkAction::Confirm { .. }) {
                            LinkAction::CopyOnly
                        } else {
                            known
                        };
                        assert_eq!(unknown, want, "{facts:?} {policy:?} {require_tor}");
                    }
                }
            }
        }
    }
}
