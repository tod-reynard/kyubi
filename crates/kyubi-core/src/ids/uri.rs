// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Matrix links: `matrix:` URIs and `https://matrix.to/#/` links, and what
//! they name.
//!
//! Component 4 of [verification.md](../../../../docs/verification.md),
//! properties ID-9 and ID-11 to ID-15. The forms are those of the Matrix
//! specification v1.19 (appendices, *URIs*, read 2026-12-05):
//!
//! ```text
//! matrix:[//authority/]type/id[/type/id][?query][#fragment]
//! https://matrix.to/#/identifier[/event ID][?query]
//! ```
//!
//! [`MatrixUri::parse`] reads the first form, [`MatrixUri::parse_matrix_to`]
//! the second and [`MatrixUri::parse_link`] either. Each answer is stated as
//! a specification function of the text's bytes, `spec_parse_matrix` and
//! `spec_parse_matrix_to`: the pieces of the text end at the first `/`, `?`,
//! `#` or `&` that may end them, every identifier is percent-decoded, and the
//! decoded bytes must be UTF-8 that the identifier's own grammar accepts.
//! [`MatrixUri::format`] writes a value as a `matrix:` URI, and reading what
//! it wrote gives the value back (ID-11). [`MatrixUri::format_matrix_to`]
//! writes it as a `matrix.to` link, which reads back as the value without
//! its action (ID-13). Both write an identifier's bytes with one encoding,
//! the one ruma's writers use, and a routing server as it stands (ID-15,
//! D23). A value comes from a parser or, for a link kyubi
//! writes itself, from typed identifiers: [`MatrixUri::of_user`],
//! [`MatrixUri::of_alias`], [`MatrixUri::of_room`] and
//! [`MatrixUri::of_event`] (ID-14).
//!
//! A [`MatrixUri`] holds its identifiers as bytes, sigil included, and not as
//! the typed identifiers of [`super`]: those keep a `String`, and `vstd` has
//! no specification with which percent-decoded bytes become one. The bytes
//! are proved to be UTF-8 that the identifier's parser accepts, so the shell
//! turns them into text and parses that. Nothing here is fetched: a link is
//! read, never followed.
#![expect(
    clippy::byte_char_slices,
    reason = "Verus gives a byte-string literal no value in a specification, and an array of byte literals has one"
)]
use super::percent::{ascii_string, pct_decode_onto, to_encode_onto, utf8_ok};
#[cfg(verus_only)]
use super::percent::{
    lemma_pct_decode_plain, lemma_to_encode_bytes, lemma_to_round_trip, pct_decode, to_encode,
};
use super::{
    EventId, RoomAlias, RoomId, ServerName, UserId, delimited_split, opaque_check,
    server_name_split,
};
#[cfg(verus_only)]
use super::{
    event_id_ok, lemma_delimited_is_opaque, lemma_server_name_bytes, room_alias_ok,
    room_id_has_domain, room_id_ok, server_name_ok, user_id_acceptable,
};
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::{encode_utf8, valid_utf8};

