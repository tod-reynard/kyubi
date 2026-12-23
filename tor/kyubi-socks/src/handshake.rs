// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The SOCKS5 handshake of the helper's bridge: a sans-IO pull parser for the
//! subset kyubi accepts (version 5, username and password only, `CONNECT`
//! only, IPv4, domain name and IPv6 addresses).
//!
//! Component 7 of [verification.md](../../../docs/verification.md#7-kyubi-socks),
//! properties SX-1 to SX-8 and SX-12, with the message formats of RFC 1928 and RFC 1929.
//! Three properties are proposed here and not yet in verification.md: SX-9,
//! the destination pin; SX-10, in [`crate::creds`]; and SX-11, the reply that
//! follows a `Connect`.
//!
//! The shell reads exactly [`Handshake::need`] bytes, passes them to
//! [`Handshake::feed`] and does what the [`Step`] says. Every read is a fixed
//! header size or one length the peer declared (SX-1), so the parser never
//! holds a partial field and never asks for more than the message has.
//!
//! `spec_feed` is the handshake as a function of plain values, and `feed` is
//! proved to compute it. The `lemma_sx…` functions state the properties over
//! it; `feed`'s own `ensures` repeats the ones a caller relies on.
use crate::creds::{Admission, CredentialMap, Pins, Registered, Slot};
#[cfg(verus_only)]
use crate::creds::{spec_pinned_elsewhere, spec_pins_after, spec_pins_kept};
use crate::host::{ATYP_DOMAIN, ATYP_V4, ATYP_V6, Host, HostModel, copy_bytes};
#[cfg(verus_only)]
use crate::host::{spec_valid_host, spec_wire_addr};
use vstd::prelude::*;

verus! {

/// The SOCKS protocol version, `VER` of RFC 1928.
pub const VERSION: u8 = 5;

/// The version of the username and password subnegotiation, `VER` of RFC
/// 1929.
pub const AUTH_VERSION: u8 = 1;

/// The method "username and password", the only one accepted.
pub const METHOD_USERPASS: u8 = 2;

/// The method reply "no acceptable methods".
pub const METHOD_NONE: u8 = 0xFF;

/// The subnegotiation status "success".
pub const AUTH_OK: u8 = 0;

/// The subnegotiation status kyubi sends for every failure. RFC 1929 asks
/// only that it is not zero.
pub const AUTH_FAILED: u8 = 1;

/// The command `CONNECT`, the only one accepted.
pub const CMD_CONNECT: u8 = 1;

/// The reply code "succeeded".
pub const REP_SUCCEEDED: u8 = 0;

/// The reply code "general SOCKS server failure".
pub const REP_FAILURE: u8 = 1;

/// The reply code "connection not allowed by ruleset".
pub const REP_NOT_ALLOWED: u8 = 2;

/// The reply code "host unreachable".
pub const REP_HOST_UNREACHABLE: u8 = 4;

/// The reply code "command not supported".
pub const REP_COMMAND: u8 = 7;

/// The reply code "address type not supported".
pub const REP_ADDRESS_TYPE: u8 = 8;

/// The handshake as the specification sees it: where it is, the fields it
/// holds, and everything it has read and written so far.
#[verifier::ext_equal]
pub ghost struct Model {
    /// Where the handshake is.
    pub phase: Phase,
    /// The username read, from the end of [`Phase::Username`] to the end.
    pub username: Seq<u8>,
    /// The password read, from an accepted [`Phase::Password`] to the end.
    pub password: Seq<u8>,
    /// The domain name read, between [`Phase::Domain`] and the end.
    pub domain: Seq<u8>,
    /// The bytes consumed of the method selection message.
    pub greeting: Seq<u8>,
    /// The bytes consumed of the username and password request.
    pub auth: Seq<u8>,
    /// The bytes consumed of the connect request.
    pub request: Seq<u8>,
    /// Every byte a `Reply` or a `Close` told the shell to write.
    pub sent: Seq<u8>,
}

impl Model {
    /// SX-1, SX-2. The sequence of bytes consumed so far: the three messages
    /// in the order they arrive.
    pub closed spec fn consumed(self) -> Seq<u8> {
        self.greeting + self.auth + self.request
    }
}

/// What a `Connect` grants, as the specification sees it.
pub ghost struct Grant {
    /// The slot whose client opens the stream.
    pub slot: Slot,
    /// The destination host.
    pub host: HostModel,
    /// The destination port.
    pub port: u16,
}

/// A [`Step`] as the specification sees it.
pub ghost enum StepModel {
    /// Read exactly this many bytes next.
    Need(u16),
    /// Write these bytes, then go on.
    Reply(Seq<u8>),
    /// Open the stream.
    Connect(Grant),
    /// Write these bytes, then close.
    Close(Seq<u8>),
}

/// The result of one `feed` as the specification sees it.
pub ghost struct Outcome {
    /// The handshake afterwards.
    pub next: Model,
    /// What the shell is told to do.
    pub step: StepModel,
    /// The pins of the credential map afterwards.
    pub pins: Pins,
}

/// One `feed` of a run: the slice, and the credential map and pins the call
/// was given.
pub ghost struct Fed {
    /// The slice fed.
    pub bytes: Seq<u8>,
    /// The registered credentials at that call.
    pub map: Registered,
    /// The pins at that call.
    pub pins: Pins,
}

/// SX-1. How many bytes the next `feed` takes: a fixed header size, or the
/// length the peer declared in the byte before. Nothing when the handshake
/// has ended.
pub closed spec fn spec_need(phase: Phase) -> u16 {
    match phase {
        Phase::Greeting => 2,
        Phase::Methods(count) => count as u16,
        Phase::AuthHeader => 2,
        Phase::Username(len) => len as u16,
        Phase::PasswordLength => 1,
        Phase::Password(len) => len as u16,
        Phase::Request => 4,
        Phase::AddrV4 => 6,
        Phase::AddrV6 => 18,
        Phase::DomainLength => 1,
        Phase::Domain(len) => len as u16,
        Phase::Port => 2,
        Phase::Done => 0,
    }
}

/// SX-8. A bound on the feeds a handshake still takes before it ends.
pub closed spec fn spec_rank(phase: Phase) -> nat {
    match phase {
        Phase::Greeting => 10,
        Phase::Methods(_) => 9,
        Phase::AuthHeader => 8,
        Phase::Username(_) => 7,
        Phase::PasswordLength => 6,
        Phase::Password(_) => 5,
        Phase::Request => 4,
        Phase::DomainLength => 3,
        Phase::Domain(_) => 2,
        Phase::AddrV4 => 1,
        Phase::AddrV6 => 1,
        Phase::Port => 1,
        Phase::Done => 0,
    }
}

/// SX-6. A reply to a connect request (RFC 1928, section 6): the version, the
/// reply code, the reserved zero, and a bound address of IPv4 `0.0.0.0` and
/// port 0.
pub closed spec fn spec_reply(code: u8) -> Seq<u8> {
    seq![VERSION, code, 0u8, ATYP_V4, 0u8, 0u8, 0u8, 0u8, 0u8, 0u8]
}

/// SX-7. The port two `DST.PORT` bytes name, in network order.
pub closed spec fn spec_port(high: u8, low: u8) -> u16 {
    (high as int * 256 + low as int) as u16
}

/// SX-5. A complete method selection message that offers username and
/// password: version 5, `NMETHODS` methods, `X'02'` among them.
pub closed spec fn spec_offers_userpass(greeting: Seq<u8>) -> bool {
    &&& 3 <= greeting.len() <= 257
    &&& greeting[0] == VERSION
    &&& greeting[1] as int == greeting.len() - 2
    &&& exists|i: int| 2 <= i < greeting.len() && #[trigger] greeting[i] == METHOD_USERPASS
}

/// SX-3. The username and password request that carries these two (RFC
/// 1929).
pub closed spec fn spec_auth_bytes(username: Seq<u8>, password: Seq<u8>) -> Seq<u8> {
    seq![AUTH_VERSION, username.len() as u8] + username + seq![password.len() as u8] + password
}

/// SX-7. The connect request that names this host and port (RFC 1928,
/// section 4).
pub closed spec fn spec_request_bytes(host: HostModel, port: u16) -> Seq<u8> {
    seq![VERSION, CMD_CONNECT, 0u8, host.atyp] + spec_wire_addr(host) + seq![
        (port / 256) as u8,
        (port % 256) as u8,
    ]
}

/// A new handshake: nothing read, nothing written.
pub closed spec fn spec_start() -> Model {
    Model {
        phase: Phase::Greeting,
        username: Seq::empty(),
        password: Seq::empty(),
        domain: Seq::empty(),
        greeting: Seq::empty(),
        auth: Seq::empty(),
        request: Seq::empty(),
        sent: Seq::empty(),
    }
}

/// The model once the handshake has ended: it keeps what it read and wrote
/// and drops the fields it held.
spec fn ended(m: Model) -> Model {
    Model {
        phase: Phase::Done,
        username: Seq::empty(),
        password: Seq::empty(),
        domain: Seq::empty(),
        ..m
    }
}

spec fn closing(m: Model, bytes: Seq<u8>, pins: Pins) -> Outcome {
    Outcome {
        next: ended(Model { sent: m.sent + bytes, ..m }),
        step: StepModel::Close(bytes),
        pins,
    }
}

spec fn replying(m: Model, phase: Phase, bytes: Seq<u8>, pins: Pins) -> Outcome {
    Outcome {
        next: Model { phase, sent: m.sent + bytes, ..m },
        step: StepModel::Reply(bytes),
        pins,
    }
}

spec fn needing(m: Model, phase: Phase, pins: Pins) -> Outcome {
    Outcome { next: Model { phase, ..m }, step: StepModel::Need(spec_need(phase)), pins }
}

/// SX-3, SX-9. The end of a request for `host` and `port`: the credentials
/// read must be registered now, and their slot must not be pinned to another
/// host.
spec fn finishing(m: Model, host: HostModel, port: u16, map: Registered, pins: Pins) -> Outcome {
    let key = (m.username, m.password);
    if !map.contains_key(key) {
        closing(m, spec_reply(REP_FAILURE), pins)
    } else if spec_pinned_elsewhere(pins, map[key], host) {
        closing(m, spec_reply(REP_NOT_ALLOWED), pins)
    } else {
        Outcome {
            next: ended(m),
            step: StepModel::Connect(Grant { slot: map[key], host, port }),
            pins: spec_pins_after(pins, map[key], host),
        }
    }
}

/// SX-7. The host a slice names when it ends a connect request: the address
/// bytes of the slice for the two IP types, and the domain name read before
/// it for a domain.
pub closed spec fn spec_target_host(m: Model, bytes: Seq<u8>) -> HostModel {
    match m.phase {
        Phase::AddrV4 => HostModel { atyp: ATYP_V4, addr: bytes.take(4) },
        Phase::AddrV6 => HostModel { atyp: ATYP_V6, addr: bytes.take(16) },
        _ => HostModel { atyp: ATYP_DOMAIN, addr: m.domain },
    }
}

/// SX-7. The port a slice names when it ends a connect request: its last two
/// bytes, in network order.
pub closed spec fn spec_target_port(m: Model, bytes: Seq<u8>) -> u16 {
    match m.phase {
        Phase::AddrV4 => spec_port(bytes[4], bytes[5]),
        Phase::AddrV6 => spec_port(bytes[16], bytes[17]),
        _ => spec_port(bytes[0], bytes[1]),
    }
}

/// The handshake as a function: what one `feed` of `bytes` does to a
/// handshake in state `m`, with these credentials registered and these slots
/// pinned. [`Handshake::feed`] computes exactly this.
///
/// A handshake that has ended closes again and changes nothing. A slice whose
/// length is not [`spec_need`] closes with no reply and is not consumed
/// (SX-1). Otherwise the slice is consumed, and the first field in wire order
/// that is not acceptable decides the reply (SX-5, SX-6).
pub closed spec fn spec_feed(m: Model, bytes: Seq<u8>, map: Registered, pins: Pins) -> Outcome {
    if m.phase is Done {
        Outcome { next: m, step: StepModel::Close(Seq::empty()), pins }
    } else if bytes.len() != spec_need(m.phase) {
        closing(m, Seq::empty(), pins)
    } else {
        match m.phase {
            Phase::Greeting => {
                let read = Model { greeting: m.greeting + bytes, ..m };
                if bytes[0] != VERSION || bytes[1] == 0 {
                    closing(read, seq![VERSION, METHOD_NONE], pins)
                } else {
                    needing(read, Phase::Methods(bytes[1]), pins)
                }
            },
            Phase::Methods(_) => {
                let read = Model { greeting: m.greeting + bytes, ..m };
                if bytes.contains(METHOD_USERPASS) {
                    replying(read, Phase::AuthHeader, seq![VERSION, METHOD_USERPASS], pins)
                } else {
                    closing(read, seq![VERSION, METHOD_NONE], pins)
                }
            },
            Phase::AuthHeader => {
                let read = Model { auth: m.auth + bytes, ..m };
                if bytes[0] != AUTH_VERSION || bytes[1] == 0 {
                    closing(read, seq![AUTH_VERSION, AUTH_FAILED], pins)
                } else {
                    needing(read, Phase::Username(bytes[1]), pins)
                }
            },
            Phase::Username(_) => needing(
                Model { auth: m.auth + bytes, username: bytes, ..m },
                Phase::PasswordLength,
                pins,
            ),
            Phase::PasswordLength => {
                let read = Model { auth: m.auth + bytes, ..m };
                if bytes[0] == 0 {
                    closing(read, seq![AUTH_VERSION, AUTH_FAILED], pins)
                } else {
                    needing(read, Phase::Password(bytes[0]), pins)
                }
            },
            Phase::Password(_) => {
                let read = Model { auth: m.auth + bytes, password: bytes, ..m };
                if map.contains_key((m.username, bytes)) {
                    replying(read, Phase::Request, seq![AUTH_VERSION, AUTH_OK], pins)
                } else {
                    closing(read, seq![AUTH_VERSION, AUTH_FAILED], pins)
                }
            },
            Phase::Request => {
                let read = Model { request: m.request + bytes, ..m };
                if bytes[0] != VERSION {
                    closing(read, spec_reply(REP_FAILURE), pins)
                } else if bytes[1] != CMD_CONNECT {
                    closing(read, spec_reply(REP_COMMAND), pins)
                } else if bytes[2] != 0 {
                    closing(read, spec_reply(REP_FAILURE), pins)
                } else if bytes[3] == ATYP_V4 {
                    needing(read, Phase::AddrV4, pins)
                } else if bytes[3] == ATYP_DOMAIN {
                    needing(read, Phase::DomainLength, pins)
                } else if bytes[3] == ATYP_V6 {
                    needing(read, Phase::AddrV6, pins)
                } else {
                    closing(read, spec_reply(REP_ADDRESS_TYPE), pins)
                }
            },
            Phase::DomainLength => {
                let read = Model { request: m.request + bytes, ..m };
                if bytes[0] == 0 {
                    closing(read, spec_reply(REP_FAILURE), pins)
                } else {
                    needing(read, Phase::Domain(bytes[0]), pins)
                }
            },
            Phase::Domain(_) => needing(
                Model { request: m.request + bytes, domain: bytes, ..m },
                Phase::Port,
                pins,
            ),
            Phase::AddrV4 | Phase::AddrV6 | Phase::Port => finishing(
                Model { request: m.request + bytes, ..m },
                spec_target_host(m, bytes),
                spec_target_port(m, bytes),
                map,
                pins,
            ),
            Phase::Done => Outcome { next: m, step: StepModel::Close(Seq::empty()), pins },
        }
    }
}

spec fn before_auth(m: Model) -> bool {
    &&& m.auth.len() == 0
    &&& m.request.len() == 0
    &&& m.username.len() == 0
    &&& m.password.len() == 0
    &&& m.domain.len() == 0
}

spec fn in_auth(m: Model) -> bool {
    &&& spec_offers_userpass(m.greeting)
    &&& m.sent == seq![VERSION, METHOD_USERPASS]
    &&& m.request.len() == 0
    &&& m.password.len() == 0
    &&& m.domain.len() == 0
}

spec fn authed(m: Model) -> bool {
    &&& spec_offers_userpass(m.greeting)
    &&& m.sent == seq![VERSION, METHOD_USERPASS, AUTH_VERSION, AUTH_OK]
    &&& 1 <= m.username.len() <= 255
    &&& 1 <= m.password.len() <= 255
    &&& m.auth == spec_auth_bytes(m.username, m.password)
}

/// The invariant of every handshake: what each phase has read and written.
/// It holds of [`spec_start`] and every `feed` keeps it
/// ([`lemma_sx2_feed_keeps_the_invariant`]), and the properties are stated
/// for models that satisfy it.
pub closed spec fn spec_inv(m: Model) -> bool {
    match m.phase {
        Phase::Greeting => before_auth(m) && m.greeting.len() == 0 && m.sent.len() == 0,
        Phase::Methods(count) => {
            &&& before_auth(m)
            &&& count >= 1
            &&& m.greeting.len() == 2
            &&& m.greeting[0] == VERSION
            &&& m.greeting[1] == count
            &&& m.sent.len() == 0
        },
        Phase::AuthHeader => {
            &&& before_auth(m)
            &&& spec_offers_userpass(m.greeting)
            &&& m.sent == seq![VERSION, METHOD_USERPASS]
        },
        Phase::Username(len) => {
            &&& in_auth(m)
            &&& len >= 1
            &&& m.auth.len() == 2
            &&& m.auth[0] == AUTH_VERSION
            &&& m.auth[1] == len
            &&& m.username.len() == 0
        },
        Phase::PasswordLength => {
            &&& in_auth(m)
            &&& 1 <= m.username.len() <= 255
            &&& m.auth == seq![AUTH_VERSION, m.username.len() as u8] + m.username
        },
        Phase::Password(len) => {
            &&& in_auth(m)
            &&& 1 <= m.username.len() <= 255
            &&& len >= 1
            &&& m.auth == seq![AUTH_VERSION, m.username.len() as u8] + m.username + seq![len]
        },
        Phase::Request => authed(m) && m.request.len() == 0 && m.domain.len() == 0,
        Phase::AddrV4 => {
            &&& authed(m)
            &&& m.request == seq![VERSION, CMD_CONNECT, 0u8, ATYP_V4]
            &&& m.domain.len() == 0
        },
        Phase::AddrV6 => {
            &&& authed(m)
            &&& m.request == seq![VERSION, CMD_CONNECT, 0u8, ATYP_V6]
            &&& m.domain.len() == 0
        },
        Phase::DomainLength => {
            &&& authed(m)
            &&& m.request == seq![VERSION, CMD_CONNECT, 0u8, ATYP_DOMAIN]
            &&& m.domain.len() == 0
        },
        Phase::Domain(len) => {
            &&& authed(m)
            &&& len >= 1
            &&& m.request == seq![VERSION, CMD_CONNECT, 0u8, ATYP_DOMAIN, len]
            &&& m.domain.len() == 0
        },
        Phase::Port => {
            &&& authed(m)
            &&& 1 <= m.domain.len() <= 255
            &&& m.request == seq![VERSION, CMD_CONNECT, 0u8, ATYP_DOMAIN, m.domain.len() as u8]
                + m.domain
        },
        Phase::Done => {
            &&& m.greeting.len() <= 257
            &&& m.auth.len() <= 513
            &&& m.request.len() <= 262
            &&& m.username.len() == 0
            &&& m.password.len() == 0
            &&& m.domain.len() == 0
        },
    }
}

/// SX-8. Whether a handshake in state `m` returns `Connect` or `Close` during
/// these feeds, whatever each call is given.
pub closed spec fn spec_ends_within(m: Model, feeds: Seq<Fed>) -> bool
    decreases feeds.len(),
{
    if feeds.len() == 0 {
        false
    } else {
        let out = spec_feed(m, feeds[0].bytes, feeds[0].map, feeds[0].pins);
        out.step is Connect || out.step is Close || spec_ends_within(out.next, feeds.drop_first())
    }
}

/// SX-12. A handshake in state `m` after a run of feeds, each given the
/// state the one before left.
pub closed spec fn spec_after_feeds(m: Model, feeds: Seq<Fed>) -> Model
    decreases feeds.len(),
{
    if feeds.len() == 0 {
        m
    } else {
        let fed = feeds.last();
        spec_feed(spec_after_feeds(m, feeds.drop_last()), fed.bytes, fed.map, fed.pins).next
    }
}

/// SX-12. The step the feed at place `at` of a run answers.
pub closed spec fn spec_step_at(m: Model, feeds: Seq<Fed>, at: int) -> StepModel {
    spec_feed(
        spec_after_feeds(m, feeds.take(at)),
        feeds[at].bytes,
        feeds[at].map,
        feeds[at].pins,
    ).step
}

/// SX-12. The bytes of a run of feeds, one slice after the other: what the
/// client sent, however it was cut.
pub closed spec fn spec_bytes_fed(feeds: Seq<Fed>) -> Seq<u8>
    decreases feeds.len(),
{
    if feeds.len() == 0 {
        Seq::empty()
    } else {
        spec_bytes_fed(feeds.drop_last()) + feeds.last().bytes
    }
}

/// SX-12. Whether every slice of a run is what the bridge reads: as many
/// bytes as the handshake needs at that point, and at least one, since the
/// bridge reads nothing once the handshake has ended.
pub closed spec fn spec_fed_as_needed(m: Model, feeds: Seq<Fed>) -> bool {
    forall|i: int|
        0 <= i < feeds.len() ==> {
            &&& (#[trigger] feeds[i]).bytes.len() == spec_need(
                spec_after_feeds(m, feeds.take(i)).phase,
            )
            &&& feeds[i].bytes.len() > 0
        }
}

/// SX-9. The pins after a run of feeds of any handshakes against one map:
/// each entry of `run` is a handshake's state and the slice it was fed, and
/// each call is given the pins the call before left.
pub closed spec fn spec_pins_after_run(
    map: Registered,
    pins: Pins,
    run: Seq<(Model, Seq<u8>)>,
) -> Pins
    decreases run.len(),
{
    if run.len() == 0 {
        pins
    } else {
        spec_feed(
            run.last().0,
            run.last().1,
            map,
            spec_pins_after_run(map, pins, run.drop_last()),
        ).pins
    }
}

/// Where a handshake is: which field the next `feed` reads. A variant with a
/// number carries the length the peer declared for that field.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    /// `VER` and `NMETHODS` of the method selection message: 2 bytes.
    Greeting,
    /// `METHODS`: as many bytes as `NMETHODS` said.
    Methods(u8),
    /// `VER` and `ULEN` of the username and password request: 2 bytes.
    AuthHeader,
    /// `UNAME`: as many bytes as `ULEN` said.
    Username(u8),
    /// `PLEN`: 1 byte.
    PasswordLength,
    /// `PASSWD`: as many bytes as `PLEN` said.
    Password(u8),
    /// `VER`, `CMD`, `RSV` and `ATYP` of the connect request: 4 bytes.
    Request,
    /// An IPv4 `DST.ADDR` and `DST.PORT`: 6 bytes.
    AddrV4,
    /// An IPv6 `DST.ADDR` and `DST.PORT`: 18 bytes.
    AddrV6,
    /// The length octet of a domain name: 1 byte.
    DomainLength,
    /// A domain name: as many bytes as its length octet said.
    Domain(u8),
    /// `DST.PORT` after a domain name: 2 bytes.
    Port,
    /// The handshake has ended, in `Connect` or in `Close`.
    Done,
}

