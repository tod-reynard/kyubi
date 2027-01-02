// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which server of a VPN an account leaves by (D1390), and where the lists of
//! those servers come from (D1391).
//!
//! Component 234 of [verification.md](../../../docs/verification.md),
//! properties VX-1 to VX-10.
//!
//! - [`belongs`] and [`gateway`]: which addresses a list may hold, and the
//!   proxy of the server the computer is connected to;
//! - [`draw`] and [`still_free`]: the exit an account gets;
//! - [`changes_itself`]: whether it gets another without a press;
//! - [`fetch_route`]: whether a list is fetched, and by which proxy;
//! - [`take_list`]: whether what came, or a file, takes the place of a list.
//!
//! An exit is drawn among entries of the shell's list and answered as an index
//! into it. The shell gives every other account of every profile, paused ones
//! included, and never the account itself as another.
use crate::egress::EgressPermit;
#[cfg(verus_only)]
use crate::egress::{Destination, NetworkPolicy, PermitFacts, Route, Transport};
use vstd::prelude::*;

verus! {

/// VX-10. The most bytes of an answer or a file with a list: 4 MiB. The shell
/// reads no more than one byte past it.
pub const LIST_BYTES: u64 = 4_194_304;

/// VX-10. The most entries of a list, usable or not.
pub const LIST_ENTRIES: u64 = 20_000;

/// Where a list of exits is from (D1391).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExitList {
    /// Mullvad.
    Mullvad,
    /// IVPN.
    Ivpn,
    /// A file of the user's own.
    Own,
}

/// Where a SOCKS5 proxy listens.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Endpoint {
    /// Its IPv4 address, the first octet in the highest bits.
    pub addr: u32,
    /// Its port.
    pub port: u16,
}

/// A country by its two letters, in capitals.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Country {
    first: u8,
    second: u8,
}

/// One entry of a list.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Exit {
    /// Where its proxy listens.
    pub at: Endpoint,
    /// Its country, where the list says one.
    pub country: Option<Country>,
    /// Whether the list says that it is up. A list that says nothing of it
    /// counts as saying so.
    pub up: bool,
}

/// An exit that another account has, or had.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Other {
    /// Where its proxy listens.
    pub at: Endpoint,
    /// Its country, where it is known.
    pub country: Option<Country>,
    /// Whether the account has it now. Otherwise it had it before.
    pub now: bool,
}

/// What the account's settings ask of an exit.
#[derive(Clone, PartialEq, Eq)]
pub enum Rules {
    /// As they were read.
    Read {
        /// Only these countries, or any where it is empty.
        only: Vec<Country>,
        /// None of these countries.
        never: Vec<Country>,
        /// Whether a country without another account's exit is preferred.
        different: bool,
    },
    /// One of them could not be read.
    Unread,
}

/// The value of `network.vpn_exits.change`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ExitChange {
    /// Only when the user asks for it.
    ByHand,
    /// Also each time the account's profile is activated.
    WhenConnecting,
    /// The setting could not be read.
    Unread,
}

/// When [`changes_itself`] is asked.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    /// The account's profile is being activated, and no account of it connects
    /// yet. Whether this one will then, or rests, is no matter.
    Activated,
    /// Anything else: the account connects, starts again or was moved.
    Otherwise,
}

/// The value of `network.vpn_exits.fetch_lists`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FetchLists {
    /// Never.
    Never,
    /// When the user asks for it.
    WhenAsked,
    /// The setting could not be read.
    Unread,
}

/// What becomes of a list that was fetched or loaded.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Intake {
    /// It is refused: it is too large. The old list stays.
    TooLarge,
    /// It has no usable entry. The old list stays.
    NothingUsable,
    /// It takes the old list's place, with its usable entries.
    Taken,
}

/// The address written `a.b.c.d`.
pub open spec fn spec_ip(a: int, b: int, c: int, d: int) -> int {
    a * 0x100_0000 + b * 0x1_0000 + c * 0x100 + d
}