verus! {

/// The bytes of `matrix:`, the scheme of a Matrix URI and its colon.
pub open spec fn matrix_scheme() -> Seq<u8> {
    seq![b'm', b'a', b't', b'r', b'i', b'x', b':']
}

/// The bytes of `https://matrix.to/#/`, which start a `matrix.to` link.
pub open spec fn matrix_to_prefix() -> Seq<u8> {
    seq![
        b'h',
        b't',
        b't',
        b'p',
        b's',
        b':',
        b'/',
        b'/',
        b'm',
        b'a',
        b't',
        b'r',
        b'i',
        b'x',
        b'.',
        b't',
        b'o',
        b'/',
        b'#',
        b'/',
    ]
}

/// A byte, with an ASCII upper-case letter turned into its lower-case one.
pub open spec fn lower(b: u8) -> u8 {
    if b'A' <= b <= b'Z' {
        (b + 32) as u8
    } else {
        b
    }
}

/// Whether `s` starts with `word`, ASCII letters compared without their
/// case.
pub open spec fn starts_folded(s: Seq<u8>, word: Seq<u8>) -> bool {
    &&& word.len() <= s.len()
    &&& forall|k: int| 0 <= k < word.len() ==> lower(#[trigger] s[k]) == lower(word[k])
}

/// The sigil of the identifier a kind names.
pub open spec fn sigil_of(kind: UriKind) -> u8 {
    match kind {
        UriKind::User => b'@',
        UriKind::RoomAlias => b'#',
        UriKind::RoomId => b'!',
    }
}

/// ID-9. Whether `id` is an identifier of `kind`, sigil included: UTF-8 that
/// the kind's grammar accepts.
pub open spec fn target_ok(kind: UriKind, id: Seq<u8>) -> bool {
    &&& valid_utf8(id)
    &&& match kind {
        UriKind::User => user_id_acceptable(id),
        UriKind::RoomAlias => room_alias_ok(id),
        UriKind::RoomId => room_id_ok(id),
    }
}

/// ID-9. Whether `event` is an event ID, sigil included: UTF-8 that the
/// event ID grammar accepts.
pub open spec fn event_ok(event: Seq<u8>) -> bool {
    valid_utf8(event) && event_id_ok(event)
}

/// ID-9. Whether an action fits what a URI names: `join` a room, `chat` a
/// user. The specification gives an action no meaning elsewhere.
pub open spec fn action_fits(kind: UriKind, action: UriAction) -> bool {
    match action {
        UriAction::Join => !(kind is User),
        UriAction::Chat => kind is User,
    }
}

/// ID-9, ID-12. What every value holds: an identifier of its kind, an event
/// ID only after a room, an action only where it fits, and server names as
/// its routing servers.
pub open spec fn uri_model_ok(m: UriModel) -> bool {
    &&& target_ok(m.kind, m.id)
    &&& m.event matches Some(event) ==> !(m.kind is User) && event_ok(event)
    &&& m.action matches Some(action) ==> action_fits(m.kind, action)
    &&& forall|i: int| 0 <= i < m.via.len() ==> server_name_ok(#[trigger] m.via[i])
}

/// ID-9. Whether a value names an event in a room named by its alias, which
/// the specification deprecates since v1.11: an alias can be pointed at
/// another room.
pub open spec fn deprecated_form(m: UriModel) -> bool {
    m.kind is RoomAlias && m.event is Some
}

/// Whether a byte ends a piece of the text.
spec fn is_stop(class: Stops, b: u8) -> bool {
    match class {
        Stops::Path => b == b'/' || b == b'?' || b == b'#',
        Stops::Item => b == b'&' || b == b'#',
        Stops::ToPath => b == b'/' || b == b'?',
        Stops::ToItem => b == b'&',
    }
}

/// Where the piece of `s` that starts at `from` ends: at the first byte from
/// there that ends a piece, or at the end of the text.
spec fn stop_at(s: Seq<u8>, from: int, class: Stops) -> int
    decreases s.len() - from,
{
    if from < 0 || from >= s.len() || is_stop(class, s[from]) {
        from
    } else {
        stop_at(s, from + 1, class)
    }
}

/// ID-9. The kind the type of a first entity names: `u` a user, `r` a room
/// alias and `roomid` a room ID. `user` and `room`, which the scheme's drafts
/// used, are read as `u` and `r`.
spec fn first_type(t: Seq<u8>) -> Option<UriKind> {
    if t == seq![b'u'] || t == seq![b'u', b's', b'e', b'r'] {
        Some(UriKind::User)
    } else if t == seq![b'r'] || t == seq![b'r', b'o', b'o', b'm'] {
        Some(UriKind::RoomAlias)
    } else if t == seq![b'r', b'o', b'o', b'm', b'i', b'd'] {
        Some(UriKind::RoomId)
    } else {
        None
    }
}

/// ID-9. Whether a second entity's type names an event: `e`, or the drafts'
/// `event`.
spec fn event_type(t: Seq<u8>) -> bool {
    t == seq![b'e'] || t == seq![b'e', b'v', b'e', b'n', b't']
}

/// The type `format` writes for a kind.
spec fn type_word(kind: UriKind) -> Seq<u8> {
    match kind {
        UriKind::User => seq![b'u'],
        UriKind::RoomAlias => seq![b'r'],
        UriKind::RoomId => seq![b'r', b'o', b'o', b'm', b'i', b'd'],
    }
}

/// The sigil a `matrix:` URI leaves out, as the bytes to put back.
spec fn prefix_of(sigil: Option<u8>) -> Seq<u8> {
    match sigil {
        Some(sigil) => seq![sigil],
        None => Seq::empty(),
    }
}

/// ID-9. The identifier a piece of the text stands for: its percent-decoded
/// bytes, after the sigil when the form leaves it out.
spec fn decoded(prefix: Seq<u8>, piece: Seq<u8>) -> Option<Seq<u8>> {
    match pct_decode(piece) {
        Some(bytes) => Some(prefix + bytes),
        None => None,
    }
}

/// ID-12. The kind the sigil of a `matrix.to` identifier names.
spec fn sigil_kind(id: Seq<u8>) -> Option<UriKind> {
    if id.len() == 0 {
        None
    } else if id[0] == b'@' {
        Some(UriKind::User)
    } else if id[0] == b'#' {
        Some(UriKind::RoomAlias)
    } else if id[0] == b'!' {
        Some(UriKind::RoomId)
    } else {
        None
    }
}

/// A query before any item is read.
spec fn no_query() -> QueryModel {
    QueryModel { via: Seq::empty(), action: None }
}

/// Whether a query item is `via=` and a value.
pub closed spec fn is_via_item(item: Seq<u8>) -> bool {
    item.len() >= 4 && item[0] == b'v' && item[1] == b'i' && item[2] == b'a' && item[3] == b'='
}

/// The bytes of `via=`.
spec fn via_word() -> Seq<u8> {
    seq![b'v', b'i', b'a', b'=']
}

/// The item that names an action.
pub closed spec fn action_item(action: UriAction) -> Seq<u8> {
    match action {
        UriAction::Join => seq![b'a', b'c', b't', b'i', b'o', b'n', b'=', b'j', b'o', b'i', b'n'],
        UriAction::Chat => seq![b'a', b'c', b't', b'i', b'o', b'n', b'=', b'c', b'h', b'a', b't'],
    }
}

/// ID-9. What one query item adds to what the items before it gave. A `via`
/// item adds its percent-decoded value, which must be a server name. The
/// first item that is exactly `action=join` or `action=chat` sets the
/// action. Every other item is ignored: custom items, items without `=`,
/// an action kyubi does not know, and a second action.
pub closed spec fn read_item(item: Seq<u8>, acc: QueryModel) -> Result<QueryModel, UriError> {
    if is_via_item(item) {
        match pct_decode(item.subrange(4, item.len() as int)) {
            Some(name) => if server_name_ok(name) {
                Ok(QueryModel { via: acc.via.push(name), action: acc.action })
            } else {
                Err(UriError::Via)
            },
            None => Err(UriError::Via),
        }
    } else if acc.action is None && item == action_item(UriAction::Join) {
        Ok(QueryModel { via: acc.via, action: Some(UriAction::Join) })
    } else if acc.action is None && item == action_item(UriAction::Chat) {
        Ok(QueryModel { via: acc.via, action: Some(UriAction::Chat) })
    } else {
        Ok(acc)
    }
}

/// ID-9. What the query items of `s` from `from` give, after `acc`: the
/// items are separated by `&`, and in a `matrix:` URI a `#` ends them, since
/// the fragment after it is not read.
spec fn read_query(s: Seq<u8>, from: int, class: Stops, acc: QueryModel) -> Result<
    QueryModel,
    UriError,
>
    decreases s.len() - from,
{
    let end = stop_at(s, from, class);
    match read_item(s.subrange(from, end), acc) {
        Ok(next) => if from <= end < s.len() && s[end] == b'&' {
            read_query(s, end + 1, class, next)
        } else {
            Ok(next)
        },
        Err(reason) => Err(reason),
    }
}

/// ID-9. The action a URI keeps of the one its query named: the one that
/// fits what the URI names, and none otherwise.
spec fn kept_action(kind: UriKind, action: Option<UriAction>) -> Option<UriAction> {
    match action {
        Some(action) => if action_fits(kind, action) {
            Some(action)
        } else {
            None
        },
        None => None,
    }
}

/// ID-9, ID-12. The value, once the path is read up to `end`: with the
/// query's routing servers when a `?` stands at `end`, and with the action
/// the query names when the text is a `matrix:` URI and the action fits.
spec fn with_query(
    s: Seq<u8>,
    end: int,
    class: Stops,
    kind: UriKind,
    id: Seq<u8>,
    event: Option<Seq<u8>>,
) -> Result<UriModel, UriError> {
    let query = if 0 <= end < s.len() && s[end] == b'?' {
        read_query(s, end + 1, class, no_query())
    } else {
        Ok(no_query())
    };
    match query {
        Ok(query) => Ok(
            UriModel {
                kind,
                id,
                event,
                action: if class is Item {
                    kept_action(kind, query.action)
                } else {
                    None
                },
                via: query.via,
            },
        ),
        Err(reason) => Err(reason),
    }
}

/// ID-9. Where the path of a `matrix:` URI starts: after the scheme, or after
/// `//`, an authority and `/`. The authority is not read.
spec fn path_start(s: Seq<u8>) -> Option<int> {
    if s.len() >= 9 && s[7] == b'/' && s[8] == b'/' {
        let end = stop_at(s, 9, Stops::Path);
        if end < s.len() && s[end] == b'/' {
            Some(end + 1)
        } else {
            None
        }
    } else {
        Some(7)
    }
}

/// ID-9. What the second entity of a `matrix:` URI adds, from the `/` at
/// `slash` that follows the first identifier: an event in a room, as `e`,
/// `/` and the event ID without its sigil. Nothing may follow it in the
/// path, and a user has no events.
spec fn event_entity(s: Seq<u8>, slash: int, kind: UriKind, id: Seq<u8>) -> Result<
    UriModel,
    UriError,
> {
    let type_end = stop_at(s, slash + 1, Stops::Path);
    let end = stop_at(s, type_end + 1, Stops::Path);
    if !(type_end < s.len() && s[type_end] == b'/') || (end < s.len() && s[end] == b'/')
        || kind is User || !event_type(s.subrange(slash + 1, type_end)) {
        Err(UriError::Path)
    } else {
        match decoded(seq![b'$'], s.subrange(type_end + 1, end)) {
            Some(event) => if event_ok(event) {
                with_query(s, end, Stops::Item, kind, id, Some(event))
            } else {
                Err(UriError::Identifier)
            },
            None => Err(UriError::Identifier),
        }
    }
}

/// ID-9. What the path of a `matrix:` URI from `start` names: a type, `/` and
/// an identifier without its sigil, then nothing more or an event.
spec fn entities(s: Seq<u8>, start: int) -> Result<UriModel, UriError> {
    let type_end = stop_at(s, start, Stops::Path);
    let end = stop_at(s, type_end + 1, Stops::Path);
    if !(type_end < s.len() && s[type_end] == b'/') {
        Err(UriError::Path)
    } else {
        match first_type(s.subrange(start, type_end)) {
            Some(kind) => match decoded(seq![sigil_of(kind)], s.subrange(type_end + 1, end)) {
                Some(id) => if !target_ok(kind, id) {
                    Err(UriError::Identifier)
                } else if end < s.len() && s[end] == b'/' {
                    event_entity(s, end, kind, id)
                } else {
                    with_query(s, end, Stops::Item, kind, id, None)
                },
                None => Err(UriError::Identifier),
            },
            None => Err(UriError::Path),
        }
    }
}

/// ID-9. What a `matrix:` URI names, or why the text is none.
///
/// The text is `matrix:` in any ASCII case, optionally `//`, an authority
/// and `/`, then a path, optionally `?` and query items, and optionally `#`
/// and a fragment. The authority and the fragment are not read. The path is
/// one entity (`u`, `r` or `roomid`, `/` and an identifier without its
/// sigil), or a room entity followed by `/e/` and an event ID without its
/// sigil. Each identifier is percent-decoded, and the decoded bytes after
/// their sigil must be UTF-8 that the identifier's grammar accepts.
pub closed spec fn spec_parse_matrix(s: Seq<u8>) -> Result<UriModel, UriError> {
    if !starts_folded(s, matrix_scheme()) {
        Err(UriError::Scheme)
    } else {
        match path_start(s) {
            Some(start) => entities(s, start),
            None => Err(UriError::Path),
        }
    }
}

/// ID-12. What follows the identifier of a `matrix.to` link at the `/` at
/// `slash`: an event ID, sigil included, with nothing after it in the path.
spec fn to_event(s: Seq<u8>, slash: int, kind: UriKind, id: Seq<u8>) -> Result<UriModel, UriError> {
    let end = stop_at(s, slash + 1, Stops::ToPath);
    if (end < s.len() && s[end] == b'/') || kind is User {
        Err(UriError::Path)
    } else {
        match decoded(Seq::empty(), s.subrange(slash + 1, end)) {
            Some(event) => if event_ok(event) {
                with_query(s, end, Stops::ToItem, kind, id, Some(event))
            } else {
                Err(UriError::Identifier)
            },
            None => Err(UriError::Identifier),
        }
    }
}

/// ID-12. What a `matrix.to` link names, or why the text is none.
///
/// The text is `https://matrix.to/#/` in any ASCII case, an identifier,
/// optionally `/` and an event ID, and optionally `?` and query items. All
/// of it lies in the URL's fragment, so a `#` ends nothing. The identifier
/// and the event ID are percent-decoded whole, sigil included, so a sigil
/// may stand as itself or encoded; the decoded bytes must be UTF-8 that the
/// grammar of the kind their sigil names accepts. Of the query only the
/// `via` items are read.
pub closed spec fn spec_parse_matrix_to(s: Seq<u8>) -> Result<UriModel, UriError> {
    if !starts_folded(s, matrix_to_prefix()) {
        Err(UriError::Scheme)
    } else {
        let end = stop_at(s, 20, Stops::ToPath);
        match decoded(Seq::empty(), s.subrange(20, end)) {
            Some(id) => match sigil_kind(id) {
                Some(kind) => if !target_ok(kind, id) {
                    Err(UriError::Identifier)
                } else if end < s.len() && s[end] == b'/' {
                    to_event(s, end, kind, id)
                } else {
                    with_query(s, end, Stops::ToItem, kind, id, None)
                },
                None => Err(UriError::Identifier),
            },
            None => Err(UriError::Identifier),
        }
    }
}

/// ID-9, ID-12, HS-3. What a link names when it is a Matrix link of either
/// form, and nothing when it is neither.
pub closed spec fn spec_parse_link(s: Seq<u8>) -> Option<UriModel> {
    match spec_parse_matrix(s) {
        Ok(m) => Some(m),
        Err(_) => match spec_parse_matrix_to(s) {
            Ok(m) => Some(m),
            Err(_) => None,
        },
    }
}

/// The byte before a query item: `?` before the first and `&` before the
/// others.
spec fn separator(first: bool) -> u8 {
    if first {
        b'?'
    } else {
        b'&'
    }
}

/// ID-11, ID-15. The query `format` writes: a `via` item for each routing
/// server in order, then the action, each after its separator. A server name
/// is written as it stands, since its grammar holds no byte a query item
/// cannot (ID-15).
spec fn format_query(servers: Seq<Seq<u8>>, action: Option<UriAction>, first: bool) -> Seq<u8>
    decreases servers.len(),
{
    if servers.len() == 0 {
        match action {
            Some(action) => seq![separator(first)] + action_item(action),
            None => Seq::empty(),
        }
    } else {
        seq![separator(first)] + (via_word() + (servers[0] + format_query(
            servers.skip(1),
            action,
            false,
        )))
    }
}

/// ID-11, ID-15. What `format` writes after the first identifier: the event,
/// if the value names one, and the query.
spec fn format_rest(m: UriModel) -> Seq<u8> {
    match m.event {
        Some(event) => seq![b'/', b'e', b'/'] + (to_encode(event.skip(1)) + format_query(
            m.via,
            m.action,
            true,
        )),
        None => format_query(m.via, m.action, true),
    }
}

/// ID-11, ID-15. A value written as a `matrix:` URI: the scheme, the type,
/// `/`, the identifier without its sigil, then `/e/` and the event ID
/// without its sigil if the value names an event, then the query. An
/// identifier is encoded as `to_encode` writes it, the encoding of the
/// writer of `matrix.to` links (ID-13), and a server name stands as it is:
/// the text ruma's `MatrixUri` writes, so the URI is the one a plain
/// matrix-rust-sdk client writes (D23), except for a `%` in an identifier,
/// which is encoded so that the URI reads back.
pub closed spec fn spec_format(m: UriModel) -> Seq<u8> {
    matrix_scheme() + (type_word(m.kind) + (seq![b'/'] + (to_encode(m.id.skip(1)) + format_rest(
        m,
    ))))
}

/// What `format` writes of the first entity: its type, `/` and the
/// identifier without its sigil.
spec fn path_of(kind: UriKind, id: Seq<u8>) -> Seq<u8> {
    type_word(kind) + (seq![b'/'] + to_encode(id.skip(1)))
}

/// What `format` writes of the event: `/e/` and the event ID without its
/// sigil, or nothing.
spec fn event_of(event: Option<Seq<u8>>) -> Seq<u8> {
    match event {
        Some(event) => seq![b'/', b'e', b'/'] + to_encode(event.skip(1)),
        None => Seq::empty(),
    }
}

/// ID-13. The query a `matrix.to` link carries: a `via` item for each
/// routing server in order, each after its separator and written as it
/// stands, since a server name holds no byte a query item cannot.
spec fn format_to_query(servers: Seq<Seq<u8>>, first: bool) -> Seq<u8>
    decreases servers.len(),
{
    if servers.len() == 0 {
        Seq::empty()
    } else {
        seq![separator(first)] + (via_word() + (servers[0] + format_to_query(
            servers.skip(1),
            false,
        )))
    }
}

/// ID-13. What the writer of `matrix.to` links writes of the event: `/` and
/// the event ID, sigil included, or nothing.
spec fn to_event_part(event: Option<Seq<u8>>) -> Seq<u8> {
    match event {
        Some(event) => seq![b'/'] + to_encode(event),
        None => Seq::empty(),
    }
}

/// ID-13. A value written as a `matrix.to` link: `https://matrix.to/#/`, the
/// identifier with its sigil, then `/` and the event ID with its sigil if
/// the value names an event, then `?via=` and `&via=` items for the routing
/// servers. Identifiers are encoded as `to_encode` writes them and server
/// names stand as they are. A `matrix.to` link names no action, so none is
/// written.
pub closed spec fn spec_format_matrix_to(m: UriModel) -> Seq<u8> {
    matrix_to_prefix() + (to_encode(m.id) + (to_event_part(m.event) + format_to_query(m.via, true)))
}

/// ID-13. A value without its action: what a `matrix.to` link says of it.
pub open spec fn without_action(m: UriModel) -> UriModel {
    UriModel { kind: m.kind, id: m.id, event: m.event, action: None, via: m.via }
}

/// ID-14. The bytes of each server name of a list.
pub open spec fn server_bytes(servers: Seq<ServerName>) -> Seq<Seq<u8>> {
    Seq::new(servers.len(), |i: int| servers[i]@)
}

/// The server names a list of byte strings holds.
spec fn names(routes: Seq<Vec<u8>>) -> Seq<Seq<u8>> {
    Seq::new(routes.len(), |i: int| routes[i]@)
}

/// The bytes of an event ID that may be absent.
spec fn event_view(event: Option<Vec<u8>>) -> Option<Seq<u8>> {
    match event {
        Some(event) => Some(event@),
        None => None,
    }
}

/// Whether every byte is ASCII.
spec fn ascii(s: Seq<u8>) -> bool {
    forall|k: int| 0 <= k < s.len() ==> #[trigger] s[k] < 128
}

/// Whether an answer of a parser is the one its specification gives: the
/// value it names, or the reason it gives.
pub open spec fn answers(r: Result<MatrixUri, UriError>, want: Result<UriModel, UriError>) -> bool {
    match r {
        Ok(uri) => want == Ok::<UriModel, UriError>(uri@),
        Err(reason) => want == Err::<UriModel, UriError>(reason),
    }
}

/// What a Matrix link names, as a spec value: identifiers are their UTF-8
/// bytes, sigil included.
pub ghost struct UriModel {
    /// What the first identifier is.
    pub kind: UriKind,
    /// The first identifier.
    pub id: Seq<u8>,
    /// The event ID, when the link names an event in the room.
    pub event: Option<Seq<u8>>,
    /// The action the link asks for.
    pub action: Option<UriAction>,
    /// The servers to reach the room through, in the link's order.
    pub via: Seq<Seq<u8>>,
}

/// What the query items read so far gave.
pub ghost struct QueryModel {
    /// The routing servers, in order.
    pub via: Seq<Seq<u8>>,
    /// The action.
    pub action: Option<UriAction>,
}

/// The bytes that end a piece of a link's text.
#[derive(Clone, Copy)]
enum Stops {
    /// A piece of a `matrix:` URI's path: `/`, `?` and `#`.
    Path,
    /// A query item of a `matrix:` URI: `&` and `#`.
    Item,
    /// A piece of a `matrix.to` link's path: `/` and `?`.
    ToPath,
    /// A query item of a `matrix.to` link: `&`.
    ToItem,
}

/// What a Matrix link names first.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UriKind {
    /// A user (`u`, sigil `@`).
    User,
    /// A room by an alias (`r`, sigil `#`).
    RoomAlias,
    /// A room by its ID (`roomid`, sigil `!`).
    RoomId,
}

/// What a `matrix:` URI asks the client to do with what it names. The client
/// asks the user before it does either.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UriAction {
    /// Join the room (`action=join`).
    Join,
    /// Open a direct chat with the user (`action=chat`).
    Chat,
}

/// Why a text is no Matrix link of the form asked for. The parser's
/// specification says which reason a text gets: the first that applies, in
/// the order the text is read.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UriError {
    /// The text does not start with `matrix:`, or with
    /// `https://matrix.to/#/`.
    Scheme,
    /// The path is not one entity of a known type, or a room and an event.
    Path,
    /// An identifier is not percent-encoded UTF-8 that its grammar accepts.
    Identifier,
    /// The value of a `via` item is not a percent-encoded server name.
    Via,
}