/// What the shell does after a `feed`.
pub enum Step {
    /// Read exactly this many bytes and feed them.
    Need(u16),
    /// Write these bytes, then read [`Handshake::need`] bytes and feed them.
    Reply(Vec<u8>),
    /// Open the stream this token names, through its slot's client.
    Connect(Authorized),
    /// Write these bytes, if any, then close the connection.
    Close(Vec<u8>),
}

impl View for Step {
    type V = StepModel;

    open spec fn view(&self) -> StepModel {
        match *self {
            Step::Need(count) => StepModel::Need(count),
            Step::Reply(bytes) => StepModel::Reply(bytes@),
            Step::Connect(authorized) => StepModel::Connect(authorized@),
            Step::Close(bytes) => StepModel::Close(bytes@),
        }
    }
}

/// What held when an [`Authorized`] was issued.
pub ghost struct Issue {
    /// The username the handshake read.
    pub username: Seq<u8>,
    /// The password the handshake read.
    pub password: Seq<u8>,
    /// The registered credentials at the `feed` that issued it.
    pub map: Registered,
    /// The pins at that `feed`, before it.
    pub pins: Pins,
}

/// The permission to open one stream: the slot whose client opens it, and the
/// host and port it goes to. Only [`Handshake::feed`] issues one, it cannot
/// be copied, and the shell's connect function takes it by value.
pub struct Authorized {
    slot: Slot,
    host: Host,
    port: u16,
    /// What held at issue. It is ghost state, erased from the built code; the
    /// underscore tells rustc the field is unread there on purpose.
    _issue: Ghost<Issue>,
}

impl Authorized {
    /// What the token grants.
    pub closed spec fn grant(self) -> Grant {
        Grant { slot: self.slot, host: self.host@, port: self.port }
    }

    /// What held when the token was issued.
    pub closed spec fn issue(self) -> Issue {
        self._issue@
    }

    /// SX-3, SX-7, SX-9. A token exists only for a host of the accepted
    /// subset, for credentials that were registered to its slot, and for a
    /// slot that was not pinned to another host.
    #[verifier::type_invariant]
    spec fn issued_by_feed(self) -> bool {
        let issue = self._issue@;
        &&& spec_valid_host(self.host@)
        &&& issue.map.contains_key((issue.username, issue.password))
        &&& issue.map[(issue.username, issue.password)] == self.slot
        &&& !spec_pinned_elsewhere(issue.pins, self.slot, self.host@)
    }

    /// The slot whose client opens the stream (SX-3).
    pub fn slot(&self) -> (r: Slot)
        ensures
            r == self@.slot,
    {
        self.slot
    }

    /// The destination host, as the client named it (SX-7).
    pub fn host(&self) -> (r: &Host)
        ensures
            r@ == self@.host,
            spec_valid_host(r@),
    {
        proof {
            use_type_invariant(self);
        }
        &self.host
    }

    /// The destination port (SX-7).
    pub fn port(&self) -> (r: u16)
        ensures
            r == self@.port,
    {
        self.port
    }
}

impl View for Authorized {
    type V = Grant;

    open spec fn view(&self) -> Grant {
        self.grant()
    }
}

/// How the stream an [`Authorized`] named came out.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConnectOutcome {
    /// The stream is open.
    Connected,
    /// The host could not be reached.
    HostUnreachable,
    /// Anything else went wrong.
    Failed,
}

/// Everything a handshake has read and written, as ghost state.
pub ghost struct Trace {
    /// The bytes consumed of the method selection message.
    pub greeting: Seq<u8>,
    /// The bytes consumed of the username and password request.
    pub auth: Seq<u8>,
    /// The bytes consumed of the connect request.
    pub request: Seq<u8>,
    /// Every byte a step told the shell to write.
    pub sent: Seq<u8>,
}

/// The state of a handshake. It has no type invariant of its own, so that
/// one `feed` can change several fields; [`Handshake`] holds the invariant.
struct Inner {
    phase: Phase,
    username: Vec<u8>,
    password: Vec<u8>,
    domain: Vec<u8>,
    /// Ghost state, erased from the built code.
    _trace: Ghost<Trace>,
}