/// VX-1. Whether a list may hold `at`, by the first and the last address of
/// each range.
pub closed spec fn spec_belongs(list: ExitList, at: Endpoint) -> bool {
    match list {
        ExitList::Mullvad => at.port == 1080 && spec_ip(10, 124, 0, 0) <= at.addr <= spec_ip(
            10,
            124,
            255,
            255,
        ),
        ExitList::Ivpn => at.port == 1080 && spec_ip(10, 1, 0, 0) <= at.addr <= spec_ip(
            10,
            1,
            255,
            255,
        ) && at.addr != spec_ip(10, 1, 0, 1),
        ExitList::Own => at.port != 0 && {
            ||| spec_ip(10, 0, 0, 0) <= at.addr <= spec_ip(10, 255, 255, 255)
            ||| spec_ip(172, 16, 0, 0) <= at.addr <= spec_ip(172, 31, 255, 255)
            ||| spec_ip(192, 168, 0, 0) <= at.addr <= spec_ip(192, 168, 255, 255)
            ||| spec_ip(100, 64, 0, 0) <= at.addr <= spec_ip(100, 127, 255, 255)
            ||| spec_ip(127, 0, 0, 0) <= at.addr <= spec_ip(127, 255, 255, 255)
        },
    }
}

/// VX-2. The address of the proxy of the server the computer is connected to,
/// or nothing for a list of the user's own. Its port is 1080.
pub closed spec fn spec_gateway_addr(list: ExitList) -> Option<int> {
    match list {
        ExitList::Mullvad => Some(spec_ip(10, 64, 0, 1)),
        ExitList::Ivpn => Some(spec_ip(10, 1, 0, 1)),
        ExitList::Own => None,
    }
}

/// VX-8. Whether a permit is one for a third party by a proxy.
pub closed spec fn spec_by_proxy(facts: PermitFacts) -> bool {
    &&& facts.policy is Proxy
    &&& facts.dest is ThirdParty
    &&& facts.route is UserProxy
    &&& facts.transport is Tcp
}

/// An ASCII letter as a capital, and nothing for any other byte.
pub open spec fn spec_capital(letter: u8) -> Option<u8> {
    if 65 <= letter <= 90 {
        Some(letter)
    } else if 97 <= letter <= 122 {
        Some((letter - 32) as u8)
    } else {
        None
    }
}