/// What a `matrix:` URI or a `matrix.to` link names. The identifiers are
/// UTF-8 bytes, sigil included, that the parser of their kind accepts.
pub struct MatrixUri {
    kind: UriKind,
    id: Vec<u8>,
    event: Option<Vec<u8>>,
    action: Option<UriAction>,
    via: Vec<Vec<u8>>,
}

impl View for MatrixUri {
    type V = UriModel;

    open spec fn view(&self) -> UriModel {
        self.model()
    }
}

/// Whether `b` ends a piece of the text.
fn stops(class: Stops, b: u8) -> (r: bool)
    ensures
        r == is_stop(class, b),
{
    match class {
        Stops::Path => b == b'/' || b == b'?' || b == b'#',
        Stops::Item => b == b'&' || b == b'#',
        Stops::ToPath => b == b'/' || b == b'?',
        Stops::ToItem => b == b'&',
    }
}

/// Where the piece of `b` that starts at `from` ends.
fn scan(b: &[u8], from: usize, class: Stops) -> (end: usize)
    requires
        from <= b@.len(),
    ensures
        end == stop_at(b@, from as int, class),
        from <= end <= b@.len(),
{
    let mut k = from;
    while k < b.len() && !stops(class, b[k])
        invariant
            from <= k <= b@.len(),
            stop_at(b@, from as int, class) == stop_at(b@, k as int, class),
        decreases b@.len() - k,
    {
        k += 1;
    }
    k
}

/// A byte with an upper-case letter turned into its lower-case one.
fn lower_of(b: u8) -> (r: u8)
    ensures
        r == lower(b),
{
    if b'A' <= b && b <= b'Z' {
        b + 32
    } else {
        b
    }
}