#[expect(
    clippy::used_underscore_binding,
    reason = "the trace is ghost: exec code never reads it, so rustc wants the underscore"
)]
impl Inner {
    spec fn model(self) -> Model {
        Model {
            phase: self.phase,
            username: self.username@,
            password: self.password@,
            domain: self.domain@,
            greeting: self._trace@.greeting,
            auth: self._trace@.auth,
            request: self._trace@.request,
            sent: self._trace@.sent,
        }
    }

    /// A handshake that has ended without reading or writing anything. It
    /// stands in for the real state while `feed` works on it.
    fn ended() -> (r: Inner)
        ensures
            r.model() == ended(spec_start()),
    {
        Inner {
            phase: Phase::Done,
            username: Vec::new(),
            password: Vec::new(),
            domain: Vec::new(),
            _trace: Ghost(
                Trace {
                    greeting: Seq::empty(),
                    auth: Seq::empty(),
                    request: Seq::empty(),
                    sent: Seq::empty(),
                },
            ),
        }
    }

    /// Records a slice consumed from the method selection message.
    fn read_greeting(&mut self, Ghost(bytes): Ghost<Seq<u8>>)
        ensures
            final(self).model() == (Model {
                greeting: old(self).model().greeting + bytes,
                ..old(self).model()
            }),
    {
        self._trace = Ghost(Trace { greeting: self._trace@.greeting + bytes, ..self._trace@ });
    }

    /// Records a slice consumed from the username and password request.
    fn read_auth(&mut self, Ghost(bytes): Ghost<Seq<u8>>)
        ensures
            final(self).model() == (Model {
                auth: old(self).model().auth + bytes,
                ..old(self).model()
            }),
    {
        self._trace = Ghost(Trace { auth: self._trace@.auth + bytes, ..self._trace@ });
    }

    /// Records a slice consumed from the connect request.
    fn read_request(&mut self, Ghost(bytes): Ghost<Seq<u8>>)
        ensures
            final(self).model() == (Model {
                request: old(self).model().request + bytes,
                ..old(self).model()
            }),
    {
        self._trace = Ghost(Trace { request: self._trace@.request + bytes, ..self._trace@ });
    }

    /// Ends the handshake and drops the fields it held.
    fn end(&mut self)
        ensures
            final(self).model() == ended(old(self).model()),
    {
        self.phase = Phase::Done;
        self.username = Vec::new();
        self.password = Vec::new();
        self.domain = Vec::new();
    }

    /// Ends the handshake with these bytes to write.
    fn close(&mut self, bytes: Vec<u8>) -> (step: Step)
        ensures
            final(self).model() == ended(
                Model { sent: old(self).model().sent + bytes@, ..old(self).model() },
            ),
            step@ == StepModel::Close(bytes@),
    {
        self._trace = Ghost(Trace { sent: self._trace@.sent + bytes@, ..self._trace@ });
        self.end();
        Step::Close(bytes)
    }

    /// Moves to `phase` with these bytes to write first.
    fn reply(&mut self, phase: Phase, bytes: Vec<u8>) -> (step: Step)
        ensures
            final(self).model() == (Model {
                phase,
                sent: old(self).model().sent + bytes@,
                ..old(self).model()
            }),
            step@ == StepModel::Reply(bytes@),
    {
        self._trace = Ghost(Trace { sent: self._trace@.sent + bytes@, ..self._trace@ });
        self.phase = phase;
        Step::Reply(bytes)
    }

    /// Moves to `phase` and asks for its bytes.
    fn need(&mut self, phase: Phase) -> (step: Step)
        ensures
            final(self).model() == (Model { phase, ..old(self).model() }),
            step@ == StepModel::Need(spec_need(phase)),
    {
        self.phase = phase;
        Step::Need(need_of(phase))
    }
}

/// One SOCKS5 handshake: the parser's state for one accepted connection.
///
/// It views as its [`Model`]: the phase, the fields held, and the bytes
/// consumed and written so far. Every handshake satisfies `spec_inv`.
pub struct Handshake {
    inner: Inner,
}

impl Handshake {
    /// The handshake as the specification sees it.
    pub closed spec fn model(self) -> Model {
        self.inner.model()
    }

    /// SX-2, SX-3, SX-5, SX-7. Each phase has read and written what
    /// [`spec_inv`] says.
    #[verifier::type_invariant]
    spec fn reached(self) -> bool {
        spec_inv(self.inner.model())
    }
}

impl View for Handshake {
    type V = Model;

    open spec fn view(&self) -> Model {
        self.model()
    }
}

/// SX-1. The bytes the next `feed` takes in this phase.
fn need_of(phase: Phase) -> (count: u16)
    ensures
        count == spec_need(phase),
{
    match phase {
        Phase::Greeting | Phase::AuthHeader | Phase::Port => 2,
        Phase::Methods(len) | Phase::Username(len) | Phase::Password(len) | Phase::Domain(len) => {
            u16::from(len)
        },
        Phase::PasswordLength | Phase::DomainLength => 1,
        Phase::Request => 4,
        Phase::AddrV4 => 6,
        Phase::AddrV6 => 18,
        Phase::Done => 0,
    }
}

/// The two bytes of a method selection reply or a subnegotiation status.
#[expect(
    clippy::vec_init_then_push,
    reason = "`vec!` expands to a call that Verus's API-safety check rejects"
)]
fn pair(first: u8, second: u8) -> (r: Vec<u8>)
    ensures
        r@ == seq![first, second],
{
    let mut r: Vec<u8> = Vec::new();
    r.push(first);
    r.push(second);
    proof {}
    r
}

/// SX-6. The ten bytes of a reply to a connect request.
#[expect(
    clippy::vec_init_then_push,
    reason = "`vec!` expands to a call that Verus's API-safety check rejects"
)]
fn reply_bytes(code: u8) -> (r: Vec<u8>)
    ensures
        r@ == spec_reply(code),
{
    let mut r: Vec<u8> = Vec::new();
    r.push(VERSION);
    r.push(code);
    r.push(0);
    r.push(ATYP_V4);
    r.push(0);
    r.push(0);
    r.push(0);
    r.push(0);
    r.push(0);
    r.push(0);
    proof {}
    r
}

/// SX-5. Whether a method list offers `wanted`.
fn has_byte(bytes: &[u8], wanted: u8) -> (r: bool)
    ensures
        r == bytes@.contains(wanted),
{
    let mut i: usize = 0;
    while i < bytes.len()
        invariant
            i <= bytes@.len(),
            forall|k: int| 0 <= k < i ==> bytes@[k] != wanted,
        decreases bytes@.len() - i,
    {
        if bytes[i] == wanted {
            return true;
        }
        i += 1;
    }
    false
}

/// SX-7. The port two `DST.PORT` bytes name, in network order.
fn port_of(high: u8, low: u8) -> (r: u16)
    ensures
        r == spec_port(high, low),
{
    u16::from(high) * 256 + u16::from(low)
}

/// SX-3, SX-9. Ends a connect request for `host` and `port`: asks the map
/// whether the credentials read are registered and their slot may go to this
/// host, and issues the token if so.
fn finish(inner: &mut Inner, host: Host, port: u16, creds: &mut CredentialMap) -> (step: Step)
    requires
        spec_valid_host(host@),
    ensures
        final(creds)@ == old(creds)@,
        finishing(old(inner).model(), host@, port, old(creds)@, old(creds).pins()) == (Outcome {
            next: final(inner).model(),
            step: step@,
            pins: final(creds).pins(),
        }),
{
    let ghost issue = Issue {
        username: inner.username@,
        password: inner.password@,
        map: creds@,
        pins: creds.pins(),
    };
    match creds.permit(inner.username.as_slice(), inner.password.as_slice(), &host) {
        Admission::Unknown => inner.close(reply_bytes(REP_FAILURE)),
        Admission::Elsewhere => inner.close(reply_bytes(REP_NOT_ALLOWED)),
        Admission::Granted(slot) => {
            inner.end();
            Step::Connect(Authorized { slot, host, port, _issue: Ghost(issue) })
        },
    }
}

/// One step of the handshake, on the state without its type invariant.
fn advance(inner: &mut Inner, bytes: &[u8], creds: &mut CredentialMap) -> (step: Step)
    requires
        spec_inv(old(inner).model()),
    ensures
        final(creds)@ == old(creds)@,
        spec_feed(old(inner).model(), bytes@, old(creds)@, old(creds).pins()) == (Outcome {
            next: final(inner).model(),
            step: step@,
            pins: final(creds).pins(),
        }),
        spec_inv(final(inner).model()),
{
    let ghost before = inner.model();
    let ghost map = creds@;
    let ghost pins = creds.pins();
    proof {
        lemma_sx2_feed_keeps_the_invariant(before, bytes@, map, pins);
    }
    let phase = inner.phase;
    match phase {
        // A handshake that has ended closes again, whatever it is fed.
        Phase::Done => Step::Close(Vec::new()),
        // A slice of the wrong length is not read.
        _ if bytes.len() != need_of(phase) as usize => inner.close(Vec::new()),
        Phase::Greeting => {
            inner.read_greeting(Ghost(bytes@));
            if bytes[0] != VERSION || bytes[1] == 0 {
                inner.close(pair(VERSION, METHOD_NONE))
            } else {
                inner.need(Phase::Methods(bytes[1]))
            }
        },
        Phase::Methods(_) => {
            inner.read_greeting(Ghost(bytes@));
            if has_byte(bytes, METHOD_USERPASS) {
                inner.reply(Phase::AuthHeader, pair(VERSION, METHOD_USERPASS))
            } else {
                inner.close(pair(VERSION, METHOD_NONE))
            }
        },
        Phase::AuthHeader => {
            inner.read_auth(Ghost(bytes@));
            if bytes[0] != AUTH_VERSION || bytes[1] == 0 {
                inner.close(pair(AUTH_VERSION, AUTH_FAILED))
            } else {
                inner.need(Phase::Username(bytes[1]))
            }
        },
        Phase::Username(_) => {
            inner.read_auth(Ghost(bytes@));
            inner.username = copy_bytes(bytes);
            inner.need(Phase::PasswordLength)
        },
        Phase::PasswordLength => {
            inner.read_auth(Ghost(bytes@));
            if bytes[0] == 0 {
                inner.close(pair(AUTH_VERSION, AUTH_FAILED))
            } else {
                inner.need(Phase::Password(bytes[0]))
            }
        },
        Phase::Password(_) => {
            inner.read_auth(Ghost(bytes@));
            if creds.knows(inner.username.as_slice(), bytes) {
                inner.password = copy_bytes(bytes);
                inner.reply(Phase::Request, pair(AUTH_VERSION, AUTH_OK))
            } else {
                inner.close(pair(AUTH_VERSION, AUTH_FAILED))
            }
        },
        Phase::Request => {
            inner.read_request(Ghost(bytes@));
            if bytes[0] != VERSION {
                inner.close(reply_bytes(REP_FAILURE))
            } else if bytes[1] != CMD_CONNECT {
                inner.close(reply_bytes(REP_COMMAND))
            } else if bytes[2] != 0 {
                inner.close(reply_bytes(REP_FAILURE))
            } else if bytes[3] == ATYP_V4 {
                inner.need(Phase::AddrV4)
            } else if bytes[3] == ATYP_DOMAIN {
                inner.need(Phase::DomainLength)
            } else if bytes[3] == ATYP_V6 {
                inner.need(Phase::AddrV6)
            } else {
                inner.close(reply_bytes(REP_ADDRESS_TYPE))
            }
        },
        Phase::AddrV4 => {
            inner.read_request(Ghost(bytes@));
            let host = Host::V4([bytes[0], bytes[1], bytes[2], bytes[3]]);
            proof {
                assert(host@.addr =~= bytes@.take(4));
            }
            finish(inner, host, port_of(bytes[4], bytes[5]), creds)
        },
        Phase::AddrV6 => {
            inner.read_request(Ghost(bytes@));
            let host = Host::V6(
                [
                    bytes[0],
                    bytes[1],
                    bytes[2],
                    bytes[3],
                    bytes[4],
                    bytes[5],
                    bytes[6],
                    bytes[7],
                    bytes[8],
                    bytes[9],
                    bytes[10],
                    bytes[11],
                    bytes[12],
                    bytes[13],
                    bytes[14],
                    bytes[15],
                ],
            );
            proof {
                assert(host@.addr =~= bytes@.take(16));
            }
            finish(inner, host, port_of(bytes[16], bytes[17]), creds)
        },
        Phase::DomainLength => {
            inner.read_request(Ghost(bytes@));
            if bytes[0] == 0 {
                inner.close(reply_bytes(REP_FAILURE))
            } else {
                inner.need(Phase::Domain(bytes[0]))
            }
        },
        Phase::Domain(_) => {
            inner.read_request(Ghost(bytes@));
            inner.domain = copy_bytes(bytes);
            inner.need(Phase::Port)
        },
        Phase::Port => {
            inner.read_request(Ghost(bytes@));
            let mut name: Vec<u8> = Vec::new();
            core::mem::swap(&mut name, &mut inner.domain);
            finish(inner, Host::Domain(name), port_of(bytes[0], bytes[1]), creds)
        },
    }
}