/// VX-4. Whether another account has `at` now.
pub closed spec fn spec_taken(others: Seq<Other>, at: Endpoint) -> bool {
    exists|k: int| 0 <= k < others.len() && (#[trigger] others[k]).now && others[k].at == at
}

/// VX-5. Whether another account had `at` before.
pub closed spec fn spec_had(others: Seq<Other>, at: Endpoint) -> bool {
    exists|k: int| 0 <= k < others.len() && !(#[trigger] others[k]).now && others[k].at == at
}

/// VX-5. Whether `country` is known, and no other account has its exit there
/// now.
pub closed spec fn spec_apart(others: Seq<Other>, country: Option<Country>) -> bool {
    &&& country is Some
    &&& forall|k: int|
        0 <= k < others.len() && (#[trigger] others[k]).now ==> others[k].country != country
}

/// VX-3. Whether the rules allow an exit in `country`.
pub closed spec fn spec_allows(rules: Rules, country: Option<Country>) -> bool {
    match (rules, country) {
        (Rules::Unread, _) => false,
        (Rules::Read { only, never, .. }, Some(known)) => {
            &&& only@.len() == 0 || only@.contains(known)
            &&& !never@.contains(known)
        },
        (Rules::Read { only, never, .. }, None) => only@.len() == 0 && never@.len() == 0,
    }
}

/// What [`draw`] is asked, without the seed.
pub ghost struct Ask {
    /// Where the list is from.
    pub list: ExitList,
    /// The list.
    pub entries: Seq<Exit>,
    /// The exit the account has.
    pub own: Option<Endpoint>,
    /// What other accounts have and had.
    pub others: Seq<Other>,
    /// The settings.
    pub rules: Rules,
}

impl Ask {
    /// VX-3. Whether the entry `i` may be drawn at all.
    pub closed spec fn fits(self, i: int) -> bool {
        &&& 0 <= i < self.entries.len()
        &&& self.entries[i].up
        &&& spec_belongs(self.list, self.entries[i].at)
        &&& spec_allows(self.rules, self.entries[i].country)
        &&& self.own != Some(self.entries[i].at)
        &&& !spec_taken(self.others, self.entries[i].at)
    }

    /// VX-5. What speaks against the entry `i`: 2 that another account had it,
    /// and 1 that its country is not apart, where that is preferred.
    pub closed spec fn cost(self, i: int) -> int {
        (if spec_had(self.others, self.entries[i].at) {
            2int
        } else {
            0
        }) + (if self.rules matches Rules::Read { different: true, .. } && !spec_apart(
            self.others,
            self.entries[i].country,
        ) {
            1int
        } else {
            0
        })
    }

    /// VX-5. Whether the entry `i` is among those that are drawn from: it fits,
    /// and none that fits costs less.
    pub closed spec fn best(self, i: int) -> bool {
        &&& self.fits(i)
        &&& forall|j: int| #[trigger] self.fits(j) ==> self.cost(i) <= self.cost(j)
    }

    /// VX-6. How many of the best stand before the entry `n`.
    pub closed spec fn best_before(self, n: int) -> int
        decreases n,
    {
        if n <= 0 {
            0
        } else {
            self.best_before(n - 1) + (if self.best(n - 1) {
                1int
            } else {
                0
            })
        }
    }

    /// VX-3 to VX-6. Whether `drawn` is the answer for `seed`.
    pub closed spec fn answer(self, seed: u64, drawn: Option<int>) -> bool {
        match drawn {
            Some(i) => {
                &&& self.best(i)
                &&& self.best_before(i) == seed as int % self.best_before(self.entries.len() as int)
            },
            None => forall|i: int| !#[trigger] self.fits(i),
        }
    }
}

impl Country {
    /// Its two letters, in capitals.
    pub closed spec fn letters(self) -> (u8, u8) {
        (self.first, self.second)
    }

    /// VX-3. The country of two letters, large or small, or nothing where one
    /// of them is no ASCII letter.
    pub fn new(first: u8, second: u8) -> (country: Option<Country>)
        ensures
            country is Some <==> spec_capital(first) is Some && spec_capital(second) is Some,
            country matches Some(known) ==> {
                &&& Some(known.letters().0) == spec_capital(first)
                &&& Some(known.letters().1) == spec_capital(second)
            },
            // `se` and `SE` are one country, and `1E` is none.
            first == 0x73 && second == 0x65 || first == 0x53 && second == 0x45 ==> {
                country matches Some(known) && known.letters() == (0x53u8, 0x45u8)
            },
            first == 0x31 ==> country is None,
    {
        // The stub of the frozen spec.
        let _ = (first, second);
        None
    }
}

/// VX-1. Whether an entry of `list` may have its proxy at `at`. The shell drops
/// every other entry before it keeps a list.
pub fn belongs(list: ExitList, at: Endpoint) -> (belongs: bool)
    ensures
        belongs == spec_belongs(list, at),
{
    // The stub of the frozen spec.
    let _ = (list, at);
    false
}

/// VX-2. The proxy of the server the computer is connected to, which answers
/// inside the VPN alone: the one a provider's list is fetched by. It is no
/// exit of that list.
pub fn gateway(list: ExitList) -> (gateway: Option<Endpoint>)
    ensures
        gateway is Some <==> spec_gateway_addr(list) is Some,
        gateway matches Some(at) ==> at.port == 1080 && Some(at.addr as int) == spec_gateway_addr(
            list,
        ),
        gateway is None <==> list is Own,
        gateway matches Some(at) ==> !spec_belongs(list, at),
{
    // The stub of the frozen spec.
    let _ = list;
    None
}

/// VX-3 to VX-6. The index of the exit that an account gets, or nothing exactly
/// when no entry fits.
///
/// `own` is the exit the account has, `others` what every other account of
/// every profile has and had, and `seed` fresh from the operating system's
/// random source.
pub fn draw(
    list: ExitList,
    entries: &[Exit],
    own: Option<Endpoint>,
    others: &[Other],
    rules: &Rules,
    seed: u64,
) -> (drawn: Option<usize>)
    ensures
        (Ask { list, entries: entries@, own, others: others@, rules: *rules }).answer(
            seed,
            match drawn {
                Some(i) => Some(i as int),
                None => None,
            },
        ),
        // VX-3: an entry of the list that is up, in a country that is allowed.
        drawn matches Some(i) ==> i < entries@.len() && entries@[i as int].up,
        drawn is Some ==> rules is Read,
        match (drawn, *rules) {
            (Some(i), Rules::Read { only, never, .. }) => {
                let country = entries@[i as int].country;
                &&& country is None ==> only@.len() == 0 && never@.len() == 0
                &&& only@.len() > 0 ==> exists|k: int|
                    0 <= k < only@.len() && country == Some(#[trigger] only@[k])
                &&& forall|k: int| 0 <= k < never@.len() ==> country != Some(#[trigger] never@[k])
            },
            _ => true,
        },
        // VX-4: never the one it has, nor one that another account has.
        drawn matches Some(i) ==> own != Some(entries@[i as int].at),
        drawn matches Some(i) ==> forall|k: int|
            0 <= k < others@.len() && (#[trigger] others@[k]).now ==> others@[k].at
                != entries@[i as int].at,
{
    // The stub of the frozen spec.
    let _ = (list, entries, own, others, rules, seed);
    None
}

/// VX-4. Whether no other account has `at`. The shell asks again, with what the
/// registry then holds, right before it writes the exit there.
pub fn still_free(at: Endpoint, others: &[Other]) -> (free: bool)
    ensures
        free == !spec_taken(others@, at),
        free <==> forall|k: int|
            0 <= k < others@.len() && (#[trigger] others@[k]).now ==> others@[k].at.addr != at.addr
                || others@[k].at.port != at.port,
{
    // The stub of the frozen spec.
    let _ = (at, others);
    false
}

/// VX-7. Whether an account gets another exit without a press for it.
/// `from_list` says that the exit it has was drawn from a list, not typed.
pub fn changes_itself(setting: ExitChange, from_list: bool, moment: Moment) -> (changes: bool)
    ensures
        changes <==> setting is WhenConnecting && from_list && moment is Activated,
        // Case by case.
        setting is ByHand || setting is Unread ==> !changes,
        !from_list ==> !changes,
        moment is Otherwise ==> !changes,
{
    // The stub of the frozen spec.
    let _ = (setting, from_list, moment);
    false
}

/// VX-8. The proxy by which `list` is fetched now, or nothing where it is not
/// fetched. `pressed` says that the user pressed the button for this list, and
/// `permit` is the one the request then goes out under. There is no other way
/// to a list than this proxy.
pub fn fetch_route(
    setting: FetchLists,
    pressed: bool,
    list: ExitList,
    permit: &EgressPermit,
) -> (route: Option<Endpoint>)
    ensures
        route is Some <==> {
            &&& setting is WhenAsked
            &&& pressed
            &&& spec_gateway_addr(list) is Some
            &&& spec_by_proxy(permit@)
        },
        route matches Some(at) ==> at.port == 1080 && Some(at.addr as int) == spec_gateway_addr(
            list,
        ),
        // Case by case, with 10.64.0.1 and 10.1.0.1 as numbers.
        setting is Never || setting is Unread ==> route is None,
        !pressed ==> route is None,
        list is Own ==> route is None,
        permit@.policy != NetworkPolicy::Proxy ==> route is None,
        permit@.dest != Destination::ThirdParty ==> route is None,
        permit@.route != Route::UserProxy ==> route is None,
        permit@.transport != Transport::Tcp ==> route is None,
        route is Some && list is Mullvad ==> route == Some(
            Endpoint { addr: 171_966_465, port: 1080 },
        ),
        route is Some && list is Ivpn ==> route == Some(Endpoint { addr: 167_837_697, port: 1080 }),
{
    // The stub of the frozen spec.
    let _ = (setting, pressed, list, permit);
    None
}

/// VX-10. What becomes of a list that was fetched or loaded from a file, by the
/// `bytes` that were read of it, all its `entries` and the `usable` ones among
/// them: those with an address that [`belongs`] allows.
pub fn take_list(bytes: u64, entries: u64, usable: u64) -> (intake: Intake)
    ensures
        intake is TooLarge <==> bytes > LIST_BYTES || entries > LIST_ENTRIES,
        intake is NothingUsable <==> bytes <= LIST_BYTES && entries <= LIST_ENTRIES && usable == 0,
        intake is Taken <==> bytes <= LIST_BYTES && entries <= LIST_ENTRIES && usable > 0,
        // At the limits, in values.
        bytes == 4 * 1024 * 1024 && entries == 20_000 && usable == 1 ==> intake is Taken,
        bytes == 4 * 1024 * 1024 + 1 ==> intake is TooLarge,
        entries == 20_001 ==> intake is TooLarge,
        bytes == 0 && entries == 0 && usable == 0 ==> intake is NothingUsable,
{
    // The stub of the frozen spec.
    let _ = (bytes, entries, usable);
    Intake::TooLarge
}

/// VX-1 in octets: what each list may hold, for every address `a.b.c.d`.
pub proof fn lemma_vx1_in_octets(at: Endpoint, a: int, b: int, c: int, d: int)
    requires
        0 <= a <= 255,
        0 <= b <= 255,
        0 <= c <= 255,
        0 <= d <= 255,
        at.addr == spec_ip(a, b, c, d),
    ensures
        spec_belongs(ExitList::Mullvad, at) <==> at.port == 1080 && a == 10 && b == 124,
        spec_belongs(ExitList::Ivpn, at) <==> at.port == 1080 && a == 10 && b == 1 && !(c == 0 && d
            == 1),
        spec_belongs(ExitList::Own, at) <==> at.port > 0 && {
            ||| a == 10 || a == 127
            ||| a == 172 && b / 16 == 1
            ||| a == 192 && b == 168
            ||| a == 100 && b / 64 == 1
        },
{
}

/// VX-2 in values: 10.64.0.1 and 10.1.0.1 as numbers.
pub proof fn lemma_vx2_in_values()
    ensures
        spec_gateway_addr(ExitList::Mullvad) == Some(171_966_465int),
        spec_gateway_addr(ExitList::Ivpn) == Some(167_837_697int),
        spec_gateway_addr(ExitList::Own) == None::<int>,
{
}

/// An entry of Mullvad's list at 10.124.0.`last` that is up.
spec fn spec_example(last: u32, country: Option<Country>) -> Exit {
    Exit { at: Endpoint { addr: (175_898_624 + last) as u32, port: 1080 }, country, up: true }
}

/// What another account has or had at 10.124.0.`last`.
spec fn spec_example_other(last: u32, country: Option<Country>, now: bool) -> Other {
    Other { at: Endpoint { addr: (175_898_624 + last) as u32, port: 1080 }, country, now }
}

/// The countries of the examples.
spec fn spec_se() -> Option<Country> {
    Some(Country { first: 0x53, second: 0x45 })
}

/// The countries of the examples.
spec fn spec_ch() -> Option<Country> {
    Some(Country { first: 0x43, second: 0x48 })
}

/// VX-3 in values: what keeps the exit 10.124.0.1 in Sweden from being drawn,
/// and what does not. `none`, `sweden` and `swiss` are lists of no country and
/// of one.
proof fn lemma_vx3_in_values(none: Vec<Country>, sweden: Vec<Country>, swiss: Vec<Country>)
    requires
        none@ == Seq::<Country>::empty(),
        sweden@ == seq![spec_se()->Some_0],
        swiss@ == seq![spec_ch()->Some_0],
    ensures
        ({
            let any = Rules::Read { only: none, never: none, different: true };
            let only_sweden = Rules::Read { only: sweden, never: none, different: true };
            let only_swiss = Rules::Read { only: swiss, never: none, different: true };
            let never_sweden = Rules::Read { only: none, never: sweden, different: true };
            let never_swiss = Rules::Read { only: none, never: swiss, different: true };
            let both = Rules::Read { only: sweden, never: sweden, different: true };
            let exit = spec_example(1, spec_se());
            let nowhere = spec_example(1, None);
            let ask = Ask {
                list: ExitList::Mullvad,
                entries: seq![exit],
                own: None,
                others: Seq::empty(),
                rules: any,
            };
            &&& ask.fits(0)
            &&& !ask.fits(1)
            &&& !(Ask { entries: seq![Exit { up: false, ..exit }], ..ask }).fits(0)
            &&& !(Ask { list: ExitList::Ivpn, ..ask }).fits(0)
            &&& (Ask { rules: only_sweden, ..ask }).fits(0)
            &&& !(Ask { rules: only_swiss, ..ask }).fits(0)
            &&& !(Ask { rules: never_sweden, ..ask }).fits(0)
            &&& (Ask { rules: never_swiss, ..ask }).fits(0)
            &&& !(Ask { rules: both, ..ask }).fits(0)
            &&& !(Ask { rules: Rules::Unread, ..ask }).fits(0)
            &&& (Ask { entries: seq![nowhere], ..ask }).fits(0)
            &&& !(Ask { entries: seq![nowhere], rules: only_sweden, ..ask }).fits(0)
            &&& !(Ask { entries: seq![nowhere], rules: never_swiss, ..ask }).fits(0)
            &&& !(Ask { own: Some(exit.at), ..ask }).fits(0)
            &&& !(Ask { others: seq![spec_example_other(1, None, true)], ..ask }).fits(0)
            &&& (Ask { others: seq![spec_example_other(1, None, false)], ..ask }).fits(0)
        }),
{
}

/// VX-4 between two accounts: what one got, no other gets while the one has
/// it, whatever lists and settings they have, and from whichever entry with
/// that endpoint.
pub proof fn lemma_vx4_two_accounts(one: Ask, other: Ask, seeds: (u64, u64), i: int, j: int, k: int)
    requires
        one.answer(seeds.0, Some(i)),
        other.answer(seeds.1, Some(j)),
        0 <= k < other.others.len(),
        other.others[k].now,
        other.others[k].at == one.entries[i].at,
    ensures
        other.entries[j].at.addr != one.entries[i].at.addr || other.entries[j].at.port
            != one.entries[i].at.port,
{
}

/// VX-5 in other words, without a number: where an entry that another account
/// had is drawn from, every entry that fits is one; and among those alike in
/// this, one whose country is not apart is drawn from only where none is.
pub proof fn lemma_vx5_in_other_words(ask: Ask, i: int, j: int)
    requires
        ask.best(i),
        ask.fits(j),
    ensures
        spec_had(ask.others, ask.entries[i].at) ==> spec_had(ask.others, ask.entries[j].at),
        (ask.rules matches Rules::Read { different: true, .. } && spec_had(
            ask.others,
            ask.entries[i].at,
        ) == spec_had(ask.others, ask.entries[j].at) && !spec_apart(
            ask.others,
            ask.entries[i].country,
        )) ==> !spec_apart(ask.others, ask.entries[j].country),
{
}

/// VX-5 in values. Another account has an exit in Sweden and had 10.124.0.1 in
/// Switzerland. Of that one, a new one in Sweden, one of no known country and
/// a new one in Switzerland, the last is drawn from; without it the two before
/// it, which are alike; and without those the first. With the preference off
/// the last three are alike.
proof fn lemma_vx5_in_values(none: Vec<Country>)
    requires
        none@ == Seq::<Country>::empty(),
    ensures
        ({
            let apart = Rules::Read { only: none, never: none, different: true };
            let alike = Rules::Read { only: none, never: none, different: false };
            let (had, sweden, nowhere, swiss) = (
                spec_example(1, spec_ch()),
                spec_example(2, spec_se()),
                spec_example(3, None),
                spec_example(4, spec_ch()),
            );
            let ask = Ask {
                list: ExitList::Mullvad,
                entries: seq![had, sweden, nowhere, swiss],
                own: None,
                others: seq![
                    spec_example_other(9, spec_se(), true),
                    spec_example_other(1, spec_ch(), false),
                ],
                rules: apart,
            };
            let fewer = Ask { entries: seq![had, sweden, nowhere], ..ask };
            let last = Ask { entries: seq![had], ..ask };
            let off = Ask { rules: alike, ..ask };
            &&& !ask.best(0) && !ask.best(1) && !ask.best(2) && ask.best(3)
            &&& !fewer.best(0) && fewer.best(1) && fewer.best(2)
            &&& last.best(0)
            &&& !off.best(0) && off.best(1) && off.best(2) && off.best(3)
        }),
{
}

/// VX-6. Each of the best can be drawn: the answer is its own for as many of
/// the seeds as for any other, one in each `n` that follow each other, where
/// `n` is their number. And a seed has one answer.
pub proof fn lemma_vx6_each_can_be_drawn(ask: Ask, i: int, round: int)
    requires
        ask.best(i),
        round >= 0,
        (round + 1) * ask.best_before(ask.entries.len() as int) <= u64::MAX,
    ensures
        exists|seed: u64|
            {
                &&& round * ask.best_before(ask.entries.len() as int) <= seed < (round + 1)
                    * ask.best_before(ask.entries.len() as int)
                &&& #[trigger] ask.answer(seed, Some(i))
            },
        forall|seed: u64, other: Option<int>|
            ask.answer(seed, Some(i)) && #[trigger] ask.answer(seed, other) ==> other == Some(i),
{
}

/// VX-6 in values: of three entries alike, of which another account has the
/// middle one, the seeds 0 to 3 give the first, the third, the first and the
/// third. Where that one stands a second time, it is not drawn there either.
proof fn lemma_vx6_in_values(none: Vec<Country>)
    requires
        none@ == Seq::<Country>::empty(),
    ensures
        ({
            let ask = Ask {
                list: ExitList::Mullvad,
                entries: seq![
                    spec_example(1, None),
                    spec_example(2, None),
                    spec_example(3, None),
                    spec_example(2, spec_se()),
                ],
                own: None,
                others: seq![spec_example_other(2, None, true)],
                rules: Rules::Read { only: none, never: none, different: false },
            };
            &&& ask.answer(0, Some(0))
            &&& ask.answer(1, Some(2))
            &&& ask.answer(2, Some(0))
            &&& ask.answer(3, Some(2))
            &&& !ask.answer(0, None)
        }),
{
}

} // verus!