/// Whether `b` starts with `word`, letters compared without their case.
fn starts_with_folded(b: &[u8], word: &[u8]) -> (r: bool)
    ensures
        r == starts_folded(b@, word@),
{
    if b.len() < word.len() {
        return false;
    }
    let mut k: usize = 0;
    while k < word.len()
        invariant
            k <= word@.len() <= b@.len(),
            forall|j: int| 0 <= j < k ==> lower(#[trigger] b@[j]) == lower(word@[j]),
        decreases word@.len() - k,
    {
        if lower_of(b[k]) != lower_of(word[k]) {
            return false;
        }
        k += 1;
    }
    true
}

/// Whether `b[start..end]` is `word`.
fn range_is(b: &[u8], start: usize, end: usize, word: &[u8]) -> (r: bool)
    requires
        start <= end <= b@.len(),
    ensures
        r == (b@.subrange(start as int, end as int) == word@),
{
    if end - start != word.len() {
        return false;
    }
    let ghost piece = b@.subrange(start as int, end as int);
    let mut k: usize = 0;
    while k < word.len()
        invariant
            k <= word@.len(),
            word@.len() == end - start,
            start <= end <= b@.len(),
            piece == b@.subrange(start as int, end as int),
            forall|j: int| 0 <= j < k ==> piece[j] == #[trigger] word@[j],
        decreases word@.len() - k,
    {
        if b[start + k] != word[k] {
            assert(piece[k as int] != word@[k as int]);
            return false;
        }
        k += 1;
    }
    assert(piece =~= word@);
    true
}

/// The kind the type `b[start..end]` names.
fn first_type_of(b: &[u8], start: usize, end: usize) -> (r: Option<UriKind>)
    requires
        start <= end <= b@.len(),
    ensures
        r == first_type(b@.subrange(start as int, end as int)),
{
    let user: [u8; 1] = [b'u'];
    let user_old: [u8; 4] = [b'u', b's', b'e', b'r'];
    let alias: [u8; 1] = [b'r'];
    let alias_old: [u8; 4] = [b'r', b'o', b'o', b'm'];
    let room_id: [u8; 6] = [b'r', b'o', b'o', b'm', b'i', b'd'];
    proof {
        assert(user@ =~= seq![b'u']);
        assert(user_old@ =~= seq![b'u', b's', b'e', b'r']);
        assert(alias@ =~= seq![b'r']);
        assert(alias_old@ =~= seq![b'r', b'o', b'o', b'm']);
        assert(room_id@ =~= seq![b'r', b'o', b'o', b'm', b'i', b'd']);
    }
    if range_is(b, start, end, user.as_slice()) || range_is(b, start, end, user_old.as_slice()) {
        Some(UriKind::User)
    } else if range_is(b, start, end, alias.as_slice()) || range_is(
        b,
        start,
        end,
        alias_old.as_slice(),
    ) {
        Some(UriKind::RoomAlias)
    } else if range_is(b, start, end, room_id.as_slice()) {
        Some(UriKind::RoomId)
    } else {
        None
    }
}

/// Whether the type `b[start..end]` names an event.
fn is_event_type(b: &[u8], start: usize, end: usize) -> (r: bool)
    requires
        start <= end <= b@.len(),
    ensures
        r == event_type(b@.subrange(start as int, end as int)),
{
    let event: [u8; 1] = [b'e'];
    let event_old: [u8; 5] = [b'e', b'v', b'e', b'n', b't'];
    proof {
        assert(event@ =~= seq![b'e']);
        assert(event_old@ =~= seq![b'e', b'v', b'e', b'n', b't']);
    }
    range_is(b, start, end, event.as_slice()) || range_is(b, start, end, event_old.as_slice())
}

/// The sigil of a kind.
fn sigil(kind: UriKind) -> (r: u8)
    ensures
        r == sigil_of(kind),
{
    match kind {
        UriKind::User => b'@',
        UriKind::RoomAlias => b'#',
        UriKind::RoomId => b'!',
    }
}

/// The identifier the percent-encoded `b[start..end]` stands for, after
/// `sigil` when the form leaves the sigil out.
fn decode(b: &[u8], start: usize, end: usize, sigil: Option<u8>) -> (r: Option<Vec<u8>>)
    requires
        start <= end <= b@.len(),
    ensures
        match r {
            Some(id) => decoded(prefix_of(sigil), b@.subrange(start as int, end as int)) == Some(
                id@,
            ),
            None => decoded(prefix_of(sigil), b@.subrange(start as int, end as int)) is None,
        },
{
    let mut id: Vec<u8> = Vec::new();
    if let Some(sigil) = sigil {
        id.push(sigil);
    }
    assert(id@ =~= prefix_of(sigil));
    if pct_decode_onto(b, start, end, &mut id) {
        Some(id)
    } else {
        None
    }
}

/// Whether `id` is an identifier of `kind` (ID-9): UTF-8 that the kind's
/// grammar accepts.
fn target_check(kind: UriKind, id: &[u8]) -> (r: bool)
    ensures
        r == target_ok(kind, id@),
{
    if !utf8_ok(id) {
        return false;
    }
    proof {
        assert(id@.subrange(0, id@.len() as int) =~= id@);
        if room_id_has_domain(id@) {
            lemma_delimited_is_opaque(id@, b'!');
        }
    }
    match kind {
        UriKind::User => delimited_split(id, 0, id.len(), b'@').is_ok(),
        UriKind::RoomAlias => delimited_split(id, 0, id.len(), b'#').is_ok(),
        UriKind::RoomId => opaque_check(id, 0, id.len(), b'!').is_ok(),
    }
}

/// Whether `event` is an event ID (ID-9): UTF-8 that the grammar accepts.
fn event_check(event: &[u8]) -> (r: bool)
    ensures
        r == event_ok(event@),
{
    if !utf8_ok(event) {
        return false;
    }
    proof {
        assert(event@.subrange(0, event@.len() as int) =~= event@);
    }
    opaque_check(event, 0, event.len(), b'$').is_ok()
}

/// Whether `name` is a server name.
fn server_name_check(name: &[u8]) -> (r: bool)
    ensures
        r == server_name_ok(name@),
{
    proof {
        assert(name@.subrange(0, name@.len() as int) =~= name@);
    }
    server_name_split(name, 0, name.len()).is_some()
}

/// The kind the sigil of `id` names.
fn sigil_kind_of(id: &[u8]) -> (r: Option<UriKind>)
    ensures
        r == sigil_kind(id@),
{
    let len = id.len();
    if len == 0 {
        None
    } else if id[0] == b'@' {
        Some(UriKind::User)
    } else if id[0] == b'#' {
        Some(UriKind::RoomAlias)
    } else if id[0] == b'!' {
        Some(UriKind::RoomId)
    } else {
        None
    }
}

/// The action of the item `b[start..end]`, if the item is exactly
/// `action=join` or `action=chat`.
fn action_of(b: &[u8], start: usize, end: usize) -> (r: Option<UriAction>)
    requires
        start <= end <= b@.len(),
    ensures
        r == (if b@.subrange(start as int, end as int) == action_item(UriAction::Join) {
            Some(UriAction::Join)
        } else if b@.subrange(start as int, end as int) == action_item(UriAction::Chat) {
            Some(UriAction::Chat)
        } else {
            None
        }),
{
    let join: [u8; 11] = [b'a', b'c', b't', b'i', b'o', b'n', b'=', b'j', b'o', b'i', b'n'];
    let chat: [u8; 11] = [b'a', b'c', b't', b'i', b'o', b'n', b'=', b'c', b'h', b'a', b't'];
    proof {
        assert(join@ =~= action_item(UriAction::Join));
        assert(chat@ =~= action_item(UriAction::Chat));
    }
    if range_is(b, start, end, join.as_slice()) {
        Some(UriAction::Join)
    } else if range_is(b, start, end, chat.as_slice()) {
        Some(UriAction::Chat)
    } else {
        None
    }
}

/// What the query items of `b` from `from` give: the routing servers and the
/// action.
fn read_query_of(b: &[u8], from: usize, class: Stops) -> (r: Result<
    (Vec<Vec<u8>>, Option<UriAction>),
    UriError,
>)
    requires
        from <= b@.len(),
    ensures
        match r {
            Ok((routes, action)) => {
                &&& read_query(b@, from as int, class, no_query()) == Ok::<QueryModel, UriError>(
                    QueryModel { via: names(routes@), action },
                )
                &&& forall|i: int| 0 <= i < routes@.len() ==> server_name_ok(#[trigger] routes@[i]@)
            },
            Err(reason) => read_query(b@, from as int, class, no_query()) == Err::<
                QueryModel,
                UriError,
            >(reason),
        },
{
    let len = b.len();
    let mut routes: Vec<Vec<u8>> = Vec::new();
    let mut action: Option<UriAction> = None;
    let mut at = from;
    proof {
        assert(names(routes@) =~= Seq::<Seq<u8>>::empty());
    }
    loop
        invariant
            from <= at <= len == b@.len(),
            read_query(b@, from as int, class, no_query()) == read_query(
                b@,
                at as int,
                class,
                QueryModel { via: names(routes@), action },
            ),
            forall|i: int| 0 <= i < routes@.len() ==> server_name_ok(#[trigger] routes@[i]@),
        decreases len - at,
    {
        let end = scan(b, at, class);
        let ghost item = b@.subrange(at as int, end as int);
        if end - at >= 4 && b[at] == b'v' && b[at + 1] == b'i' && b[at + 2] == b'a' && b[at + 3]
            == b'=' {
            assert(item[0] == b@[at as int] && item[1] == b@[at + 1] && item[2] == b@[at + 2]
                && item[3] == b@[at + 3]);
            assert(item.subrange(4, item.len() as int) =~= b@.subrange(at + 4, end as int));
            assert(prefix_of(None) + pct_decode(b@.subrange(at + 4, end as int))->0 =~= pct_decode(
                b@.subrange(at + 4, end as int),
            )->0);
            match decode(b, at + 4, end, None) {
                Some(name) => {
                    if !server_name_check(name.as_slice()) {
                        return Err(UriError::Via);
                    }
                    let ghost old_via = routes@;
                    routes.push(name);
                    assert(names(routes@) =~= names(old_via).push(name@));
                },
                None => {
                    return Err(UriError::Via);
                },
            }
        } else {
            assert(!is_via_item(item)) by {
                if item.len() >= 4 {
                    assert(item[0] == b@[at as int] && item[1] == b@[at + 1] && item[2] == b@[at
                        + 2] && item[3] == b@[at + 3]);
                }
            }
            if action.is_none() {
                action = action_of(b, at, end);
            }
        }
        if end < len && b[end] == b'&' {
            at = end + 1;
        } else {
            return Ok((routes, action));
        }
    }
}

/// The action a URI keeps of the one its query named.
fn kept_action_of(kind: UriKind, action: Option<UriAction>) -> (r: Option<UriAction>)
    ensures
        r == kept_action(kind, action),
{
    match (action, kind) {
        (Some(UriAction::Join), UriKind::RoomAlias | UriKind::RoomId) => Some(UriAction::Join),
        (Some(UriAction::Chat), UriKind::User) => Some(UriAction::Chat),
        _ => None,
    }
}

/// The value, once the path is read up to `end`.
fn with_query_of(
    b: &[u8],
    end: usize,
    class: Stops,
    kind: UriKind,
    id: Vec<u8>,
    event: Option<Vec<u8>>,
) -> (r: Result<MatrixUri, UriError>)
    requires
        end <= b@.len(),
        target_ok(kind, id@),
        event matches Some(event) ==> !(kind is User) && event_ok(event@),
    ensures
        answers(r, with_query(b@, end as int, class, kind, id@, event_view(event))),
        r matches Ok(uri) ==> uri_model_ok(uri@),
{
    let mut routes: Vec<Vec<u8>> = Vec::new();
    let mut named: Option<UriAction> = None;
    proof {
        assert(names(routes@) =~= Seq::<Seq<u8>>::empty());
    }
    if end < b.len() && b[end] == b'?' {
        match read_query_of(b, end + 1, class) {
            Ok((servers, action)) => {
                routes = servers;
                named = action;
            },
            Err(reason) => {
                return Err(reason);
            },
        }
    }
    let action = match class {
        Stops::Item => kept_action_of(kind, named),
        _ => None,
    };
    let uri = MatrixUri { kind, id, event, action, via: routes };
    proof {
        use_type_invariant(&uri);
        assert(uri.model().via =~= names(routes@));
    }
    Ok(uri)
}

/// Where the path of the `matrix:` URI `b` starts.
fn path_start_of(b: &[u8]) -> (r: Option<usize>)
    requires
        b@.len() >= 7,
    ensures
        match r {
            Some(start) => path_start(b@) == Some(start as int) && start <= b@.len(),
            None => path_start(b@) is None,
        },
{
    let len = b.len();
    if len >= 9 && b[7] == b'/' && b[8] == b'/' {
        let end = scan(b, 9, Stops::Path);
        if end < len && b[end] == b'/' {
            Some(end + 1)
        } else {
            None
        }
    } else {
        Some(7)
    }
}

/// What the second entity of a `matrix:` URI adds, from the `/` at `slash`.
fn event_entity_of(b: &[u8], slash: usize, kind: UriKind, id: Vec<u8>) -> (r: Result<
    MatrixUri,
    UriError,
>)
    requires
        slash < b@.len(),
        target_ok(kind, id@),
    ensures
        answers(r, event_entity(b@, slash as int, kind, id@)),
        r matches Ok(uri) ==> uri_model_ok(uri@),
{
    let len = b.len();
    let type_end = scan(b, slash + 1, Stops::Path);
    if type_end >= len || b[type_end] != b'/' {
        return Err(UriError::Path);
    }
    let end = scan(b, type_end + 1, Stops::Path);
    if (end < len && b[end] == b'/') || matches!(kind, UriKind::User) || !is_event_type(
        b,
        slash + 1,
        type_end,
    ) {
        return Err(UriError::Path);
    }
    match decode(b, type_end + 1, end, Some(b'$')) {
        Some(event) => {
            if event_check(event.as_slice()) {
                with_query_of(b, end, Stops::Item, kind, id, Some(event))
            } else {
                Err(UriError::Identifier)
            }
        },
        None => Err(UriError::Identifier),
    }
}

/// What the path of the `matrix:` URI `b` from `start` names.
fn entities_of(b: &[u8], start: usize) -> (r: Result<MatrixUri, UriError>)
    requires
        start <= b@.len(),
    ensures
        answers(r, entities(b@, start as int)),
        r matches Ok(uri) ==> uri_model_ok(uri@),
{
    let len = b.len();
    let type_end = scan(b, start, Stops::Path);
    if type_end >= len || b[type_end] != b'/' {
        return Err(UriError::Path);
    }
    let end = scan(b, type_end + 1, Stops::Path);
    match first_type_of(b, start, type_end) {
        Some(kind) => match decode(b, type_end + 1, end, Some(sigil(kind))) {
            Some(id) => {
                if !target_check(kind, id.as_slice()) {
                    Err(UriError::Identifier)
                } else if end < len && b[end] == b'/' {
                    event_entity_of(b, end, kind, id)
                } else {
                    with_query_of(b, end, Stops::Item, kind, id, None)
                }
            },
            None => Err(UriError::Identifier),
        },
        None => Err(UriError::Path),
    }
}

/// What follows the identifier of a `matrix.to` link at the `/` at `slash`.
fn to_event_of(b: &[u8], slash: usize, kind: UriKind, id: Vec<u8>) -> (r: Result<
    MatrixUri,
    UriError,
>)
    requires
        slash < b@.len(),
        target_ok(kind, id@),
    ensures
        answers(r, to_event(b@, slash as int, kind, id@)),
        r matches Ok(uri) ==> uri_model_ok(uri@),
{
    let len = b.len();
    let end = scan(b, slash + 1, Stops::ToPath);
    if (end < len && b[end] == b'/') || matches!(kind, UriKind::User) {
        return Err(UriError::Path);
    }
    match decode(b, slash + 1, end, None) {
        Some(event) => {
            if event_check(event.as_slice()) {
                with_query_of(b, end, Stops::ToItem, kind, id, Some(event))
            } else {
                Err(UriError::Identifier)
            }
        },
        None => Err(UriError::Identifier),
    }
}

/// Appends `word` to `out`.
fn push_word(out: &mut Vec<u8>, word: &[u8])
    requires
        ascii(old(out)@),
        ascii(word@),
    ensures
        final(out)@ == old(out)@ + word@,
        ascii(final(out)@),
{
    let ghost base = out@;
    let mut k: usize = 0;
    while k < word.len()
        invariant
            k <= word@.len(),
            out@ == base + word@.subrange(0, k as int),
        decreases word@.len() - k,
    {
        out.push(word[k]);
        proof {
            assert(base + word@.subrange(0, k + 1) =~= (base + word@.subrange(0, k as int)).push(
                word@[k as int],
            ));
        }
        k += 1;
    }
    proof {
        assert(word@.subrange(0, word@.len() as int) =~= word@);
    }
}

/// Appends the type `format` writes for `kind`.
fn push_type(out: &mut Vec<u8>, kind: UriKind)
    requires
        ascii(old(out)@),
    ensures
        final(out)@ == old(out)@ + type_word(kind),
        ascii(final(out)@),
{
    match kind {
        UriKind::User => {
            let word: [u8; 1] = [b'u'];
            assert(word@ =~= type_word(kind));
            push_word(out, word.as_slice());
        },
        UriKind::RoomAlias => {
            let word: [u8; 1] = [b'r'];
            assert(word@ =~= type_word(kind));
            push_word(out, word.as_slice());
        },
        UriKind::RoomId => {
            let word: [u8; 6] = [b'r', b'o', b'o', b'm', b'i', b'd'];
            assert(word@ =~= type_word(kind));
            push_word(out, word.as_slice());
        },
    }
}

/// Appends the separator of a query item: `?` before the first item and `&`
/// before the others.
fn push_separator(out: &mut Vec<u8>, first: bool)
    requires
        ascii(old(out)@),
    ensures
        final(out)@ == old(out)@.push(separator(first)),
        ascii(final(out)@),
{
    if first {
        out.push(b'?');
    } else {
        out.push(b'&');
    }
}

/// Appends the item that names `action`, after its separator.
fn push_action(out: &mut Vec<u8>, first: bool, action: UriAction)
    requires
        ascii(old(out)@),
    ensures
        final(out)@ == old(out)@ + (seq![separator(first)] + action_item(action)),
        ascii(final(out)@),
{
    let ghost before = out@;
    push_separator(out, first);
    match action {
        UriAction::Join => {
            let word: [u8; 11] = [b'a', b'c', b't', b'i', b'o', b'n', b'=', b'j', b'o', b'i', b'n'];
            assert(word@ =~= action_item(action));
            push_word(out, word.as_slice());
        },
        UriAction::Chat => {
            let word: [u8; 11] = [b'a', b'c', b't', b'i', b'o', b'n', b'=', b'c', b'h', b'a', b't'];
            assert(word@ =~= action_item(action));
            push_word(out, word.as_slice());
        },
    }
    assert(out@ =~= before + (seq![separator(first)] + action_item(action)));
}

/// Appends a `via` item for the server `name`, after its separator. The name
/// is written as it stands (ID-15).
fn push_via(out: &mut Vec<u8>, first: bool, name: &[u8])
    requires
        ascii(old(out)@),
        server_name_ok(name@),
    ensures
        final(out)@ == old(out)@ + (seq![separator(first)] + (via_word() + name@)),
        ascii(final(out)@),
{
    let ghost before = out@;
    let word: [u8; 4] = [b'v', b'i', b'a', b'='];
    proof {
        assert(word@ =~= via_word());
        lemma_server_name_plain(name@);
    }
    push_separator(out, first);
    push_word(out, word.as_slice());
    push_word(out, name);
    assert(out@ =~= before + (seq![separator(first)] + (via_word() + name@)));
}

/// Appends the query `format` writes: the routing servers, then the action.
fn push_query(out: &mut Vec<u8>, routes: &[Vec<u8>], action: Option<UriAction>)
    requires
        ascii(old(out)@),
        forall|i: int| 0 <= i < routes@.len() ==> server_name_ok(#[trigger] routes@[i]@),
    ensures
        final(out)@ == old(out)@ + format_query(names(routes@), action, true),
        ascii(final(out)@),
{
    let ghost head = out@;
    let ghost servers = names(routes@);
    proof {
        assert(servers.skip(0) =~= servers);
    }
    let mut i: usize = 0;
    while i < routes.len()
        invariant
            i <= routes@.len(),
            servers == names(routes@),
            ascii(out@),
            forall|j: int| 0 <= j < routes@.len() ==> server_name_ok(#[trigger] routes@[j]@),
            out@ + format_query(servers.skip(i as int), action, i == 0) == head + format_query(
                servers,
                action,
                true,
            ),
        decreases routes@.len() - i,
    {
        let ghost before = out@;
        let ghost rest = format_query(servers.skip(i + 1), action, false);
        let name = routes[i].as_slice();
        proof {
            assert(servers.skip(i as int)[0] == name@);
            assert(servers.skip(i as int).skip(1) =~= servers.skip(i + 1));
        }
        push_via(out, i == 0, name);
        proof {
            assert(out@ + rest =~= before + (seq![separator(i == 0)] + (via_word() + (name@
                + rest))));
        }
        i += 1;
    }
    match action {
        Some(action) => {
            let count = routes.len();
            push_action(out, count == 0, action);
        },
        None => {
            assert(out@ + Seq::<u8>::empty() =~= out@);
        },
    }
}

/// Appends the type of `kind`, `/` and the identifier `id` without its
/// sigil.
fn push_path(out: &mut Vec<u8>, kind: UriKind, id: &[u8])
    requires
        ascii(old(out)@),
        id@.len() >= 1,
    ensures
        final(out)@ == old(out)@ + path_of(kind, id@),
        ascii(final(out)@),
{
    let ghost before = out@;
    let slash: [u8; 1] = [b'/'];
    proof {
        assert(slash@ =~= seq![b'/']);
        assert(id@.subrange(1, id@.len() as int) =~= id@.skip(1));
    }
    push_type(out, kind);
    push_word(out, slash.as_slice());
    push_to_encoded(out, id, 1, id.len());
    assert(out@ =~= before + path_of(kind, id@));
}

/// Appends `/e/` and the event ID `event` without its sigil.
fn push_event(out: &mut Vec<u8>, event: &[u8])
    requires
        ascii(old(out)@),
        event@.len() >= 1,
    ensures
        final(out)@ == old(out)@ + event_of(Some(event@)),
        ascii(final(out)@),
{
    let ghost before = out@;
    let word: [u8; 3] = [b'/', b'e', b'/'];
    proof {
        assert(word@ =~= seq![b'/', b'e', b'/']);
        assert(event@.subrange(1, event@.len() as int) =~= event@.skip(1));
    }
    push_word(out, word.as_slice());
    push_to_encoded(out, event, 1, event.len());
    assert(out@ =~= before + event_of(Some(event@)));
}

/// Appends `b[start..end]` as the writer of `matrix.to` links encodes it.
fn push_to_encoded(out: &mut Vec<u8>, b: &[u8], start: usize, end: usize)
    requires
        start <= end <= b@.len(),
        ascii(old(out)@),
    ensures
        final(out)@ == old(out)@ + to_encode(b@.subrange(start as int, end as int)),
        ascii(final(out)@),
{
    proof {
        lemma_to_encode_bytes(b@.subrange(start as int, end as int));
    }
    to_encode_onto(b, start, end, out);
}

/// Appends the query a `matrix.to` link carries: the routing servers.
fn push_to_query(out: &mut Vec<u8>, routes: &[Vec<u8>])
    requires
        ascii(old(out)@),
        forall|i: int| 0 <= i < routes@.len() ==> server_name_ok(#[trigger] routes@[i]@),
    ensures
        final(out)@ == old(out)@ + format_to_query(names(routes@), true),
        ascii(final(out)@),
{
    let ghost head = out@;
    let ghost servers = names(routes@);
    let word: [u8; 4] = [b'v', b'i', b'a', b'='];
    proof {
        assert(word@ =~= via_word());
        assert(servers.skip(0) =~= servers);
    }
    let mut i: usize = 0;
    while i < routes.len()
        invariant
            i <= routes@.len(),
            servers == names(routes@),
            word@ == via_word(),
            ascii(out@),
            forall|j: int| 0 <= j < routes@.len() ==> server_name_ok(#[trigger] routes@[j]@),
            out@ + format_to_query(servers.skip(i as int), i == 0) == head + format_to_query(
                servers,
                true,
            ),
        decreases routes@.len() - i,
    {
        let ghost before = out@;
        let ghost rest = format_to_query(servers.skip(i + 1), false);
        let name = routes[i].as_slice();
        proof {
            assert(servers.skip(i as int)[0] == name@);
            assert(servers.skip(i as int).skip(1) =~= servers.skip(i + 1));
            lemma_server_name_plain(name@);
        }
        push_separator(out, i == 0);
        push_word(out, word.as_slice());
        push_word(out, name);
        proof {
            assert(out@ + rest =~= before + (seq![separator(i == 0)] + (via_word() + (name@
                + rest))));
        }
        i += 1;
    }
    proof {
        assert(out@ + Seq::<u8>::empty() =~= out@);
    }
}

/// The bytes `b`, copied.
fn copied(b: &[u8]) -> (v: Vec<u8>)
    ensures
        v@ == b@,
{
    let mut v: Vec<u8> = Vec::new();
    let mut k: usize = 0;
    while k < b.len()
        invariant
            k <= b@.len(),
            v@ == b@.subrange(0, k as int),
        decreases b@.len() - k,
    {
        v.push(b[k]);
        proof {
            assert(b@.subrange(0, k + 1) =~= b@.subrange(0, k as int).push(b@[k as int]));
        }
        k += 1;
    }
    proof {
        assert(b@.subrange(0, b@.len() as int) =~= b@);
    }
    v
}

/// The bytes of each server name of a list, in order.
fn route_bytes(servers: &[ServerName]) -> (routes: Vec<Vec<u8>>)
    ensures
        names(routes@) == server_bytes(servers@),
        forall|i: int| 0 <= i < routes@.len() ==> server_name_ok(#[trigger] routes@[i]@),
{
    let mut routes: Vec<Vec<u8>> = Vec::new();
    let mut k: usize = 0;
    proof {
        assert(names(routes@) =~= server_bytes(servers@.subrange(0, 0)));
    }
    while k < servers.len()
        invariant
            k <= servers@.len(),
            names(routes@) == server_bytes(servers@.subrange(0, k as int)),
            forall|i: int| 0 <= i < routes@.len() ==> server_name_ok(#[trigger] routes@[i]@),
        decreases servers@.len() - k,
    {
        let ghost before = routes@;
        let name = copied(servers[k].as_bytes());
        routes.push(name);
        proof {
            assert(names(routes@) =~= names(before).push(name@));
            assert(server_bytes(servers@.subrange(0, k + 1)) =~= server_bytes(
                servers@.subrange(0, k as int),
            ).push(servers@[k as int]@));
        }
        k += 1;
    }
    proof {
        assert(servers@.subrange(0, servers@.len() as int) =~= servers@);
    }
    routes
}

impl MatrixUri {
    /// What the value names.
    pub closed spec fn model(self) -> UriModel {
        UriModel {
            kind: self.kind,
            id: self.id@,
            event: event_view(self.event),
            action: self.action,
            via: names(self.via@),
        }
    }

    /// ID-9, ID-12. The identifiers are UTF-8 their grammars accept, an
    /// event follows only a room, the action fits, and the routing servers
    /// are server names.
    #[verifier::type_invariant]
    spec fn well_formed(self) -> bool {
        uri_model_ok(self.model())
    }

    /// Reads a `matrix:` URI.
    ///
    /// ID-9: the answer is the one `spec_parse_matrix` gives for the text's
    /// bytes. An accepted URI has a supported type sequence, each of its
    /// identifiers is percent-decoded UTF-8 that the matching identifier
    /// parser accepts, its `via` values are server names, and query items
    /// kyubi does not know are ignored. ID-3: no precondition and no panic.
    ///
    /// # Errors
    ///
    /// The first reason the text is no `matrix:` URI, in the order it is
    /// read: [`UriError::Scheme`], [`UriError::Path`],
    /// [`UriError::Identifier`], [`UriError::Via`].
    pub fn parse(s: &str) -> (r: Result<MatrixUri, UriError>)
        ensures
            answers(r, spec_parse_matrix(encode_utf8(s@))),
            r matches Ok(uri) ==> uri_model_ok(uri@),
    {
        let b = s.as_bytes();
        let scheme: [u8; 7] = [b'm', b'a', b't', b'r', b'i', b'x', b':'];
        proof {
            assert(scheme@ =~= matrix_scheme());
        }
        if !starts_with_folded(b, scheme.as_slice()) {
            return Err(UriError::Scheme);
        }
        match path_start_of(b) {
            Some(start) => entities_of(b, start),
            None => Err(UriError::Path),
        }
    }

    /// Reads an `https://matrix.to/#/` link.
    ///
    /// ID-12: the answer is the one `spec_parse_matrix_to` gives for the
    /// text's bytes. ID-3: no precondition and no panic.
    ///
    /// # Errors
    ///
    /// The first reason the text is no `matrix.to` link, in the order it is
    /// read: [`UriError::Scheme`], [`UriError::Identifier`],
    /// [`UriError::Path`], [`UriError::Via`].
    pub fn parse_matrix_to(s: &str) -> (r: Result<MatrixUri, UriError>)
        ensures
            answers(r, spec_parse_matrix_to(encode_utf8(s@))),
            r matches Ok(uri) ==> uri_model_ok(uri@),
    {
        let b = s.as_bytes();
        let len = b.len();
        let prefix: [u8; 20] = [
            b'h',
            b't',
            b't',
            b'p',
            b's',
            b':',
            b'/',
            b'/',
            b'm',
            b'a',
            b't',
            b'r',
            b'i',
            b'x',
            b'.',
            b't',
            b'o',
            b'/',
            b'#',
            b'/',
        ];
        proof {
            assert(prefix@ =~= matrix_to_prefix());
        }
        if !starts_with_folded(b, prefix.as_slice()) {
            return Err(UriError::Scheme);
        }
        let end = scan(b, 20, Stops::ToPath);
        proof {
            let piece = b@.subrange(20, end as int);
            if pct_decode(piece) is Some {
                assert(Seq::<u8>::empty() + pct_decode(piece)->0 =~= pct_decode(piece)->0);
            }
        }
        match decode(b, 20, end, None) {
            Some(id) => match sigil_kind_of(id.as_slice()) {
                Some(kind) => {
                    if !target_check(kind, id.as_slice()) {
                        Err(UriError::Identifier)
                    } else if end < len && b[end] == b'/' {
                        to_event_of(b, end, kind, id)
                    } else {
                        with_query_of(b, end, Stops::ToItem, kind, id, None)
                    }
                },
                None => Err(UriError::Identifier),
            },
            None => Err(UriError::Identifier),
        }
    }

    /// Reads a link that may be a Matrix link of either form.
    ///
    /// HS-3: the answer is a value exactly when the text is a `matrix:` URI
    /// or a `matrix.to` link the parsers accept, and then it is what that
    /// parser reads. Any other text, an ordinary link included, gives
    /// nothing.
    pub fn parse_link(s: &str) -> (r: Option<MatrixUri>)
        ensures
            match r {
                Some(uri) => spec_parse_link(encode_utf8(s@)) == Some(uri@),
                None => spec_parse_link(encode_utf8(s@)) is None,
            },
            r matches Some(uri) ==> uri_model_ok(uri@),
    {
        match MatrixUri::parse(s) {
            Ok(uri) => Some(uri),
            Err(_) => MatrixUri::parse_matrix_to(s).ok(),
        }
    }

    /// What the link names first.
    pub fn kind(&self) -> (kind: UriKind)
        ensures
            kind == self@.kind,
    {
        self.kind
    }

    /// The first identifier, sigil included: UTF-8 bytes that the parser of
    /// its kind accepts ([`super::UserId::parse`] for a user,
    /// [`super::RoomAlias::parse`] for an alias, [`super::RoomId::parse`] for
    /// a room ID).
    pub fn id(&self) -> (id: &[u8])
        ensures
            id@ == self@.id,
            target_ok(self@.kind, id@),
    {
        proof {
            use_type_invariant(self);
        }
        self.id.as_slice()
    }

    /// The event ID, sigil included, when the link names an event in the
    /// room: UTF-8 bytes that [`super::EventId::parse`] accepts.
    pub fn event(&self) -> (event: Option<&[u8]>)
        ensures
            match event {
                Some(event) => self@.event == Some(event@) && event_ok(event@),
                None => self@.event is None,
            },
            event is Some ==> !(self@.kind is User),
    {
        proof {
            use_type_invariant(self);
        }
        match &self.event {
            Some(event) => Some(event.as_slice()),
            None => None,
        }
    }

    /// The action the link asks for, when it names one that fits: `join` for
    /// a room, `chat` for a user. A `matrix.to` link has none.
    pub fn action(&self) -> (action: Option<UriAction>)
        ensures
            action == self@.action,
            action matches Some(action) ==> action_fits(self@.kind, action),
    {
        proof {
            use_type_invariant(self);
        }
        self.action
    }

    /// The servers to reach the room through, in the link's order: each is
    /// the bytes of a server name ([`super::ServerName::parse`] accepts it).
    pub fn via(&self) -> (routes: &[Vec<u8>])
        ensures
            routes@.len() == self@.via.len(),
            forall|i: int| 0 <= i < routes@.len() ==> (#[trigger] routes@[i])@ == self@.via[i],
            forall|i: int| 0 <= i < routes@.len() ==> server_name_ok(#[trigger] routes@[i]@),
    {
        proof {
            use_type_invariant(self);
            assert forall|i: int| 0 <= i < self.via@.len() implies server_name_ok(
                #[trigger] self.via@[i]@,
            ) by {
                assert(self.model().via[i] == self.via@[i]@);
            }
        }
        self.via.as_slice()
    }

    /// ID-9. Whether the link names an event in a room named by its alias, a
    /// form the specification deprecates.
    pub fn deprecated(&self) -> (r: bool)
        ensures
            r == deprecated_form(self@),
    {
        matches!(self.kind, UriKind::RoomAlias) && self.event.is_some()
    }

    /// Writes the value as a `matrix:` URI.
    ///
    /// ID-11: the text's bytes are `spec_format` of the value, and
    /// [`MatrixUri::parse`] reads them back as the same value
    /// (`lemma_id11_uri_round_trip`). ID-15: an identifier is written
    /// without its sigil and with the bytes ruma's `MatrixUri` leaves as
    /// themselves, the encoding [`MatrixUri::format_matrix_to`] uses, and a
    /// routing server as it stands, so the URI is the one a plain
    /// matrix-rust-sdk client writes (D23), except for a `%` in an
    /// identifier, which is encoded here so that the URI reads back.
    pub fn format(&self) -> (text: String)
        ensures
            encode_utf8(text@) == spec_format(self@),
    {
        proof {
            use_type_invariant(self);
            lemma_sigil_first(self.kind, self.id@);
            lemma_format_shape(self.model());
            assert forall|i: int| 0 <= i < self.via@.len() implies server_name_ok(
                #[trigger] self.via@[i]@,
            ) by {
                assert(self.model().via[i] == self.via@[i]@);
            }
        }
        let mut out: Vec<u8> = Vec::new();
        let scheme: [u8; 7] = [b'm', b'a', b't', b'r', b'i', b'x', b':'];
        proof {
            assert(scheme@ =~= matrix_scheme());
        }
        push_word(&mut out, scheme.as_slice());
        push_path(&mut out, self.kind, self.id.as_slice());
        match &self.event {
            Some(event) => {
                push_event(&mut out, event.as_slice());
            },
            None => {
                assert(out@ + Seq::<u8>::empty() =~= out@);
            },
        }
        push_query(&mut out, self.via.as_slice(), self.action);
        ascii_string(out.as_slice())
    }

    /// Writes the value as an `https://matrix.to/#/` link, for a mention or
    /// a permalink in a message.
    ///
    /// ID-13: the text's bytes are `spec_format_matrix_to` of the value, and
    /// [`MatrixUri::parse_matrix_to`] reads them back as the value without
    /// its action, which a `matrix.to` link cannot carry
    /// (`lemma_id13_matrix_to_round_trip`). An identifier is written with
    /// its sigil and with the bytes ruma's `MatrixToUri` leaves as
    /// themselves, so the link is the one a plain matrix-rust-sdk client
    /// writes (D23), except for a `%` in an identifier, which is encoded
    /// here so that the link reads back.
    pub fn format_matrix_to(&self) -> (text: String)
        ensures
            encode_utf8(text@) == spec_format_matrix_to(self@),
    {
        proof {
            use_type_invariant(self);
            assert forall|i: int| 0 <= i < self.via@.len() implies server_name_ok(
                #[trigger] self.via@[i]@,
            ) by {
                assert(self.model().via[i] == self.via@[i]@);
            }
        }
        let mut out: Vec<u8> = Vec::new();
        let prefix: [u8; 20] = [
            b'h',
            b't',
            b't',
            b'p',
            b's',
            b':',
            b'/',
            b'/',
            b'm',
            b'a',
            b't',
            b'r',
            b'i',
            b'x',
            b'.',
            b't',
            b'o',
            b'/',
            b'#',
            b'/',
        ];
        proof {
            assert(prefix@ =~= matrix_to_prefix());
        }
        push_word(&mut out, prefix.as_slice());
        let id = self.id.as_slice();
        proof {
            assert(id@.subrange(0, id@.len() as int) =~= id@);
        }
        push_to_encoded(&mut out, id, 0, id.len());
        let ghost head = out@;
        match &self.event {
            Some(event) => {
                let slash: [u8; 1] = [b'/'];
                let event = event.as_slice();
                proof {
                    assert(slash@ =~= seq![b'/']);
                    assert(event@.subrange(0, event@.len() as int) =~= event@);
                }
                push_word(&mut out, slash.as_slice());
                push_to_encoded(&mut out, event, 0, event.len());
                assert(out@ =~= head + to_event_part(Some(event@)));
            },
            None => {
                assert(out@ + Seq::<u8>::empty() =~= out@);
            },
        }
        push_to_query(&mut out, self.via.as_slice());
        proof {
            let m = self.model();
            assert(out@ =~= matrix_to_prefix() + (to_encode(m.id) + (to_event_part(m.event)
                + format_to_query(m.via, true))));
        }
        ascii_string(out.as_slice())
    }

    /// The link to a user.
    ///
    /// ID-14: the value names the user by the bytes of the user ID, and no
    /// event, action or routing server. It is well formed, as a parsed
    /// value is. No precondition and no panic.
    pub fn of_user(user: &UserId) -> (uri: MatrixUri)
        ensures
            uri@ == (UriModel {
                kind: UriKind::User,
                id: user@,
                event: None,
                action: None,
                via: Seq::empty(),
            }),
            uri_model_ok(uri@),
    {
        let id = copied(user.as_bytes());
        let via: Vec<Vec<u8>> = Vec::new();
        proof {
            vstd::utf8::encode_utf8_valid_utf8(user.text());
            assert(names(via@) =~= Seq::<Seq<u8>>::empty());
        }
        MatrixUri { kind: UriKind::User, id, event: None, action: None, via }
    }

    /// The link to a room by an alias.
    ///
    /// ID-14: the value names the room by the bytes of the alias, and no
    /// event, action or routing server: an alias is resolved through its
    /// own server. No precondition and no panic.
    pub fn of_alias(alias: &RoomAlias) -> (uri: MatrixUri)
        ensures
            uri@ == (UriModel {
                kind: UriKind::RoomAlias,
                id: alias@,
                event: None,
                action: None,
                via: Seq::empty(),
            }),
            uri_model_ok(uri@),
    {
        let id = copied(alias.as_bytes());
        let via: Vec<Vec<u8>> = Vec::new();
        proof {
            vstd::utf8::encode_utf8_valid_utf8(alias.text());
            assert(names(via@) =~= Seq::<Seq<u8>>::empty());
        }
        MatrixUri { kind: UriKind::RoomAlias, id, event: None, action: None, via }
    }

    /// The link to a room by its ID, with the servers to reach it through.
    ///
    /// ID-14: the value names the room by the bytes of the room ID and the
    /// routing servers by the bytes of the server names, in the order
    /// given, and no event or action. No precondition and no panic.
    pub fn of_room(room: &RoomId, via: &[ServerName]) -> (uri: MatrixUri)
        ensures
            uri@ == (UriModel {
                kind: UriKind::RoomId,
                id: room@,
                event: None,
                action: None,
                via: server_bytes(via@),
            }),
            uri_model_ok(uri@),
    {
        let id = copied(room.as_bytes());
        let routes = route_bytes(via);
        proof {
            vstd::utf8::encode_utf8_valid_utf8(room.text());
            assert forall|i: int| 0 <= i < names(routes@).len() implies server_name_ok(
                #[trigger] names(routes@)[i],
            ) by {
                assert(names(routes@)[i] == routes@[i]@);
            }
        }
        MatrixUri { kind: UriKind::RoomId, id, event: None, action: None, via: routes }
    }

    /// The link to an event in a room, a permalink, with the servers to
    /// reach the room through.
    ///
    /// ID-14: the value names the room by the bytes of the room ID, the
    /// event by the bytes of the event ID and the routing servers by the
    /// bytes of the server names, in the order given, and no action. No
    /// precondition and no panic.
    pub fn of_event(room: &RoomId, event: &EventId, via: &[ServerName]) -> (uri: MatrixUri)
        ensures
            uri@ == (UriModel {
                kind: UriKind::RoomId,
                id: room@,
                event: Some(event@),
                action: None,
                via: server_bytes(via@),
            }),
            uri_model_ok(uri@),
    {
        let id = copied(room.as_bytes());
        let event_id = copied(event.as_bytes());
        let routes = route_bytes(via);
        proof {
            vstd::utf8::encode_utf8_valid_utf8(room.text());
            vstd::utf8::encode_utf8_valid_utf8(event.text());
            assert forall|i: int| 0 <= i < names(routes@).len() implies server_name_ok(
                #[trigger] names(routes@)[i],
            ) by {
                assert(names(routes@)[i] == routes@[i]@);
            }
        }
        MatrixUri { kind: UriKind::RoomId, id, event: Some(event_id), action: None, via: routes }
    }
}

/// A piece that no byte before `end` ends, and that the byte at `end` or the
/// end of the text ends, ends at `end`.
proof fn lemma_stop_at(s: Seq<u8>, from: int, end: int, class: Stops)
    requires
        0 <= from <= end <= s.len(),
        forall|k: int| from <= k < end ==> !is_stop(class, #[trigger] s[k]),
        end == s.len() || is_stop(class, s[end]),
    ensures
        stop_at(s, from, class) == end,
    decreases end - from,
{
    if from < end {
        lemma_stop_at(s, from + 1, end, class);
    }
}

/// When the text from `from` on is `piece` and then `post`, where `piece`
/// holds no byte that ends a piece and `post` is empty or starts with one,
/// the piece that starts at `from` is `piece` and what follows it is `post`.
proof fn lemma_piece(s: Seq<u8>, from: int, piece: Seq<u8>, post: Seq<u8>, class: Stops)
    requires
        0 <= from <= s.len(),
        s.skip(from) == piece + post,
        forall|k: int| 0 <= k < piece.len() ==> !is_stop(class, #[trigger] piece[k]),
        post.len() == 0 || is_stop(class, post[0]),
    ensures
        stop_at(s, from, class) == from + piece.len(),
        from + piece.len() <= s.len(),
        s.subrange(from, from + piece.len()) == piece,
        s.skip(from + piece.len()) == post,
        post.len() > 0 ==> from + piece.len() < s.len() && s[from + piece.len()] == post[0],
        post.len() == 0 ==> from + piece.len() == s.len(),
{
    let end = from + piece.len();
    assert(s.skip(from).len() == piece.len() + post.len());
    assert forall|k: int| from <= k < end implies !is_stop(class, #[trigger] s[k]) by {
        assert(s[k] == s.skip(from)[k - from]);
        assert(s.skip(from)[k - from] == piece[k - from]);
    }
    if post.len() > 0 {
        assert(s[end] == s.skip(from)[end - from]);
        assert(s.skip(from)[end - from] == post[0]);
    }
    lemma_stop_at(s, from, end, class);
    assert(s.subrange(from, end) =~= piece) by {
        assert forall|j: int| 0 <= j < piece.len() implies s.subrange(from, end)[j] == piece[j] by {
            assert(s[from + j] == s.skip(from)[j]);
        }
    }
    assert(s.skip(end) =~= post) by {
        assert forall|j: int| 0 <= j < post.len() implies s.skip(end)[j] == post[j] by {
            assert(s[end + j] == s.skip(from)[piece.len() + j]);
        }
    }
}

/// What `format` writes, as the pieces the code appends one after another.
proof fn lemma_format_shape(m: UriModel)
    ensures
        spec_format(m) == matrix_scheme() + path_of(m.kind, m.id) + event_of(m.event)
            + format_query(m.via, m.action, true),
{
    let query = format_query(m.via, m.action, true);
    assert(format_rest(m) =~= event_of(m.event) + query);
    assert(spec_format(m) =~= matrix_scheme() + path_of(m.kind, m.id) + event_of(m.event) + query);
}

/// An identifier of a kind starts with the kind's sigil.
proof fn lemma_sigil_first(kind: UriKind, id: Seq<u8>)
    requires
        target_ok(kind, id),
    ensures
        id.len() >= 1,
        id[0] == sigil_of(kind),
{
}

/// The query `format` writes is empty, or starts with the separator and is
/// not empty.
proof fn lemma_format_query_start(servers: Seq<Seq<u8>>, action: Option<UriAction>, first: bool)
    ensures
        servers.len() == 0 && action is None ==> format_query(servers, action, first).len() == 0,
        servers.len() > 0 || action is Some ==> format_query(servers, action, first).len() > 0
            && format_query(servers, action, first)[0] == separator(first),
{
}

/// ID-11. Reading the query items `format` wrote gives the routing servers
/// and the action back, after what was read before.
proof fn lemma_read_formatted_query(
    s: Seq<u8>,
    from: int,
    servers: Seq<Seq<u8>>,
    action: Option<UriAction>,
    first: bool,
    acc: QueryModel,
)
    requires
        1 <= from <= s.len(),
        servers.len() > 0 || action is Some,
        s.skip(from - 1) == format_query(servers, action, first),
        forall|i: int| 0 <= i < servers.len() ==> server_name_ok(#[trigger] servers[i]),
        acc.action is None,
    ensures
        read_query(s, from, Stops::Item, acc) == Ok::<QueryModel, UriError>(
            QueryModel { via: acc.via + servers, action },
        ),
    decreases servers.len(),
{
    let whole = format_query(servers, action, first);
    assert(s.skip(from) =~= whole.skip(1));
    if servers.len() == 0 {
        let item = action_item(action->0);
        assert(whole.skip(1) =~= item);
        assert(s.skip(from) == item + Seq::<u8>::empty()) by {
            assert(item + Seq::<u8>::empty() =~= item);
        }
        lemma_piece(s, from, item, Seq::empty(), Stops::Item);
        assert(!is_via_item(item));
        assert(action_item(UriAction::Join) != action_item(UriAction::Chat)) by {
            assert(action_item(UriAction::Join)[7] != action_item(UriAction::Chat)[7]);
        }
        assert(acc.via + servers =~= acc.via);
    } else {
        let name = servers[0];
        let rest = format_query(servers.skip(1), action, false);
        let item = via_word() + name;
        assert(whole.skip(1) =~= item + rest);
        lemma_format_query_start(servers.skip(1), action, false);
        lemma_server_name_plain(name);
        assert forall|k: int| 0 <= k < item.len() implies !is_stop(
            Stops::Item,
            #[trigger] item[k],
        ) by {
            if k >= 4 {
                assert(item[k] == name[k - 4]);
            }
        }
        lemma_piece(s, from, item, rest, Stops::Item);
        let end = from + item.len();
        let next = QueryModel { via: acc.via.push(name), action: acc.action };
        lemma_read_via_item(name, acc);
        if servers.len() == 1 && action is None {
            assert(rest.len() == 0);
            assert(acc.via.push(name) =~= acc.via + servers);
        } else {
            assert(rest.len() > 0 && rest[0] == b'&');
            assert(servers.skip(1).len() > 0 || action is Some);
            lemma_read_formatted_query(s, end + 1, servers.skip(1), action, false, next);
            assert(next.via + servers.skip(1) =~= acc.via + servers);
        }
    }
}

/// ID-11. The query `format` wrote, read from the end of the path, gives the
/// value's routing servers and action.
proof fn lemma_formatted_query(s: Seq<u8>, end: int, m: UriModel)
    requires
        uri_model_ok(m),
        0 <= end <= s.len(),
        s.skip(end) == format_query(m.via, m.action, true),
    ensures
        with_query(s, end, Stops::Item, m.kind, m.id, m.event) == Ok::<UriModel, UriError>(m),
{
    let query = format_query(m.via, m.action, true);
    lemma_format_query_start(m.via, m.action, true);
    if m.via.len() == 0 && m.action is None {
        assert(end == s.len());
        assert(no_query().via =~= m.via);
    } else {
        assert(s[end] == s.skip(end)[0]);
        assert(s.skip(end + 1 - 1) == query);
        lemma_read_formatted_query(s, end + 1, m.via, m.action, true, no_query());
        assert(no_query().via + m.via =~= m.via);
    }
}

/// ID-11. The event and the query `format` wrote, read from the `/` after
/// the first identifier, give the value.
proof fn lemma_formatted_event(s: Seq<u8>, end: int, m: UriModel)
    requires
        uri_model_ok(m),
        m.event is Some,
        0 <= end <= s.len(),
        s.skip(end) == format_rest(m),
    ensures
        end < s.len(),
        s[end] == b'/',
        event_entity(s, end, m.kind, m.id) == Ok::<UriModel, UriError>(m),
{
    let event = m.event->0;
    let encoded = to_encode(event.skip(1));
    let query = format_query(m.via, m.action, true);
    let slash = seq![b'/'];
    let word = seq![b'e'];
    assert(format_rest(m) =~= slash + (word + (slash + (encoded + query))));
    assert(s.skip(end).len() >= 3);
    assert(s[end] == s.skip(end)[0]);
    assert(s.skip(end + 1) =~= word + (slash + (encoded + query))) by {
        assert(s.skip(end + 1) =~= s.skip(end).skip(1));
    }
    lemma_piece(s, end + 1, word, slash + (encoded + query), Stops::Path);
    let type_end: int = end + 2;
    assert(s.skip(type_end + 1) =~= encoded + query) by {
        assert(s.skip(type_end + 1) =~= s.skip(type_end).skip(1));
    }
    lemma_to_encode_bytes(event.skip(1));
    lemma_format_query_start(m.via, m.action, true);
    lemma_piece(s, type_end + 1, encoded, query, Stops::Path);
    let event_end: int = type_end + 1 + encoded.len();
    lemma_to_round_trip(event.skip(1));
    assert(seq![b'$'] + event.skip(1) =~= event);
    assert(event_type(word));
    lemma_formatted_query(s, event_end, m);
}

/// The type `format` writes names its kind, holds no byte that ends a piece
/// and does not start with `/`.
proof fn lemma_type_word(kind: UriKind)
    ensures
        first_type(type_word(kind)) == Some(kind),
        type_word(kind).len() >= 1,
        type_word(kind)[0] != b'/',
        forall|k: int|
            0 <= k < type_word(kind).len() ==> !is_stop(Stops::Path, #[trigger] type_word(kind)[k]),
{
    let word = type_word(kind);
    match kind {
        UriKind::User => {
            assert(word.len() == 1);
        },
        UriKind::RoomAlias => {
            assert(word.len() == 1);
            assert(word[0] != seq![b'u'][0]);
        },
        UriKind::RoomId => {
            assert(word.len() == 6);
        },
    }
}

/// ID-11. The path and the query `format` wrote, read from where the path
/// starts, give the value.
proof fn lemma_formatted_entities(s: Seq<u8>, start: int, m: UriModel)
    requires
        uri_model_ok(m),
        0 <= start <= s.len(),
        s.skip(start) == type_word(m.kind) + (seq![b'/'] + (to_encode(m.id.skip(1)) + format_rest(
            m,
        ))),
    ensures
        entities(s, start) == Ok::<UriModel, UriError>(m),
{
    let word = type_word(m.kind);
    let encoded = to_encode(m.id.skip(1));
    let rest = format_rest(m);
    let slash = seq![b'/'];
    lemma_sigil_first(m.kind, m.id);
    lemma_type_word(m.kind);
    // The type.
    lemma_piece(s, start, word, slash + (encoded + rest), Stops::Path);
    let type_end: int = start + word.len();
    assert(s[type_end] == b'/');
    // The identifier.
    assert(s.skip(type_end + 1) =~= encoded + rest) by {
        assert(s.skip(type_end + 1) =~= s.skip(type_end).skip(1));
    }
    lemma_to_encode_bytes(m.id.skip(1));
    lemma_format_query_start(m.via, m.action, true);
    lemma_piece(s, type_end + 1, encoded, rest, Stops::Path);
    let end: int = type_end + 1 + encoded.len();
    lemma_to_round_trip(m.id.skip(1));
    assert(seq![sigil_of(m.kind)] + m.id.skip(1) =~= m.id);
    assert(decoded(seq![sigil_of(m.kind)], s.subrange(type_end + 1, end)) == Some(m.id));
    if m.event is Some {
        lemma_formatted_event(s, end, m);
    } else {
        lemma_formatted_query(s, end, m);
        assert(!(end < s.len() && s[end] == b'/'));
    }
}

/// ID-11. Reading what `format` wrote gives the value back: for every
/// well-formed value `m`, the `matrix:` URI `spec_format(m)` is accepted and
/// names `m`. The reverse is not claimed: a text that is not written as
/// `format` writes it (another case of the scheme, an authority, a fragment,
/// other percent-encoding, the drafts' types, unknown query items) reads as
/// a value whose `format` is another text.
pub proof fn lemma_id11_uri_round_trip(m: UriModel)
    requires
        uri_model_ok(m),
    ensures
        spec_parse_matrix(spec_format(m)) == Ok::<UriModel, UriError>(m),
{
    let s = spec_format(m);
    let scheme = matrix_scheme();
    let path = type_word(m.kind) + (seq![b'/'] + (to_encode(m.id.skip(1)) + format_rest(m)));
    lemma_type_word(m.kind);
    assert(s == scheme + path);
    assert(scheme.len() == 7);
    assert(s.skip(7) =~= path);
    assert(starts_folded(s, scheme)) by {
        assert forall|k: int| 0 <= k < 7 implies lower(#[trigger] s[k]) == lower(scheme[k]) by {
            assert(s[k] == scheme[k]);
        }
    }
    // No authority: the type's first byte is no `/`.
    assert(s[7] == path[0]);
    assert(path[0] == type_word(m.kind)[0]);
    assert(path_start(s) == Some(7int));
    lemma_formatted_entities(s, 7, m);
}

/// ID-15. What `format` writes, piece by piece. The text is `matrix:`, the
/// type of the value's kind (`u`, `r` or `roomid`), `/` and the identifier
/// without its sigil, written as `to_encode` writes it: the encoding of the
/// writer of `matrix.to` links, which leaves as themselves the bytes ruma's
/// `MatrixUri` leaves. An event follows as `/e/` and the event ID without
/// its sigil, in the same encoding. A routing server follows `?via=` as it
/// stands, with no encoding, and an action follows `?` as `action=join` or
/// `action=chat`. The four cases with at most one of an event, a routing
/// server and an action are stated; the query of a value with more is the
/// same pieces joined by `&`, the routing servers in order and then the
/// action, which the round trip (ID-11) reads back.
pub proof fn lemma_id15_format_writes_what_ruma_writes(m: UriModel)
    ensures
        ({
            let word = match m.kind {
                UriKind::User => seq![b'u'],
                UriKind::RoomAlias => seq![b'r'],
                UriKind::RoomId => seq![b'r', b'o', b'o', b'm', b'i', b'd'],
            };
            let head = seq![b'm', b'a', b't', b'r', b'i', b'x', b':'] + word + seq![b'/']
                + to_encode(m.id.skip(1));
            &&& m.event is None && m.via.len() == 0 && m.action is None ==> spec_format(m) == head
            &&& m.event is Some && m.via.len() == 0 && m.action is None ==> spec_format(m) == head
                + seq![b'/', b'e', b'/'] + to_encode(m.event->0.skip(1))
            &&& m.event is None && m.via.len() == 1 && m.action is None ==> spec_format(m) == head
                + seq![b'?', b'v', b'i', b'a', b'='] + m.via[0]
            &&& m.event is None && m.via.len() == 0 && m.action == Some(UriAction::Join)
                ==> spec_format(m) == head + seq![
                b'?',
                b'a',
                b'c',
                b't',
                b'i',
                b'o',
                b'n',
                b'=',
                b'j',
                b'o',
                b'i',
                b'n',
            ]
            &&& m.event is None && m.via.len() == 0 && m.action == Some(UriAction::Chat)
                ==> spec_format(m) == head + seq![
                b'?',
                b'a',
                b'c',
                b't',
                b'i',
                b'o',
                b'n',
                b'=',
                b'c',
                b'h',
                b'a',
                b't',
            ]
        }),
{
    let head = matrix_scheme() + type_word(m.kind) + seq![b'/'] + to_encode(m.id.skip(1));
    if m.event is None && m.action is None {
        if m.via.len() == 0 {
            assert(spec_format(m) =~= head);
        } else if m.via.len() == 1 {
            assert(format_query(m.via.skip(1), m.action, false) =~= Seq::<u8>::empty());
            assert(spec_format(m) =~= head + seq![b'?', b'v', b'i', b'a', b'='] + m.via[0]);
        }
    } else if m.via.len() == 0 && m.action is None {
        assert(spec_format(m) =~= head + seq![b'/', b'e', b'/'] + to_encode(m.event->0.skip(1)));
    } else if m.event is None && m.via.len() == 0 {
        assert(spec_format(m) =~= head + seq![separator(true)] + action_item(m.action->0));
    }
}

/// A server name holds no `%`, no `&` and no `#`, and is ASCII: it stands
/// for itself as the value of a `via` item, and ends no item of either kind
/// of link.
proof fn lemma_server_name_plain(name: Seq<u8>)
    requires
        server_name_ok(name),
    ensures
        forall|k: int| 0 <= k < name.len() ==> #[trigger] name[k] != b'%',
        forall|k: int| 0 <= k < name.len() ==> !is_stop(Stops::ToItem, #[trigger] name[k]),
        forall|k: int| 0 <= k < name.len() ==> !is_stop(Stops::Item, #[trigger] name[k]),
        ascii(name),
{
    lemma_server_name_bytes(name);
}

/// What the writer of `matrix.to` links writes of bytes holds no byte that
/// ends a piece of the link's path.
proof fn lemma_to_encoded_has_no_stops(s: Seq<u8>)
    ensures
        forall|k: int|
            0 <= k < to_encode(s).len() ==> !is_stop(Stops::ToPath, #[trigger] to_encode(s)[k]),
{
    lemma_to_encode_bytes(s);
}

/// The query a `matrix.to` link carries is empty, or starts with the
/// separator.
proof fn lemma_format_to_query_start(servers: Seq<Seq<u8>>, first: bool)
    ensures
        servers.len() == 0 ==> format_to_query(servers, first).len() == 0,
        servers.len() > 0 ==> format_to_query(servers, first).len() > 0 && format_to_query(
            servers,
            first,
        )[0] == separator(first),
{
}

/// ID-13. A `via` item the writer of `matrix.to` links wrote holds no byte
/// that ends an item, and reading it adds its server name to what was read
/// before.
proof fn lemma_read_via_item(name: Seq<u8>, acc: QueryModel)
    requires
        server_name_ok(name),
    ensures
        forall|k: int|
            0 <= k < (via_word() + name).len() ==> !is_stop(
                Stops::ToItem,
                #[trigger] (via_word() + name)[k],
            ),
        read_item(via_word() + name, acc) == Ok::<QueryModel, UriError>(
            QueryModel { via: acc.via.push(name), action: acc.action },
        ),
{
    let item = via_word() + name;
    lemma_server_name_plain(name);
    assert forall|k: int| 0 <= k < item.len() implies !is_stop(
        Stops::ToItem,
        #[trigger] item[k],
    ) by {
        if k >= 4 {
            assert(item[k] == name[k - 4]);
        }
    }
    assert(is_via_item(item));
    assert(item.subrange(4, item.len() as int) =~= name);
    lemma_pct_decode_plain(name);
}

/// ID-13. Reading the `via` items the writer of `matrix.to` links wrote
/// gives the routing servers back, after what was read before.
proof fn lemma_read_to_query(
    s: Seq<u8>,
    from: int,
    servers: Seq<Seq<u8>>,
    first: bool,
    acc: QueryModel,
)
    requires
        1 <= from <= s.len(),
        servers.len() > 0,
        s.skip(from - 1) == format_to_query(servers, first),
        forall|i: int| 0 <= i < servers.len() ==> server_name_ok(#[trigger] servers[i]),
    ensures
        read_query(s, from, Stops::ToItem, acc) == Ok::<QueryModel, UriError>(
            QueryModel { via: acc.via + servers, action: acc.action },
        ),
    decreases servers.len(),
{
    let whole = format_to_query(servers, first);
    let name = servers[0];
    let rest = format_to_query(servers.skip(1), false);
    let item = via_word() + name;
    let next = QueryModel { via: acc.via.push(name), action: acc.action };
    assert(s.skip(from) =~= whole.skip(1));
    assert(whole.skip(1) =~= item + rest);
    lemma_format_to_query_start(servers.skip(1), false);
    lemma_read_via_item(name, acc);
    lemma_piece(s, from, item, rest, Stops::ToItem);
    let end = from + item.len();
    assert(stop_at(s, from, Stops::ToItem) == end);
    assert(s.subrange(from, end) == item);
    if servers.len() == 1 {
        assert(rest.len() == 0);
        assert(end == s.len());
        assert(acc.via.push(name) =~= acc.via + servers);
    } else {
        assert(rest.len() > 0 && rest[0] == b'&');
        assert(s[end] == b'&');
        assert(s.skip(end + 1 - 1) == rest);
        assert forall|i: int| 0 <= i < servers.skip(1).len() implies server_name_ok(
            #[trigger] servers.skip(1)[i],
        ) by {
            assert(servers.skip(1)[i] == servers[i + 1]);
        }
        lemma_read_to_query(s, end + 1, servers.skip(1), false, next);
        assert(next.via + servers.skip(1) =~= acc.via + servers);
    }
}

/// ID-13. The query the writer of `matrix.to` links wrote, read from the end
/// of the path, gives the value's routing servers and no action.
proof fn lemma_to_formatted_query(s: Seq<u8>, end: int, m: UriModel)
    requires
        uri_model_ok(m),
        0 <= end <= s.len(),
        s.skip(end) == format_to_query(m.via, true),
    ensures
        with_query(s, end, Stops::ToItem, m.kind, m.id, m.event) == Ok::<UriModel, UriError>(
            without_action(m),
        ),
{
    lemma_format_to_query_start(m.via, true);
    if m.via.len() == 0 {
        assert(end == s.len());
        assert(no_query().via =~= m.via);
    } else {
        assert(s[end] == s.skip(end)[0]);
        lemma_read_to_query(s, end + 1, m.via, true, no_query());
        assert(no_query().via + m.via =~= m.via);
    }
}

/// ID-13. Reading what `format_matrix_to` wrote gives the value back without
/// its action: for every well-formed value `m`, the `matrix.to` link
/// `spec_format_matrix_to(m)` is accepted and names `m` with no action, and
/// so names `m` itself when `m` has none. The reverse is not claimed: a
/// link written otherwise (another case of the prefix, other
/// percent-encoding, items that are no `via`) reads as a value that
/// `format_matrix_to` writes as another text.
pub proof fn lemma_id13_matrix_to_round_trip(m: UriModel)
    requires
        uri_model_ok(m),
    ensures
        spec_parse_matrix_to(spec_format_matrix_to(m)) == Ok::<UriModel, UriError>(
            without_action(m),
        ),
        uri_model_ok(without_action(m)),
        m.action is None ==> without_action(m) == m,
{
    let s = spec_format_matrix_to(m);
    let prefix = matrix_to_prefix();
    let id = to_encode(m.id);
    let query = format_to_query(m.via, true);
    let rest = to_event_part(m.event) + query;
    assert(prefix.len() == 20);
    assert(s == prefix + (id + rest));
    assert(s.skip(20) =~= id + rest);
    assert(starts_folded(s, prefix)) by {
        assert forall|k: int| 0 <= k < 20 implies lower(#[trigger] s[k]) == lower(prefix[k]) by {
            assert(s[k] == prefix[k]);
        }
    }
    lemma_to_encoded_has_no_stops(m.id);
    lemma_format_to_query_start(m.via, true);
    lemma_piece(s, 20, id, rest, Stops::ToPath);
    let end: int = 20 + id.len() as int;
    lemma_to_round_trip(m.id);
    assert(Seq::<u8>::empty() + m.id =~= m.id);
    lemma_sigil_first(m.kind, m.id);
    assert(sigil_kind(m.id) == Some(m.kind));
    match m.event {
        Some(event) => {
            let written = to_encode(event);
            assert(rest =~= seq![b'/'] + (written + query));
            assert(s[end] == b'/');
            assert(s.skip(end + 1) =~= written + query) by {
                assert(s.skip(end + 1) =~= s.skip(end).skip(1));
            }
            lemma_to_encoded_has_no_stops(event);
            lemma_piece(s, end + 1, written, query, Stops::ToPath);
            let event_end: int = end + 1 + written.len();
            lemma_to_round_trip(event);
            assert(Seq::<u8>::empty() + event =~= event);
            lemma_to_formatted_query(s, event_end, m);
        },
        None => {
            assert(rest =~= query);
            lemma_to_formatted_query(s, end, m);
            assert(!(end < s.len() && s[end] == b'/'));
        },
    }
}

/// ID-9. An accepted `matrix:` URI names a well-formed value: its type
/// sequence is `u`, `r`, `roomid`, or a room followed by an event; each
/// identifier is UTF-8 that the matching identifier parser accepts; its
/// action fits what it names; and its `via` values are server names.
pub proof fn lemma_id9_accepted_uri_is_well_formed(s: Seq<u8>)
    ensures
        spec_parse_matrix(s) matches Ok(m) ==> uri_model_ok(m),
{
    if starts_folded(s, matrix_scheme()) && path_start(s) is Some {
        let start = path_start(s)->0;
        let type_end = stop_at(s, start, Stops::Path);
        let end = stop_at(s, type_end + 1, Stops::Path);
        if type_end < s.len() && s[type_end] == b'/' && first_type(
            s.subrange(start, type_end),
        ) is Some {
            let kind = first_type(s.subrange(start, type_end))->0;
            let id = decoded(seq![sigil_of(kind)], s.subrange(type_end + 1, end));
            if id is Some && target_ok(kind, id->0) {
                if end < s.len() && s[end] == b'/' {
                    let event_type_end = stop_at(s, end + 1, Stops::Path);
                    let event_end = stop_at(s, event_type_end + 1, Stops::Path);
                    lemma_with_query_is_well_formed(
                        s,
                        event_end,
                        Stops::Item,
                        kind,
                        id->0,
                        decoded(seq![b'$'], s.subrange(event_type_end + 1, event_end)),
                    );
                } else {
                    lemma_with_query_is_well_formed(s, end, Stops::Item, kind, id->0, None);
                }
            }
        }
    }
}

/// ID-12. An accepted `matrix.to` link names a well-formed value, as an
/// accepted `matrix:` URI does, and it names no action.
pub proof fn lemma_id12_accepted_link_is_well_formed(s: Seq<u8>)
    ensures
        spec_parse_matrix_to(s) matches Ok(m) ==> uri_model_ok(m) && m.action is None,
{
    if starts_folded(s, matrix_to_prefix()) {
        let end = stop_at(s, 20, Stops::ToPath);
        let id = decoded(Seq::empty(), s.subrange(20, end));
        if id is Some && sigil_kind(id->0) is Some {
            let kind = sigil_kind(id->0)->0;
            if target_ok(kind, id->0) {
                if end < s.len() && s[end] == b'/' {
                    let event_end = stop_at(s, end + 1, Stops::ToPath);
                    lemma_with_query_is_well_formed(
                        s,
                        event_end,
                        Stops::ToItem,
                        kind,
                        id->0,
                        decoded(Seq::empty(), s.subrange(end + 1, event_end)),
                    );
                } else {
                    lemma_with_query_is_well_formed(s, end, Stops::ToItem, kind, id->0, None);
                }
            }
        }
    }
}

/// The query items add only server names to those read before.
proof fn lemma_read_query_names(s: Seq<u8>, from: int, class: Stops, acc: QueryModel)
    requires
        forall|i: int| 0 <= i < acc.via.len() ==> server_name_ok(#[trigger] acc.via[i]),
    ensures
        read_query(s, from, class, acc) matches Ok(query) ==> forall|i: int|
            0 <= i < query.via.len() ==> server_name_ok(#[trigger] query.via[i]),
    decreases s.len() - from,
{
    let end = stop_at(s, from, class);
    let item = s.subrange(from, end);
    if let Ok(next) = read_item(item, acc) {
        if from <= end < s.len() && s[end] == b'&' {
            lemma_read_query_names(s, end + 1, class, next);
        }
    }
}

/// A value read up to its query is well formed when its identifiers are.
proof fn lemma_with_query_is_well_formed(
    s: Seq<u8>,
    end: int,
    class: Stops,
    kind: UriKind,
    id: Seq<u8>,
    event: Option<Seq<u8>>,
)
    requires
        target_ok(kind, id),
    ensures
        with_query(s, end, class, kind, id, event) matches Ok(m) ==> (uri_model_ok(m) <==> (
        event matches Some(event) ==> !(kind is User) && event_ok(event))) && (!(class is Item)
            ==> m.action is None),
{
    if 0 <= end < s.len() && s[end] == b'?' {
        lemma_read_query_names(s, end + 1, class, no_query());
    }
}

/// ID-9. Query items kyubi does not know are ignored: an item that is no
/// `via` item and is neither `action=join` nor `action=chat` changes
/// nothing, and neither does an action after the first.
pub proof fn lemma_id9_unknown_query_items_are_ignored(item: Seq<u8>, acc: QueryModel)
    requires
        !is_via_item(item),
        acc.action is Some || (item != action_item(UriAction::Join) && item != action_item(
            UriAction::Chat,
        )),
    ensures
        read_item(item, acc) == Ok::<QueryModel, UriError>(acc),
{
}

/// ID-9, ID-12. No text is a Matrix link of both forms: a `matrix:` URI
/// starts with `m` or `M` and a `matrix.to` link with `h` or `H`. So
/// `parse_link` gives what the one parser that accepts the text reads.
pub proof fn lemma_id12_the_two_forms_are_apart(s: Seq<u8>)
    ensures
        !(spec_parse_matrix(s) is Ok && spec_parse_matrix_to(s) is Ok),
        spec_parse_link(s) is Some <==> spec_parse_matrix(s) is Ok || spec_parse_matrix_to(s) is Ok,
        spec_parse_matrix(s) matches Ok(m) ==> spec_parse_link(s) == Some(m),
        spec_parse_matrix_to(s) matches Ok(m) ==> spec_parse_link(s) == Some(m),
{
    if starts_folded(s, matrix_scheme()) && starts_folded(s, matrix_to_prefix()) {
        assert(lower(s[0]) == lower(matrix_scheme()[0]));
        assert(lower(s[0]) == lower(matrix_to_prefix()[0]));
    }
}

/// ID-9. A `matrix:` URI starts with `matrix:`, in any ASCII case.
pub proof fn lemma_id9_how_a_uri_starts(s: Seq<u8>)
    requires
        spec_parse_matrix(s) is Ok,
    ensures
        starts_folded(s, matrix_scheme()),
{
}

/// ID-9, ID-12. A Matrix link starts with `matrix:` or with `https://matrix.to/#/`,
/// in any ASCII case, so with `m` or `h`. An address that starts with anything
/// else is none, an app link (component 141) among them (HS-3).
pub proof fn lemma_id12_how_a_link_starts(s: Seq<u8>)
    requires
        spec_parse_link(s) is Some,
    ensures
        starts_folded(s, matrix_scheme()) || starts_folded(s, matrix_to_prefix()),
        s.len() > 0,
        s[0] == b'm' || s[0] == b'M' || s[0] == b'h' || s[0] == b'H',
{
}

} // verus!