impl Handshake {
    /// A handshake for a connection that was just accepted. It has read and
    /// written nothing, and its first read is the two bytes of `VER` and
    /// `NMETHODS` (SX-1). It is ten feeds or fewer from its end (SX-8).
    #[expect(
        clippy::new_without_default,
        reason = "a `Default` impl would be code outside `verus!`, and `new` is the one way to start a handshake"
    )]
    pub fn new() -> (r: Handshake)
        ensures
            r@ == spec_start(),
            r@.phase is Greeting,
            r@.consumed() == Seq::<u8>::empty(),
            r@.sent == Seq::<u8>::empty(),
            spec_need(r@.phase) == 2,
    {
        proof {}
        Handshake {
            inner: Inner {
                phase: Phase::Greeting,
                username: Vec::new(),
                password: Vec::new(),
                domain: Vec::new(),
                _trace: Ghost(
                    Trace {
                        greeting: Seq::empty(),
                        auth: Seq::empty(),
                        request: Seq::empty(),
                        sent: Seq::empty(),
                    },
                ),
            },
        }
    }

    /// How many bytes the next [`Handshake::feed`] takes: the shell reads
    /// exactly this many. It is 0 once the handshake has ended.
    ///
    /// SX-1: a fixed header size, or the length the peer declared in the byte
    /// read before, so at most 255.
    pub fn need(&self) -> (count: u16)
        ensures
            count == spec_need(self@.phase),
            count <= 255,
            count == 0 <==> self@.phase is Done,
    {
        proof {
            use_type_invariant(self);
        }
        need_of(self.inner.phase)
    }

    /// Where the handshake is: the field the next `feed` reads (SX-1).
    pub fn phase(&self) -> (phase: Phase)
        ensures
            phase == self@.phase,
    {
        self.inner.phase
    }

    /// Takes the bytes the shell just read and says what to do next. `creds`
    /// is the helper's one credential map. It is taken mutably because a
    /// `Connect` on a per-destination slot pins the slot; the registered
    /// credentials never change here.
    ///
    /// The replies: a rejected method selection writes `05 FF`, a failed
    /// subnegotiation `01 01`, and a rejected request the ten bytes
    /// `05 code 00 01 00 00 00 00 00 00`, with code `X'07'` for a command
    /// other than `CONNECT`, `X'08'` for an address type other than IPv4,
    /// domain name and IPv6, `X'02'` for a per-destination slot pinned to
    /// another host, and `X'01'` otherwise. Nothing is written for a slice of
    /// the wrong length or after the handshake has ended.
    ///
    /// The step, the state afterwards and the pins afterwards are those of
    /// `spec_feed`; the clauses below restate what a caller relies on.
    ///
    /// - SX-1. A slice whose length is not [`Handshake::need`] is not read:
    ///   the answer is `Close` with nothing to write. A slice of that length
    ///   is consumed whole. `Need(n)` is the next read.
    /// - SX-2. A handshake consumes at most 1,032 bytes: 257 of method
    ///   selection, 513 of authentication and 262 of request.
    /// - SX-3. `Connect` is returned only if the username and password read
    ///   are registered in `creds` at this call, and its slot is theirs.
    /// - SX-5. `Connect` is returned only after the client offered method
    ///   `X'02'` and the handshake wrote `05 02` and then `01 00`, and
    ///   nothing else.
    /// - SX-6. Every rejection is a `Close`
    ///   (`lemma_sx6_request_rejections`,
    ///   `lemma_sx6_greeting_and_authentication_rejections`).
    /// - SX-7. The token's host and port are the `DST.ADDR` and `DST.PORT`
    ///   bytes read: the request consumed is the encoding of exactly that
    ///   host and port.
    /// - SX-8. No input makes it panic. `Connect` and `Close` end the
    ///   handshake; any other step lowers `spec_rank`, which starts at 10.
    /// - SX-9 (proposed). `Connect` on a per-destination slot is returned
    ///   only if the slot had no pin or was pinned to this host, and pins it
    ///   to this host. No other call changes a pin, and none removes one.
    pub fn feed(&mut self, bytes: &[u8], creds: &mut CredentialMap) -> (step: Step)
        ensures
            spec_feed(old(self)@, bytes@, old(creds)@, old(creds).pins()) == (Outcome {
                next: final(self)@,
                step: step@,
                pins: final(creds).pins(),
            }),
            final(creds)@ == old(creds)@,
            // SX-1. What is consumed, and what is written.
            final(self)@.consumed() == if old(self)@.phase is Done || bytes@.len() != spec_need(
                old(self)@.phase,
            ) {
                old(self)@.consumed()
            } else {
                old(self)@.consumed() + bytes@
            },
            step matches Step::Reply(written) ==> final(self)@.sent == old(self)@.sent + written@,
            step matches Step::Close(written) ==> final(self)@.sent == old(self)@.sent + written@,
            step is Need || step is Connect ==> final(self)@.sent == old(self)@.sent,
            step matches Step::Need(count) ==> count == spec_need(final(self)@.phase) && 1 <= count
                <= 255,
            bytes@.len() != spec_need(old(self)@.phase) ==> step@ == StepModel::Close(
                Seq::<u8>::empty(),
            ),
            // SX-2. The bound.
            final(self)@.greeting.len() <= 257,
            final(self)@.auth.len() <= 513,
            final(self)@.request.len() <= 262,
            final(self)@.consumed().len() <= 1032,
            step matches Step::Connect(authorized) ==> {
                // SX-5. Order.
                &&& spec_offers_userpass(final(self)@.greeting)
                &&& old(self)@.sent == seq![
                    VERSION,
                    METHOD_USERPASS,
                    AUTH_VERSION,
                    AUTH_OK,
                ]
                // SX-3. Authorisation.
                &&& final(self)@.auth == spec_auth_bytes(old(self)@.username, old(self)@.password)
                &&& old(creds)@.contains_key((old(self)@.username, old(self)@.password))
                &&& authorized@.slot == old(creds)@[(
                    old(self)@.username,
                    old(self)@.password,
                )]
                // SX-7. Target fidelity.
                &&& spec_valid_host(authorized@.host)
                &&& final(self)@.request == spec_request_bytes(
                    authorized@.host,
                    authorized@.port,
                )
                // SX-9. The pin.
                &&& !spec_pinned_elsewhere(old(creds).pins(), authorized@.slot, authorized@.host)
                &&& final(creds).pins() == spec_pins_after(
                    old(creds).pins(),
                    authorized@.slot,
                    authorized@.host,
                )
            },
            // SX-9. No other step changes a pin, and none removes one.
            !(step is Connect) ==> final(creds).pins() == old(creds).pins(),
            spec_pins_kept(old(creds).pins(), final(creds).pins()),
            // SX-8. Termination.
            step is Connect || step is Close ==> final(self)@.phase is Done,
            !(step is Connect || step is Close) ==> spec_rank(final(self)@.phase) < spec_rank(
                old(self)@.phase,
            ),
    {
        let ghost before = self@;
        let ghost map = creds@;
        let ghost pins = creds.pins();
        proof {
            use_type_invariant(&*self);
        }
        // The state is taken out while it changes: a type invariant cannot be
        // broken between two assignments.
        let mut inner = Inner::ended();
        core::mem::swap(&mut self.inner, &mut inner);
        let step = advance(&mut inner, bytes, creds);
        core::mem::swap(&mut self.inner, &mut inner);
        proof {
            // Verus proves the clauses without these calls, at fifteen times
            // the cost; each call carries the clause its name says.
            lemma_sx1_feed_consumes_exactly_the_slice(before, bytes@, map, pins);
            if bytes@.len() != spec_need(before.phase) {
                lemma_sx1_wrong_length_closes_unread(before, bytes@, bytes@, map, pins);
            }
            lemma_sx1_need_is_a_header_size_or_a_declared_length(self@);
            lemma_sx2_a_handshake_consumes_at_most_1032_bytes(self@);
            lemma_sx3_connect_only_for_a_registered_credential(before, bytes@, map, pins);
            lemma_sx5_connect_only_after_method_02_and_status_00(before, bytes@, map, pins);
            lemma_sx7_target_is_the_bytes_received(before, bytes@, map, pins);
            lemma_sx8_feed_ends_or_descends(before, bytes@, map, pins);
            lemma_sx9_connect_respects_and_sets_the_pin(before, bytes@, map, pins);
        }
        step
    }
}

/// SX-11 (proposed). The reply the shell writes after it tried to open the
/// stream an [`Authorized`] named: the ten bytes of an RFC 1928 reply with
/// code `X'00'` when the stream is open, `X'04'` when the host could not be
/// reached and `X'01'` otherwise, and a bound address of `0.0.0.0` and port 0.
pub fn connect_reply(outcome: ConnectOutcome) -> (r: Vec<u8>)
    ensures
        r@ == spec_reply(
            match outcome {
                ConnectOutcome::Connected => REP_SUCCEEDED,
                ConnectOutcome::HostUnreachable => REP_HOST_UNREACHABLE,
                ConnectOutcome::Failed => REP_FAILURE,
            },
        ),
        r@.len() == 10,
        r@[0] == VERSION,
        r@[1] == 0 <==> outcome is Connected,
{
    match outcome {
        ConnectOutcome::Connected => reply_bytes(REP_SUCCEEDED),
        ConnectOutcome::HostUnreachable => reply_bytes(REP_HOST_UNREACHABLE),
        ConnectOutcome::Failed => reply_bytes(REP_FAILURE),
    }
}

/// SX-2. A new handshake satisfies the invariant.
pub proof fn lemma_sx2_start_satisfies_the_invariant()
    ensures
        spec_inv(spec_start()),
        spec_start().phase is Greeting,
        spec_start().consumed() == Seq::<u8>::empty(),
        spec_start().sent == Seq::<u8>::empty(),
        spec_rank(spec_start().phase) == 10,
{
}

/// SX-2. Every `feed` keeps the invariant, so it holds of every handshake.
pub proof fn lemma_sx2_feed_keeps_the_invariant(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
    ensures
        spec_inv(spec_feed(m, bytes, map, pins).next),
{
    let next = spec_feed(m, bytes, map, pins).next;
    if !(m.phase is Done) && bytes.len() == spec_need(m.phase) {
        match m.phase {
            Phase::Methods(_) => {
                if bytes.contains(METHOD_USERPASS) {
                    let j = choose|j: int| 0 <= j < bytes.len() && bytes[j] == METHOD_USERPASS;
                    assert(next.greeting[j + 2] == METHOD_USERPASS);
                }
            },
            Phase::Username(_) => {
                assert(next.auth =~= seq![AUTH_VERSION, next.username.len() as u8] + next.username);
            },
            Phase::PasswordLength => {
                if bytes[0] != 0 {
                    assert(next.auth =~= seq![AUTH_VERSION, m.username.len() as u8] + m.username
                        + seq![bytes[0]]);
                }
            },
            Phase::Password(_) => {
                if map.contains_key((m.username, bytes)) {
                    assert(next.sent =~= seq![VERSION, METHOD_USERPASS, AUTH_VERSION, AUTH_OK]);
                }
            },
            Phase::Request => {
                if bytes[0] == VERSION && bytes[1] == CMD_CONNECT && bytes[2] == 0 {
                    assert(next.request =~= seq![VERSION, CMD_CONNECT, 0u8, bytes[3]]);
                }
            },
            Phase::DomainLength => {
                if bytes[0] != 0 {
                    assert(next.request =~= seq![VERSION, CMD_CONNECT, 0u8, ATYP_DOMAIN, bytes[0]]);
                }
            },
            Phase::Greeting
            | Phase::AuthHeader
            | Phase::Domain(_)
            | Phase::AddrV4
            | Phase::AddrV6
            | Phase::Port
            | Phase::Done => {},
        }
    }
}

/// SX-1. Declared lengths. Every read is a fixed header size (2, 1, 4, 6 or
/// 18 bytes) or the length the peer declared in the byte consumed just
/// before: `NMETHODS`, `ULEN`, `PLEN` or the domain length octet. It is never
/// more than 255 bytes, and never zero before the handshake has ended.
pub proof fn lemma_sx1_need_is_a_header_size_or_a_declared_length(m: Model)
    requires
        spec_inv(m),
    ensures
        match m.phase {
            Phase::Greeting => spec_need(m.phase) == 2,
            Phase::Methods(count) => spec_need(m.phase) == count && m.greeting.len() == 2
                && m.greeting[1] == count,
            Phase::AuthHeader => spec_need(m.phase) == 2,
            Phase::Username(len) => spec_need(m.phase) == len && m.auth.len() == 2 && m.auth[1]
                == len,
            Phase::PasswordLength => spec_need(m.phase) == 1,
            Phase::Password(len) => spec_need(m.phase) == len && m.auth.len() == 3
                + m.username.len() && m.auth[m.auth.len() - 1] == len,
            Phase::Request => spec_need(m.phase) == 4,
            Phase::AddrV4 => spec_need(m.phase) == 6,
            Phase::AddrV6 => spec_need(m.phase) == 18,
            Phase::DomainLength => spec_need(m.phase) == 1,
            Phase::Domain(len) => spec_need(m.phase) == len && m.request.len() == 5 && m.request[4]
                == len,
            Phase::Port => spec_need(m.phase) == 2,
            Phase::Done => spec_need(m.phase) == 0,
        },
        spec_need(m.phase) <= 255,
        spec_need(m.phase) == 0 <==> m.phase is Done,
{
}

/// SX-1. A slice of the wrong length is not read: the handshake closes with
/// nothing to write, consumes nothing and changes no pin, and the outcome is
/// the same whatever the slice holds.
pub proof fn lemma_sx1_wrong_length_closes_unread(
    m: Model,
    a: Seq<u8>,
    b: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        a.len() != spec_need(m.phase),
        b.len() != spec_need(m.phase),
    ensures
        spec_feed(m, a, map, pins) == spec_feed(m, b, map, pins),
        spec_feed(m, a, map, pins).step == StepModel::Close(Seq::<u8>::empty()),
        spec_feed(m, a, map, pins).next.phase is Done,
        spec_feed(m, a, map, pins).next.consumed() == m.consumed(),
        spec_feed(m, a, map, pins).next.sent == m.sent,
        spec_feed(m, a, map, pins).pins == pins,
{
}

/// SX-1. A slice of the needed length is consumed whole, and nothing else
/// is: the bytes consumed grow by exactly the slice, the bytes written grow
/// by exactly what the step says to write, and a `Need` asks for the next
/// phase's read.
pub proof fn lemma_sx1_feed_consumes_exactly_the_slice(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
    ensures
        ({
            let out = spec_feed(m, bytes, map, pins);
            &&& out.next.consumed() == if m.phase is Done || bytes.len() != spec_need(m.phase) {
                m.consumed()
            } else {
                m.consumed() + bytes
            }
            &&& out.step matches StepModel::Reply(written) ==> out.next.sent == m.sent + written
            &&& out.step matches StepModel::Close(written) ==> out.next.sent == m.sent + written
            &&& out.step is Need || out.step is Connect ==> out.next.sent == m.sent
            &&& out.step matches StepModel::Need(count) ==> count == spec_need(out.next.phase)
        }),
{
}

/// SX-2. Bound. A handshake consumes at most 1,032 bytes: 257 of method
/// selection, 513 of authentication and 262 of request.
pub proof fn lemma_sx2_a_handshake_consumes_at_most_1032_bytes(m: Model)
    requires
        spec_inv(m),
    ensures
        m.greeting.len() <= 257,
        m.auth.len() <= 513,
        m.request.len() <= 262,
        m.consumed() == m.greeting + m.auth + m.request,
        m.consumed().len() <= 1032,
{
}

/// SX-3. Authorisation. `Connect` is returned only if the username and
/// password the handshake read are registered in the map this call was
/// given, and the slot granted is theirs. The two are the ones the
/// authentication message carried, each 1 to 255 bytes.
pub proof fn lemma_sx3_connect_only_for_a_registered_credential(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
    ensures
        spec_feed(m, bytes, map, pins).step matches StepModel::Connect(grant) ==> {
            &&& map.contains_key((m.username, m.password))
            &&& grant.slot == map[(m.username, m.password)]
            &&& 1 <= m.username.len() <= 255
            &&& 1 <= m.password.len() <= 255
            &&& spec_feed(m, bytes, map, pins).next.auth == spec_auth_bytes(m.username, m.password)
        },
{
}

/// SX-3. The authentication message holds the username and password as RFC
/// 1929 lays them out, so the two the handshake holds are bytes it received.
pub proof fn lemma_sx3_auth_bytes_carry_the_credentials(username: Seq<u8>, password: Seq<u8>)
    requires
        1 <= username.len() <= 255,
        1 <= password.len() <= 255,
    ensures
        ({
            let auth = spec_auth_bytes(username, password);
            let ulen = username.len() as int;
            &&& auth.len() == 3 + ulen + password.len()
            &&& auth[0] == AUTH_VERSION
            &&& auth[1] as int == ulen
            &&& auth.subrange(2, 2 + ulen) == username
            &&& auth[2 + ulen] as int == password.len()
            &&& auth.subrange(3 + ulen, auth.len() as int) == password
        }),
{
}

/// SX-3. The status `X'00'` is written only for a registered username and
/// password: the feed that reads the password replies `01 00` exactly when
/// the map this call was given holds the two, and closes with `01 01`
/// otherwise.
pub proof fn lemma_sx3_status_00_only_for_a_registered_credential(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
        m.phase is Password,
        bytes.len() == spec_need(m.phase),
    ensures
        ({
            let out = spec_feed(m, bytes, map, pins);
            if map.contains_key((m.username, bytes)) {
                &&& out.step == StepModel::Reply(seq![AUTH_VERSION, AUTH_OK])
                &&& out.next.phase is Request
                &&& out.next.password == bytes
            } else {
                out.step == StepModel::Close(seq![AUTH_VERSION, AUTH_FAILED])
            }
        }),
{
}

/// SX-3, SX-9. How a connect request ends. The slice that completes it,
/// with the credentials the handshake read, gives exactly one of three
/// answers: the reply `X'01'` and a close when the credentials are not
/// registered in the map this call was given (they were removed since the
/// status `X'00'`); the reply `X'02'` and a close when their slot is pinned
/// to another host; and otherwise `Connect`, for their slot and for the host
/// and port the request named.
pub proof fn lemma_sx3_a_request_ends_in_connect_or_a_reply(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
        m.phase is AddrV4 || m.phase is AddrV6 || m.phase is Port,
        bytes.len() == spec_need(m.phase),
    ensures
        ({
            let step = spec_feed(m, bytes, map, pins).step;
            let key = (m.username, m.password);
            let host = spec_target_host(m, bytes);
            if !map.contains_key(key) {
                step == StepModel::Close(spec_reply(REP_FAILURE))
            } else if spec_pinned_elsewhere(pins, map[key], host) {
                step == StepModel::Close(spec_reply(REP_NOT_ALLOWED))
            } else {
                step == StepModel::Connect(
                    Grant { slot: map[key], host, port: spec_target_port(m, bytes) },
                )
            }
        }),
        spec_feed(m, bytes, map, pins).step is Connect <==> map.contains_key(
            (m.username, m.password),
        ) && !spec_pinned_elsewhere(
            pins,
            map[(m.username, m.password)],
            spec_target_host(m, bytes),
        ),
{
}

/// SX-5. Order. `Connect` is returned only after the client offered method
/// `X'02'` in a version 5 method selection and the handshake wrote the
/// method reply `05 02` and the status `01 00`, and nothing else.
pub proof fn lemma_sx5_connect_only_after_method_02_and_status_00(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
    ensures
        spec_feed(m, bytes, map, pins).step is Connect ==> {
            &&& m.sent == seq![VERSION, METHOD_USERPASS, AUTH_VERSION, AUTH_OK]
            &&& spec_offers_userpass(m.greeting)
            &&& spec_feed(m, bytes, map, pins).next.greeting == m.greeting
            &&& m.greeting[0] == VERSION
            &&& exists|i: int|
                2 <= i < m.greeting.len() && #[trigger] m.greeting[i] == METHOD_USERPASS
        },
{
}

/// SX-5. Method selection. The reply to a method list is `05 02` when the
/// list holds `X'02'`, and `05 FF` with the connection closed when it does
/// not, whatever else it offers.
pub proof fn lemma_sx5_method_reply_is_02_or_ff(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
        m.phase is Methods,
        bytes.len() == spec_need(m.phase),
    ensures
        ({
            let out = spec_feed(m, bytes, map, pins);
            if bytes.contains(METHOD_USERPASS) {
                out.step == StepModel::Reply(seq![VERSION, METHOD_USERPASS])
                    && out.next.phase is AuthHeader
            } else {
                out.step == StepModel::Close(seq![VERSION, METHOD_NONE])
            }
        }),
{
}

/// SX-5. There is no path through method `X'00'`. The only replies that keep
/// a handshake going are the method reply `05 02` and the status `01 00`, so
/// what a handshake has written is nothing while the method list is read,
/// `05 02` during authentication and `05 02 01 00` during the request.
pub proof fn lemma_sx5_no_path_through_no_authentication(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
    ensures
        match m.phase {
            Phase::Greeting | Phase::Methods(_) => m.sent == Seq::<u8>::empty(),
            Phase::AuthHeader
            | Phase::Username(_)
            | Phase::PasswordLength
            | Phase::Password(_) => m.sent == seq![VERSION, METHOD_USERPASS],
            Phase::Request
            | Phase::AddrV4
            | Phase::AddrV6
            | Phase::DomainLength
            | Phase::Domain(_)
            | Phase::Port => m.sent == seq![VERSION, METHOD_USERPASS, AUTH_VERSION, AUTH_OK],
            Phase::Done => true,
        },
        spec_feed(m, bytes, map, pins).step matches StepModel::Reply(reply) ==> {
            ||| m.phase is Methods && reply == seq![VERSION, METHOD_USERPASS]
            ||| m.phase is Password && reply == seq![AUTH_VERSION, AUTH_OK]
        },
{
}

/// SX-6. The reply to a connect request is the ten bytes of RFC 1928,
/// section 6: version 5, the reply code, a reserved zero, address type IPv4,
/// and a bound address and port of zeros.
pub proof fn lemma_sx6_reply_format(code: u8)
    ensures
        spec_reply(code).len() == 10,
        spec_reply(code)[0] == VERSION,
        spec_reply(code)[1] == code,
        spec_reply(code)[2] == 0,
        spec_reply(code)[3] == ATYP_V4,
        forall|i: int| 4 <= i < 10 ==> #[trigger] spec_reply(code)[i] == 0,
{
}

/// SX-6. Rejections of a connect request. The first of `VER`, `CMD`, `RSV`
/// and `ATYP`, in that order, that is not acceptable decides: a wrong
/// version closes with reply code `X'01'`, a command other than `CONNECT`
/// with `X'07'`, a non-zero `RSV` with `X'01'`, and an address type other
/// than `X'01'`, `X'03'` or `X'04'` with `X'08'`. An acceptable header goes on
/// to the address.
pub proof fn lemma_sx6_request_rejections(m: Model, bytes: Seq<u8>, map: Registered, pins: Pins)
    requires
        spec_inv(m),
        m.phase is Request,
        bytes.len() == 4,
    ensures
        ({
            let step = spec_feed(m, bytes, map, pins).step;
            if bytes[0] != VERSION {
                step == StepModel::Close(spec_reply(REP_FAILURE))
            } else if bytes[1] != CMD_CONNECT {
                step == StepModel::Close(spec_reply(REP_COMMAND))
            } else if bytes[2] != 0 {
                step == StepModel::Close(spec_reply(REP_FAILURE))
            } else if bytes[3] != ATYP_V4 && bytes[3] != ATYP_DOMAIN && bytes[3] != ATYP_V6 {
                step == StepModel::Close(spec_reply(REP_ADDRESS_TYPE))
            } else {
                step is Need
            }
        }),
{
}

/// SX-6. Rejections before the request. A method selection with a wrong
/// version or no methods closes with `05 FF`. A subnegotiation with a wrong
/// version, an empty username or an empty password, and a username and
/// password that are not registered, close with the non-zero status `01 01`.
/// An empty domain name closes with reply code `X'01'`.
pub proof fn lemma_sx6_greeting_and_authentication_rejections(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
        bytes.len() == spec_need(m.phase),
    ensures
        ({
            let step = spec_feed(m, bytes, map, pins).step;
            &&& m.phase is Greeting && (bytes[0] != VERSION || bytes[1] == 0) ==> step
                == StepModel::Close(seq![VERSION, METHOD_NONE])
            &&& m.phase is AuthHeader && (bytes[0] != AUTH_VERSION || bytes[1] == 0) ==> step
                == StepModel::Close(seq![AUTH_VERSION, AUTH_FAILED])
            &&& m.phase is PasswordLength && bytes[0] == 0 ==> step == StepModel::Close(
                seq![AUTH_VERSION, AUTH_FAILED],
            )
            &&& m.phase is Password && !map.contains_key((m.username, bytes)) ==> step
                == StepModel::Close(seq![AUTH_VERSION, AUTH_FAILED])
            &&& m.phase is DomainLength && bytes[0] == 0 ==> step == StepModel::Close(
                spec_reply(REP_FAILURE),
            )
        }),
        AUTH_FAILED != 0,
{
}

/// SX-6. Every rejection closes: a `Close` ends the handshake, and a
/// handshake that has ended answers every later slice with `Close` and
/// nothing to write, reads nothing and changes nothing.
pub proof fn lemma_sx6_a_close_ends_the_handshake(
    m: Model,
    bytes: Seq<u8>,
    later: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    ensures
        ({
            let out = spec_feed(m, bytes, map, pins);
            out.step is Close || out.step is Connect ==> {
                &&& out.next.phase is Done
                &&& spec_feed(out.next, later, map, pins) == (Outcome {
                    next: out.next,
                    step: StepModel::Close(Seq::<u8>::empty()),
                    pins,
                })
            }
        }),
{
}

/// SX-12. Acceptance, field by field: bytes the subset allows go on, to the
/// next field and to no other. A greeting of version 5 with `n` methods asks
/// for them; a subnegotiation of version 1 with a username of `n` bytes asks
/// for it; any username is taken as it is; a password length of `n` asks for
/// the password; a request `05 01 00` asks for an IPv4 address and port (6
/// bytes), an IPv6 one (18) or a domain name's length (1), as its address
/// type says; a domain length of `n` asks for the name; and any domain name
/// is taken as it is, before the port. A length may be any from 1 to 255.
/// The fields left out here have their own lemmas: a method list
/// ([`lemma_sx5_method_reply_is_02_or_ff`]), a password
/// ([`lemma_sx3_status_00_only_for_a_registered_credential`]) and the last
/// bytes of a request
/// ([`lemma_sx12_a_handshake_of_the_subset_connects`]).
pub proof fn lemma_sx12_acceptable_bytes_go_on(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
        bytes.len() == spec_need(m.phase),
    ensures
        ({
            let out = spec_feed(m, bytes, map, pins);
            let next = out.next.phase;
            match m.phase {
                Phase::Greeting => bytes[0] == 5 && bytes[1] >= 1 ==> next == Phase::Methods(
                    bytes[1],
                ) && out.step == StepModel::Need(bytes[1] as u16),
                Phase::AuthHeader => bytes[0] == 1 && bytes[1] >= 1 ==> next == Phase::Username(
                    bytes[1],
                ) && out.step == StepModel::Need(bytes[1] as u16),
                Phase::Username(_) => next is PasswordLength && out.step == StepModel::Need(1)
                    && out.next.username == bytes,
                Phase::PasswordLength => bytes[0] >= 1 ==> next == Phase::Password(bytes[0])
                    && out.step == StepModel::Need(bytes[0] as u16) && out.next.username
                    == m.username,
                Phase::Request => bytes[0] == 5 && bytes[1] == 1 && bytes[2] == 0 ==> {
                    &&& bytes[3] == 1 ==> next is AddrV4 && out.step == StepModel::Need(6)
                    &&& bytes[3] == 3 ==> next is DomainLength && out.step == StepModel::Need(1)
                    &&& bytes[3] == 4 ==> next is AddrV6 && out.step == StepModel::Need(18)
                },
                Phase::DomainLength => bytes[0] >= 1 ==> next == Phase::Domain(bytes[0]) && out.step
                    == StepModel::Need(bytes[0] as u16),
                Phase::Domain(_) => next is Port && out.step == StepModel::Need(2)
                    && out.next.domain == bytes,
                _ => true,
            }
        }),
{
}

/// SX-12. Acceptance of a whole handshake. The client sends the three
/// messages of the subset, given here in their bytes:
///
/// - `05`, a count, and as many methods, `02` among them;
/// - `01`, the username after its length, the password after its length,
///   each 1 to 255 bytes;
/// - `05 01 00`, and `01` with four address bytes, `03` with a name of 1 to
///   255 bytes after its length, or `04` with sixteen address bytes; then
///   the port, high byte first.
///
/// However the shell's reads cut them, each read being what the handshake
/// needs, the last feed answers `Connect` and every feed before it goes on.
/// The grant is for the slot the pair is registered to, the address type and
/// the address bytes sent, and the port. It takes eight feeds for an IP
/// address and ten for a domain name.
///
/// The credential map may change between two feeds, for other clients come
/// and go; what is asked is that at each feed the pair is registered to the
/// slot, and the slot is not pinned to another host.
pub proof fn lemma_sx12_a_handshake_of_the_subset_connects(
    methods: Seq<u8>,
    username: Seq<u8>,
    password: Seq<u8>,
    atyp: u8,
    addr: Seq<u8>,
    port: u16,
    slot: Slot,
    feeds: Seq<Fed>,
)
    requires
        1 <= methods.len() <= 255,
        methods.contains(2u8),
        1 <= username.len() <= 255,
        1 <= password.len() <= 255,
        ({
            ||| atyp == 1 && addr.len() == 4
            ||| atyp == 3 && 1 <= addr.len() <= 255
            ||| atyp == 4 && addr.len() == 16
        }),
        ({
            let greeting = seq![5u8, methods.len() as u8] + methods;
            let auth = seq![1u8, username.len() as u8] + username + seq![password.len() as u8]
                + password;
            let target = if atyp == 3 {
                seq![addr.len() as u8] + addr
            } else {
                addr
            };
            let request = seq![5u8, 1u8, 0u8, atyp] + target + seq![
                (port / 256) as u8,
                (port % 256) as u8,
            ];
            spec_bytes_fed(feeds) == greeting + auth + request
        }),
        spec_fed_as_needed(spec_start(), feeds),
        forall|i: int|
            0 <= i < feeds.len() ==> {
                &&& (#[trigger] feeds[i]).map.contains_key((username, password))
                &&& feeds[i].map[(username, password)] == slot
                &&& !spec_pinned_elsewhere(feeds[i].pins, slot, HostModel { atyp, addr })
            },
    ensures
        feeds.len() == if atyp == 3 {
            10int
        } else {
            8int
        },
        spec_step_at(spec_start(), feeds, feeds.len() - 1) == StepModel::Connect(
            Grant { slot, host: HostModel { atyp, addr }, port },
        ),
        forall|i: int|
            0 <= i < feeds.len() - 1 ==> {
                let step = #[trigger] spec_step_at(spec_start(), feeds, i);
                step is Need || step is Reply
            },
{
    hide(spec_feed);
    hide(spec_fed_as_needed);
    hide(spec_step_at);
    let port_bytes = seq![(port / 256) as u8, (port % 256) as u8];
    let head = seq![5u8, 1u8, 0u8, atyp];
    let target = if atyp == 3 {
        seq![addr.len() as u8] + addr
    } else {
        addr
    };
    let request = head + target + port_bytes;
    lemma_the_first_two_messages(methods, username, password, request, feeds);
    if atyp == 3 {
        assert(request =~= head + (seq![addr.len() as u8] + (addr + port_bytes)));
        lemma_a_domain_request(addr, port, slot, feeds);
    } else {
        assert(request =~= head + (addr + port_bytes));
        lemma_an_ip_request(atyp, addr, port, slot, feeds);
    }
    assert forall|i: int| 0 <= i < feeds.len() - 1 implies {
        let step = #[trigger] spec_step_at(spec_start(), feeds, i);
        step is Need || step is Reply
    } by {
        reveal(spec_goes_on);
        assert(spec_goes_on(feeds, i));
    }
}

/// The handshake after the first `count` feeds of a run.
#[verifier::opaque]
spec fn spec_after_first(feeds: Seq<Fed>, count: int) -> Model {
    spec_after_feeds(spec_start(), feeds.take(count))
}

/// Whether the bytes of a run are those of its first `count` feeds and then
/// `rest`.
#[verifier::opaque]
spec fn spec_left_after(feeds: Seq<Fed>, count: int, rest: Seq<u8>) -> bool {
    spec_bytes_fed(feeds) == spec_bytes_fed(feeds.take(count)) + rest
}

/// Whether the feed at place `at` goes on: it answers `Need` or `Reply`.
#[verifier::opaque]
spec fn spec_goes_on(feeds: Seq<Fed>, at: int) -> bool {
    let step = spec_step_at(spec_start(), feeds, at);
    step is Need || step is Reply
}

/// One feed more: the handshake after it is what the feed makes of the
/// handshake before, and its slice comes next in the run's bytes.
proof fn lemma_one_feed_more(feeds: Seq<Fed>, at: int)
    requires
        0 <= at < feeds.len(),
    ensures
        ({
            let fed = feeds[at];
            let out = spec_feed(spec_after_first(feeds, at), fed.bytes, fed.map, fed.pins);
            &&& spec_after_first(feeds, at + 1) == out.next
            &&& spec_step_at(spec_start(), feeds, at) == out.step
        }),
        spec_bytes_fed(feeds.take(at + 1)) == spec_bytes_fed(feeds.take(at)) + feeds[at].bytes,
{
    reveal(spec_after_first);
    assert(feeds.take(at + 1).drop_last() =~= feeds.take(at));
}

/// The bytes of the first feeds of a run begin the run's bytes.
proof fn lemma_the_first_feeds_come_first(feeds: Seq<Fed>, count: int)
    requires
        0 <= count <= feeds.len(),
    ensures
        spec_bytes_fed(feeds.take(count)).is_prefix_of(spec_bytes_fed(feeds)),
    decreases feeds.len(),
{
    if count == feeds.len() {
        assert(feeds.take(count) =~= feeds);
    } else {
        lemma_the_first_feeds_come_first(feeds.drop_last(), count);
        assert(feeds.drop_last().take(count) =~= feeds.take(count));
    }
}

/// One field of the subset: when a run is fed as needed and the bytes still
/// to come are `field`, of the length needed, and then `rest`, there is a
/// next feed, its slice is `field`, and `rest` is left after it.
proof fn lemma_one_field(feeds: Seq<Fed>, at: int, field: Seq<u8>, rest: Seq<u8>)
    requires
        0 <= at <= feeds.len(),
        spec_fed_as_needed(spec_start(), feeds),
        spec_left_after(feeds, at, field + rest),
        field.len() == spec_need(spec_after_first(feeds, at).phase),
        field.len() > 0,
    ensures
        at < feeds.len(),
        feeds[at].bytes == field,
        spec_left_after(feeds, at + 1, rest),
        ({
            let out = spec_feed(spec_after_first(feeds, at), field, feeds[at].map, feeds[at].pins);
            &&& spec_after_first(feeds, at + 1) == out.next
            &&& spec_step_at(spec_start(), feeds, at) == out.step
            &&& spec_goes_on(feeds, at) <==> out.step is Need || out.step is Reply
        }),
{
    hide(spec_feed);
    reveal(spec_goes_on);
    reveal(spec_after_first);
    reveal(spec_left_after);
    let before = spec_bytes_fed(feeds.take(at));
    let whole = spec_bytes_fed(feeds);
    if at == feeds.len() {
        assert(feeds.take(at) =~= feeds);
    }
    lemma_one_feed_more(feeds, at);
    lemma_the_first_feeds_come_first(feeds, at + 1);
    let slice = feeds[at].bytes;
    assert forall|k: int| 0 <= k < field.len() implies slice[k] == field[k] by {
        assert((before + slice)[before.len() + k] == whole[before.len() + k]);
        assert((before + (field + rest))[before.len() + k] == field[k]);
    }
    assert(slice =~= field);
    assert(before + (field + rest) =~= (before + field) + rest);
}

/// What one field the subset allows does, for the fields the handshake holds:
/// [`spec_feed`] without what was read and written.
proof fn lemma_a_field_is_taken(m: Model, bytes: Seq<u8>, map: Registered, pins: Pins)
    requires
        bytes.len() == spec_need(m.phase),
    ensures
        ({
            let out = spec_feed(m, bytes, map, pins);
            let next = out.next;
            let key = (m.username, m.password);
            match m.phase {
                Phase::Greeting => bytes[0] == 5 && bytes[1] >= 1 ==> next.phase == Phase::Methods(
                    bytes[1],
                ) && out.step is Need,
                Phase::Methods(_) => bytes.contains(2u8) ==> next.phase is AuthHeader
                    && out.step is Reply,
                Phase::AuthHeader => bytes[0] == 1 && bytes[1] >= 1 ==> next.phase
                    == Phase::Username(bytes[1]) && out.step is Need,
                Phase::Username(_) => next.phase is PasswordLength && next.username == bytes
                    && out.step is Need,
                Phase::PasswordLength => bytes[0] >= 1 ==> next.phase == Phase::Password(bytes[0])
                    && next.username == m.username && out.step is Need,
                Phase::Password(_) => map.contains_key((m.username, bytes))
                    ==> next.phase is Request && next.username == m.username && next.password
                    == bytes && out.step is Reply,
                Phase::Request => bytes[0] == 5 && bytes[1] == 1 && bytes[2] == 0 && (bytes[3] == 1
                    || bytes[3] == 3 || bytes[3] == 4) ==> next.phase == (if bytes[3] == 1 {
                    Phase::AddrV4
                } else if bytes[3] == 3 {
                    Phase::DomainLength
                } else {
                    Phase::AddrV6
                }) && next.username == m.username && next.password == m.password
                    && out.step is Need,
                Phase::DomainLength => bytes[0] >= 1 ==> next.phase == Phase::Domain(bytes[0])
                    && next.username == m.username && next.password == m.password
                    && out.step is Need,
                Phase::Domain(_) => next.phase is Port && next.username == m.username
                    && next.password == m.password && next.domain == bytes && out.step is Need,
                Phase::AddrV4 | Phase::AddrV6 | Phase::Port => map.contains_key(key)
                    && !spec_pinned_elsewhere(pins, map[key], spec_target_host(m, bytes))
                    ==> next.phase is Done && out.step == StepModel::Connect(
                    Grant {
                        slot: map[key],
                        host: spec_target_host(m, bytes),
                        port: spec_target_port(m, bytes),
                    },
                ),
                Phase::Done => true,
            }
        }),
{
}

/// The method selection and the username and password request: six feeds,
/// each of which goes on, and then the handshake waits for the connect
/// request, holding the pair.
proof fn lemma_the_first_two_messages(
    methods: Seq<u8>,
    username: Seq<u8>,
    password: Seq<u8>,
    request: Seq<u8>,
    feeds: Seq<Fed>,
)
    requires
        1 <= methods.len() <= 255,
        methods.contains(2u8),
        1 <= username.len() <= 255,
        1 <= password.len() <= 255,
        spec_bytes_fed(feeds) == seq![5u8, methods.len() as u8] + methods + (seq![
            1u8,
            username.len() as u8,
        ] + username + seq![password.len() as u8] + password) + request,
        spec_fed_as_needed(spec_start(), feeds),
        forall|i: int|
            0 <= i < feeds.len() ==> (#[trigger] feeds[i]).map.contains_key((username, password)),
    ensures
        feeds.len() >= 6,
        spec_left_after(feeds, 6, request),
        spec_after_first(feeds, 6).phase is Request,
        spec_after_first(feeds, 6).username == username,
        spec_after_first(feeds, 6).password == password,
        forall|i: int| 0 <= i < 6 ==> #[trigger] spec_goes_on(feeds, i),
{
    hide(spec_feed);
    hide(spec_fed_as_needed);
    let greeting = seq![5u8, methods.len() as u8];
    let auth = seq![1u8, username.len() as u8];
    let length = seq![password.len() as u8];
    let after_length = password + request;
    let after_username = length + after_length;
    let after_auth = username + after_username;
    let after_methods = auth + after_auth;
    let after_greeting = methods + after_methods;
    assert(spec_after_first(feeds, 0) == spec_start()) by {
        reveal(spec_after_first);
    }
    assert(spec_left_after(feeds, 0, greeting + after_greeting)) by {
        reveal(spec_left_after);
        assert(spec_bytes_fed(feeds) =~= greeting + after_greeting);
    }
    lemma_one_field(feeds, 0, greeting, after_greeting);
    lemma_a_field_is_taken(spec_after_first(feeds, 0), greeting, feeds[0].map, feeds[0].pins);
    lemma_one_field(feeds, 1, methods, after_methods);
    lemma_a_field_is_taken(spec_after_first(feeds, 1), methods, feeds[1].map, feeds[1].pins);
    lemma_one_field(feeds, 2, auth, after_auth);
    lemma_a_field_is_taken(spec_after_first(feeds, 2), auth, feeds[2].map, feeds[2].pins);
    lemma_one_field(feeds, 3, username, after_username);
    lemma_a_field_is_taken(spec_after_first(feeds, 3), username, feeds[3].map, feeds[3].pins);
    lemma_one_field(feeds, 4, length, after_length);
    lemma_a_field_is_taken(spec_after_first(feeds, 4), length, feeds[4].map, feeds[4].pins);
    lemma_one_field(feeds, 5, password, request);
    lemma_a_field_is_taken(spec_after_first(feeds, 5), password, feeds[5].map, feeds[5].pins);
}

/// A run that has ended has no feed after it: every slice of a run fed as
/// needed holds at least one byte, and an ended handshake needs none.
proof fn lemma_no_feed_after_the_end(feeds: Seq<Fed>, count: int)
    requires
        0 <= count <= feeds.len(),
        spec_fed_as_needed(spec_start(), feeds),
        spec_after_first(feeds, count).phase is Done,
    ensures
        feeds.len() == count,
{
    reveal(spec_after_first);
    if count < feeds.len() {
        assert(feeds[count].bytes.len() == spec_need(spec_after_first(feeds, count).phase));
    }
}

/// The connect request for an IP address: two feeds, the second of which
/// answers `Connect`.
proof fn lemma_an_ip_request(atyp: u8, addr: Seq<u8>, port: u16, slot: Slot, feeds: Seq<Fed>)
    requires
        atyp == 1 && addr.len() == 4 || atyp == 4 && addr.len() == 16,
        feeds.len() >= 6,
        spec_fed_as_needed(spec_start(), feeds),
        spec_after_first(feeds, 6).phase is Request,
        spec_left_after(
            feeds,
            6,
            seq![5u8, 1u8, 0u8, atyp] + (addr + seq![(port / 256) as u8, (port % 256) as u8]),
        ),
        forall|i: int|
            0 <= i < feeds.len() ==> {
                let key = (
                    spec_after_first(feeds, 6).username,
                    spec_after_first(feeds, 6).password,
                );
                &&& (#[trigger] feeds[i]).map.contains_key(key)
                &&& feeds[i].map[key] == slot
                &&& !spec_pinned_elsewhere(feeds[i].pins, slot, HostModel { atyp, addr })
            },
    ensures
        feeds.len() == 8,
        spec_goes_on(feeds, 6),
        spec_step_at(spec_start(), feeds, 7) == StepModel::Connect(
            Grant { slot, host: HostModel { atyp, addr }, port },
        ),
{
    hide(spec_feed);
    hide(spec_fed_as_needed);
    hide(spec_bytes_fed);
    let head = seq![5u8, 1u8, 0u8, atyp];
    let end = addr + seq![(port / 256) as u8, (port % 256) as u8];
    lemma_one_field(feeds, 6, head, end);
    lemma_a_field_is_taken(spec_after_first(feeds, 6), head, feeds[6].map, feeds[6].pins);
    lemma_one_field(feeds, 7, end, Seq::empty());
    lemma_a_field_is_taken(spec_after_first(feeds, 7), end, feeds[7].map, feeds[7].pins);
    assert(end.take(addr.len() as int) =~= addr);
    lemma_no_feed_after_the_end(feeds, 8);
}

/// The connect request for a domain name: four feeds, the last of which
/// answers `Connect`.
proof fn lemma_a_domain_request(addr: Seq<u8>, port: u16, slot: Slot, feeds: Seq<Fed>)
    requires
        1 <= addr.len() <= 255,
        feeds.len() >= 6,
        spec_fed_as_needed(spec_start(), feeds),
        spec_after_first(feeds, 6).phase is Request,
        spec_left_after(
            feeds,
            6,
            seq![5u8, 1u8, 0u8, 3u8] + (seq![addr.len() as u8] + (addr + seq![
                (port / 256) as u8,
                (port % 256) as u8,
            ])),
        ),
        forall|i: int|
            0 <= i < feeds.len() ==> {
                let key = (
                    spec_after_first(feeds, 6).username,
                    spec_after_first(feeds, 6).password,
                );
                &&& (#[trigger] feeds[i]).map.contains_key(key)
                &&& feeds[i].map[key] == slot
                &&& !spec_pinned_elsewhere(feeds[i].pins, slot, HostModel { atyp: 3, addr })
            },
    ensures
        feeds.len() == 10,
        forall|i: int| 6 <= i < 9 ==> #[trigger] spec_goes_on(feeds, i),
        spec_step_at(spec_start(), feeds, 9) == StepModel::Connect(
            Grant { slot, host: HostModel { atyp: 3, addr }, port },
        ),
{
    hide(spec_feed);
    hide(spec_fed_as_needed);
    hide(spec_bytes_fed);
    let head = seq![5u8, 1u8, 0u8, 3u8];
    let length = seq![addr.len() as u8];
    let end = seq![(port / 256) as u8, (port % 256) as u8];
    lemma_one_field(feeds, 6, head, length + (addr + end));
    lemma_a_field_is_taken(spec_after_first(feeds, 6), head, feeds[6].map, feeds[6].pins);
    lemma_one_field(feeds, 7, length, addr + end);
    lemma_a_field_is_taken(spec_after_first(feeds, 7), length, feeds[7].map, feeds[7].pins);
    lemma_one_field(feeds, 8, addr, end);
    lemma_a_field_is_taken(spec_after_first(feeds, 8), addr, feeds[8].map, feeds[8].pins);
    lemma_one_field(feeds, 9, end, Seq::empty());
    lemma_a_field_is_taken(spec_after_first(feeds, 9), end, feeds[9].map, feeds[9].pins);
    lemma_no_feed_after_the_end(feeds, 10);
}

/// SX-12 in values: three whole handshakes, slice by slice as the bridge
/// reads them, for the username `u` and the password `pw`. The client offers
/// no authentication and username and password (`00 02`). The first asks for
/// `192.0.2.7` port 443 (`01 BB`), the second for `a.b` port 80 (`00 50`),
/// the third for `2001:db8::1` port 8448 (`21 00`). Each slice is what the
/// handshake needs, and each run ends in `Connect` for the pair's slot, that
/// host and that port. So runs as
/// [`lemma_sx12_a_handshake_of_the_subset_connects`] asks for exist, for each
/// address type.
pub proof fn lemma_sx12_handshakes_in_values(map: Registered, slot: Slot)
    requires
        map.contains_key((seq![0x75u8], seq![0x70u8, 0x77u8])),
        map[(seq![0x75u8], seq![0x70u8, 0x77u8])] == slot,
    ensures
        ({
            let fed = |bytes: Seq<u8>| Fed { bytes, map, pins: Pins::empty() };
            let opened = seq![
                fed(seq![0x05u8, 0x02]),
                fed(seq![0x00u8, 0x02]),
                fed(seq![0x01u8, 0x01]),
                fed(seq![0x75u8]),
                fed(seq![0x02u8]),
                fed(seq![0x70u8, 0x77]),
            ];
            let v4 = opened + seq![
                fed(seq![0x05u8, 0x01, 0x00, 0x01]),
                fed(seq![192u8, 0, 2, 7, 0x01, 0xbb]),
            ];
            let domain = opened + seq![
                fed(seq![0x05u8, 0x01, 0x00, 0x03]),
                fed(seq![0x03u8]),
                fed(seq![0x61u8, 0x2e, 0x62]),
                fed(seq![0x00u8, 0x50]),
            ];
            let ip6 = seq![0x20u8, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01];
            let v6 = opened + seq![
                fed(seq![0x05u8, 0x01, 0x00, 0x04]),
                fed(ip6 + seq![0x21u8, 0x00]),
            ];
            &&& spec_fed_as_needed(spec_start(), v4)
            &&& spec_step_at(spec_start(), v4, 7) == StepModel::Connect(
                Grant { slot, host: HostModel { atyp: 1, addr: seq![192u8, 0, 2, 7] }, port: 443 },
            )
            &&& spec_fed_as_needed(spec_start(), domain)
            &&& spec_step_at(spec_start(), domain, 9) == StepModel::Connect(
                Grant {
                    slot,
                    host: HostModel { atyp: 3, addr: seq![0x61u8, 0x2e, 0x62] },
                    port: 80,
                },
            )
            &&& spec_fed_as_needed(spec_start(), v6)
            &&& spec_step_at(spec_start(), v6, 7) == StepModel::Connect(
                Grant { slot, host: HostModel { atyp: 4, addr: ip6 }, port: 8448 },
            )
        }),
{
    hide(spec_feed);
    hide(spec_fed_as_needed);
    hide(spec_step_at);
    let fed = |bytes: Seq<u8>| Fed { bytes, map, pins: Pins::empty() };
    let opened = seq![
        fed(seq![0x05u8, 0x02]),
        fed(seq![0x00u8, 0x02]),
        fed(seq![0x01u8, 0x01]),
        fed(seq![0x75u8]),
        fed(seq![0x02u8]),
        fed(seq![0x70u8, 0x77]),
    ];
    let v4 = opened + seq![
        fed(seq![0x05u8, 0x01, 0x00, 0x01]),
        fed(seq![192u8, 0, 2, 7, 0x01, 0xbb]),
    ];
    let ip4 = seq![192u8, 0, 2, 7];
    assert(seq![192u8, 0, 2, 7, 0x01, 0xbb] =~= ip4 + seq![0x01u8, 0xbb]);
    lemma_an_ip_request_in_values(v4, map, slot, 1, ip4, seq![0x01u8, 0xbb]);
    let domain = opened + seq![
        fed(seq![0x05u8, 0x01, 0x00, 0x03]),
        fed(seq![0x03u8]),
        fed(seq![0x61u8, 0x2e, 0x62]),
        fed(seq![0x00u8, 0x50]),
    ];
    lemma_a_domain_request_in_values(domain, map, slot);
    let ip6 = seq![0x20u8, 0x01, 0x0d, 0xb8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x01];
    let v6 = opened + seq![fed(seq![0x05u8, 0x01, 0x00, 0x04]), fed(ip6 + seq![0x21u8, 0x00])];
    lemma_an_ip_request_in_values(v6, map, slot, 4, ip6, seq![0x21u8, 0x00]);
}

/// The first six feeds of the handshakes in values are what the username `u`
/// and the password `pw` take.
spec fn spec_opened_in_values(feeds: Seq<Fed>, map: Registered) -> bool {
    &&& feeds.len() >= 6
    &&& feeds[0].bytes == seq![0x05u8, 0x02]
    &&& feeds[1].bytes == seq![0x00u8, 0x02]
    &&& feeds[2].bytes == seq![0x01u8, 0x01]
    &&& feeds[3].bytes == seq![0x75u8]
    &&& feeds[4].bytes == seq![0x02u8]
    &&& feeds[5].bytes == seq![0x70u8, 0x77]
    &&& feeds[5].map == map
    &&& map.contains_key((seq![0x75u8], seq![0x70u8, 0x77u8]))
}

/// Whether the slice at place `at` holds as many bytes as are needed there.
spec fn spec_needed_at(feeds: Seq<Fed>, at: int) -> bool {
    feeds[at].bytes.len() == spec_need(spec_after_first(feeds, at).phase)
}

/// The feed at place `at` of a run in values, when it is as long as needed.
proof fn lemma_a_value_is_taken(feeds: Seq<Fed>, at: int)
    requires
        0 <= at < feeds.len(),
        spec_needed_at(feeds, at),
    ensures
        ({
            let fed = feeds[at];
            let out = spec_feed(spec_after_first(feeds, at), fed.bytes, fed.map, fed.pins);
            &&& spec_after_first(feeds, at + 1) == out.next
            &&& spec_step_at(spec_start(), feeds, at) == out.step
        }),
{
    hide(spec_feed);
    lemma_one_feed_more(feeds, at);
}

/// Every slice of a run in values is as long as needed, said as
/// [`spec_fed_as_needed`] says it.
proof fn lemma_values_are_fed_as_needed(feeds: Seq<Fed>)
    requires
        forall|i: int| 0 <= i < feeds.len() ==> #[trigger] spec_needed_at(feeds, i),
        forall|i: int| 0 <= i < feeds.len() ==> (#[trigger] feeds[i]).bytes.len() > 0,
    ensures
        spec_fed_as_needed(spec_start(), feeds),
{
    hide(spec_feed);
    reveal(spec_after_first);
    assert forall|i: int| 0 <= i < feeds.len() implies {
        &&& (#[trigger] feeds[i]).bytes.len() == spec_need(
            spec_after_feeds(spec_start(), feeds.take(i)).phase,
        )
        &&& feeds[i].bytes.len() > 0
    } by {
        assert(spec_needed_at(feeds, i));
    }
}

/// The first six feeds of the handshakes in values: each is what the
/// handshake needs, and the pair is read.
proof fn lemma_the_opening_in_values(feeds: Seq<Fed>, map: Registered)
    requires
        spec_opened_in_values(feeds, map),
    ensures
        forall|i: int| 0 <= i < 6 ==> #[trigger] spec_needed_at(feeds, i),
        spec_after_first(feeds, 6).phase is Request,
        spec_after_first(feeds, 6).username == seq![0x75u8],
        spec_after_first(feeds, 6).password == seq![0x70u8, 0x77u8],
{
    hide(spec_feed);
    assert(spec_after_first(feeds, 0) == spec_start()) by {
        reveal(spec_after_first);
    }
    lemma_a_value_is_taken(feeds, 0);
    lemma_a_field_is_taken(spec_after_first(feeds, 0), feeds[0].bytes, feeds[0].map, feeds[0].pins);
    lemma_a_value_is_taken(feeds, 1);
    lemma_a_field_is_taken(spec_after_first(feeds, 1), feeds[1].bytes, feeds[1].map, feeds[1].pins);
    lemma_a_value_is_taken(feeds, 2);
    lemma_a_field_is_taken(spec_after_first(feeds, 2), feeds[2].bytes, feeds[2].map, feeds[2].pins);
    lemma_a_value_is_taken(feeds, 3);
    lemma_a_field_is_taken(spec_after_first(feeds, 3), feeds[3].bytes, feeds[3].map, feeds[3].pins);
    lemma_a_value_is_taken(feeds, 4);
    lemma_a_field_is_taken(spec_after_first(feeds, 4), feeds[4].bytes, feeds[4].map, feeds[4].pins);
    lemma_a_value_is_taken(feeds, 5);
    lemma_a_field_is_taken(spec_after_first(feeds, 5), feeds[5].bytes, feeds[5].map, feeds[5].pins);
}

/// The handshakes in values that ask for an IP address.
proof fn lemma_an_ip_request_in_values(
    feeds: Seq<Fed>,
    map: Registered,
    slot: Slot,
    atyp: u8,
    addr: Seq<u8>,
    port: Seq<u8>,
)
    requires
        feeds.len() == 8,
        spec_opened_in_values(feeds, map),
        map[(seq![0x75u8], seq![0x70u8, 0x77u8])] == slot,
        atyp == 1 && addr.len() == 4 || atyp == 4 && addr.len() == 16,
        port.len() == 2,
        feeds[6].bytes == seq![0x05u8, 0x01, 0x00, atyp],
        feeds[7].bytes == addr + port,
        feeds[7].map == map,
        feeds[7].pins == Pins::empty(),
    ensures
        spec_fed_as_needed(spec_start(), feeds),
        spec_step_at(spec_start(), feeds, 7) == StepModel::Connect(
            Grant { slot, host: HostModel { atyp, addr }, port: spec_port(port[0], port[1]) },
        ),
{
    hide(spec_feed);
    lemma_the_opening_in_values(feeds, map);
    lemma_a_value_is_taken(feeds, 6);
    lemma_a_field_is_taken(spec_after_first(feeds, 6), feeds[6].bytes, feeds[6].map, feeds[6].pins);
    lemma_a_value_is_taken(feeds, 7);
    assert((addr + port).take(addr.len() as int) =~= addr);
    lemma_a_field_is_taken(spec_after_first(feeds, 7), feeds[7].bytes, feeds[7].map, feeds[7].pins);
    lemma_values_are_fed_as_needed(feeds);
}

/// The handshake in values that asks for `a.b` port 80.
proof fn lemma_a_domain_request_in_values(feeds: Seq<Fed>, map: Registered, slot: Slot)
    requires
        feeds.len() == 10,
        spec_opened_in_values(feeds, map),
        map[(seq![0x75u8], seq![0x70u8, 0x77u8])] == slot,
        feeds[6].bytes == seq![0x05u8, 0x01, 0x00, 0x03],
        feeds[7].bytes == seq![0x03u8],
        feeds[8].bytes == seq![0x61u8, 0x2e, 0x62],
        feeds[9].bytes == seq![0x00u8, 0x50],
        feeds[9].map == map,
        feeds[9].pins == Pins::empty(),
    ensures
        spec_fed_as_needed(spec_start(), feeds),
        spec_step_at(spec_start(), feeds, 9) == StepModel::Connect(
            Grant { slot, host: HostModel { atyp: 3, addr: seq![0x61u8, 0x2e, 0x62] }, port: 80 },
        ),
{
    hide(spec_feed);
    lemma_the_opening_in_values(feeds, map);
    lemma_a_value_is_taken(feeds, 6);
    lemma_a_field_is_taken(spec_after_first(feeds, 6), feeds[6].bytes, feeds[6].map, feeds[6].pins);
    lemma_a_value_is_taken(feeds, 7);
    lemma_a_field_is_taken(spec_after_first(feeds, 7), feeds[7].bytes, feeds[7].map, feeds[7].pins);
    lemma_a_value_is_taken(feeds, 8);
    lemma_a_field_is_taken(spec_after_first(feeds, 8), feeds[8].bytes, feeds[8].map, feeds[8].pins);
    lemma_a_value_is_taken(feeds, 9);
    lemma_a_field_is_taken(spec_after_first(feeds, 9), feeds[9].bytes, feeds[9].map, feeds[9].pins);
    lemma_values_are_fed_as_needed(feeds);
}

/// SX-7. Target fidelity. When `Connect` is returned, the connect request
/// the handshake consumed is the encoding of exactly the host and port
/// granted: the host is the `DST.ADDR` bytes unchanged, of one of the three
/// accepted address types, and the port is the big-endian value of
/// `DST.PORT`.
pub proof fn lemma_sx7_target_is_the_bytes_received(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
    ensures
        spec_feed(m, bytes, map, pins).step matches StepModel::Connect(grant) ==> {
            &&& spec_valid_host(grant.host)
            &&& grant.host == spec_target_host(m, bytes)
            &&& grant.port == spec_target_port(m, bytes)
            &&& spec_feed(m, bytes, map, pins).next.request == spec_request_bytes(
                grant.host,
                grant.port,
            )
        },
{
}

/// SX-7. The port is the big-endian value of its two bytes, and the two
/// bytes are its high and low halves.
pub proof fn lemma_sx7_port_is_big_endian(high: u8, low: u8)
    ensures
        spec_port(high, low) as int == high as int * 256 + low as int,
        (spec_port(high, low) / 256) as u8 == high,
        (spec_port(high, low) % 256) as u8 == low,
{
}

/// SX-7. A connect request for a host and port holds them as RFC 1928 lays
/// them out: `05 01 00`, the address type, the `DST.ADDR` bytes (a domain
/// name after its length octet) and the port in network order. So the host
/// and port granted are the bytes received, and the request is 8 to 262
/// bytes.
pub proof fn lemma_sx7_request_bytes_carry_the_target(host: HostModel, port: u16)
    requires
        spec_valid_host(host),
    ensures
        ({
            let request = spec_request_bytes(host, port);
            let end = request.len() as int;
            &&& 8 <= end <= 262
            &&& request[0] == VERSION
            &&& request[1] == CMD_CONNECT
            &&& request[2] == 0
            &&& request[3] == host.atyp
            &&& request.subrange(4, end - 2) == spec_wire_addr(host)
            &&& port as int == request[end - 2] as int * 256 + request[end - 1] as int
            &&& host.atyp == ATYP_DOMAIN ==> request[4] as int == host.addr.len()
                && request.subrange(5, end - 2) == host.addr
            &&& host.atyp != ATYP_DOMAIN ==> request.subrange(4, end - 2) == host.addr
        }),
{
}

/// SX-8. Termination. A `feed` either ends the handshake, with `Connect` or
/// `Close`, or lowers its rank; the rank starts at 10 and is 0 only once the
/// handshake has ended.
pub proof fn lemma_sx8_feed_ends_or_descends(m: Model, bytes: Seq<u8>, map: Registered, pins: Pins)
    ensures
        ({
            let out = spec_feed(m, bytes, map, pins);
            if out.step is Connect || out.step is Close {
                out.next.phase is Done
            } else {
                spec_rank(out.next.phase) < spec_rank(m.phase) && !(out.next.phase is Done)
            }
        }),
        spec_rank(m.phase) <= 10,
        spec_rank(m.phase) == 0 <==> m.phase is Done,
{
}

/// SX-8. A handshake ends within as many feeds as its rank, whatever it is
/// fed.
pub proof fn lemma_sx8_a_handshake_ends_within_its_rank(m: Model, feeds: Seq<Fed>)
    requires
        feeds.len() >= 1,
        feeds.len() >= spec_rank(m.phase),
    ensures
        spec_ends_within(m, feeds),
    decreases feeds.len(),
{
    let out = spec_feed(m, feeds[0].bytes, feeds[0].map, feeds[0].pins);
    if !(out.step is Connect || out.step is Close) {
        lemma_sx8_a_handshake_ends_within_its_rank(out.next, feeds.drop_first());
    }
}

/// SX-8. Totality and termination. Every handshake ends in `Connect` or
/// `Close` within ten feeds, whatever slices it is fed and whatever the map
/// holds at each.
pub proof fn lemma_sx8_every_handshake_ends_within_ten_feeds(feeds: Seq<Fed>)
    requires
        feeds.len() >= 10,
    ensures
        spec_ends_within(spec_start(), feeds),
{
    lemma_sx8_a_handshake_ends_within_its_rank(spec_start(), feeds);
}

/// SX-9 (proposed). The destination pin, at one `feed`. `Connect` is
/// returned only for a slot that is not pinned to another host; it pins a
/// per-destination slot to the host granted and changes no other pin. A step
/// other than `Connect` changes no pin, and no step removes or changes a pin
/// that was there.
pub proof fn lemma_sx9_connect_respects_and_sets_the_pin(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    ensures
        ({
            let out = spec_feed(m, bytes, map, pins);
            &&& out.step matches StepModel::Connect(grant) ==> {
                &&& !spec_pinned_elsewhere(pins, grant.slot, grant.host)
                &&& out.pins == spec_pins_after(pins, grant.slot, grant.host)
                &&& grant.slot.kind is PerDestination ==> out.pins.contains_key(grant.slot.id)
                    && out.pins[grant.slot.id] == grant.host
                &&& !(grant.slot.kind is PerDestination) ==> out.pins == pins
            }
            &&& !(out.step is Connect) ==> out.pins == pins
            &&& spec_pins_kept(pins, out.pins)
        }),
{
}

/// SX-9 (proposed). A request is refused with reply code `X'02'` exactly
/// when it ends a connect request whose credentials are registered to a
/// per-destination slot that is pinned to another host. No other slot, and
/// no other request, is ever refused by the pin.
pub proof fn lemma_sx9_refused_exactly_when_pinned_elsewhere(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    requires
        spec_inv(m),
    ensures
        spec_feed(m, bytes, map, pins).step == StepModel::Close(spec_reply(REP_NOT_ALLOWED)) <==> {
            &&& m.phase is AddrV4 || m.phase is AddrV6 || m.phase is Port
            &&& bytes.len() == spec_need(m.phase)
            &&& map.contains_key((m.username, m.password))
            &&& spec_pinned_elsewhere(
                pins,
                map[(m.username, m.password)],
                spec_target_host(m, bytes),
            )
        },
{
}

/// SX-9 (proposed). A slot that is pinned connects only to its pinned host.
pub proof fn lemma_sx9_a_pinned_slot_connects_only_to_its_host(
    m: Model,
    bytes: Seq<u8>,
    map: Registered,
    pins: Pins,
)
    ensures
        spec_feed(m, bytes, map, pins).step matches StepModel::Connect(grant) ==> (
        grant.slot.kind is PerDestination && pins.contains_key(grant.slot.id) ==> grant.host
            == pins[grant.slot.id]),
{
}

/// SX-9 (proposed). Any run of feeds, of any handshakes, against one map
/// keeps every pin: a pin that was set is still there and still names the
/// same host afterwards.
pub proof fn lemma_sx9_feeds_keep_every_pin(map: Registered, pins: Pins, run: Seq<(Model, Seq<u8>)>)
    ensures
        spec_pins_kept(pins, spec_pins_after_run(map, pins, run)),
    decreases run.len(),
{
    if run.len() > 0 {
        lemma_sx9_feeds_keep_every_pin(map, pins, run.drop_last());
    }
}

/// SX-9 (proposed). Two `Connect`s on one per-destination slot name the same
/// host, as long as the slot's own pin is still there at the second: the
/// first pins the slot, and the second is granted only for the pinned host.
/// Feeds keep every pin ([`lemma_sx9_feeds_keep_every_pin`]), and so do
/// [`CredentialMap::insert`] and the removal of any other slot; only removing
/// the slot itself clears its pin.
pub proof fn lemma_sx9_two_connects_on_a_slot_name_one_host(
    first: Model,
    first_bytes: Seq<u8>,
    first_map: Registered,
    first_pins: Pins,
    second: Model,
    second_bytes: Seq<u8>,
    second_map: Registered,
    second_pins: Pins,
)
    requires
        ({
            let one = spec_feed(first, first_bytes, first_map, first_pins);
            let two = spec_feed(second, second_bytes, second_map, second_pins);
            &&& one.step is Connect
            &&& two.step is Connect
            &&& one.step->Connect_0.slot.kind is PerDestination
            &&& two.step->Connect_0.slot.kind is PerDestination
            &&& one.step->Connect_0.slot.id
                == two.step->Connect_0.slot.id
            // The slot's pin was neither cleared nor changed in between.
            &&& second_pins.contains_key(one.step->Connect_0.slot.id)
            &&& second_pins[one.step->Connect_0.slot.id] == one.pins[one.step->Connect_0.slot.id]
        }),
    ensures
        spec_feed(first, first_bytes, first_map, first_pins).step->Connect_0.host == spec_feed(
            second,
            second_bytes,
            second_map,
            second_pins,
        ).step->Connect_0.host,
{
    lemma_sx9_connect_respects_and_sets_the_pin(first, first_bytes, first_map, first_pins);
    lemma_sx9_a_pinned_slot_connects_only_to_its_host(
        second,
        second_bytes,
        second_map,
        second_pins,
    );
}

/// SX-3, SX-7, SX-9. What a token records: the credentials it was issued for
/// were registered to its slot at that `feed`, its host is of the accepted
/// subset, and its slot was not pinned to another host.
pub proof fn lemma_sx3_a_token_was_issued_for_a_registered_credential(tracked token: &Authorized)
    ensures
        token.issue().map.contains_key((token.issue().username, token.issue().password)),
        token.issue().map[(token.issue().username, token.issue().password)] == token@.slot,
        spec_valid_host(token@.host),
        !spec_pinned_elsewhere(token.issue().pins, token@.slot, token@.host),
{
    use_type_invariant(token);
}

/// SX-2. Every handshake satisfies the invariant the properties are stated
/// under.
pub proof fn lemma_sx2_every_handshake_satisfies_the_invariant(tracked handshake: &Handshake)
    ensures
        spec_inv(handshake@),
{
    use_type_invariant(handshake);
}

} // verus!
