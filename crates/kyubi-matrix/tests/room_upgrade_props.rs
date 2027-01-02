// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The rules of upgrading a room (`kyubi_core::room_upgrade`, UP-1 to UP-12,
//! D1266) in values, and against references written from D1266 and the prose
//! of verification.md §244: the order of the versions by the standard
//! library's sort and its parser for numbers, the question as a table of its
//! sentences, and a space that is stopped after any request.

use kyubi_core::membership::JoinRule;
use kyubi_core::moderation::{Own, Power};
use kyubi_core::room_upgrade::{
    CreatorsOffer, Facts, Line, Other, PlaceStep, Question, Refusal, UpgradeStep, Version, Why,
    Wish, creators_offer, invite_at_first, line, offers, place_step, upgrade_step,
};
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use proptest::sample::{select, subsequence};

/// A finished version that the library knows.
fn version(text: &str, creators: bool) -> Version {
    Version {
        text: text.as_bytes().to_vec(),
        stable: true,
        known: true,
        creators,
    }
}

/// The names of what is offered, and of what is chosen.
fn offered_names(now: &str, default: &str, available: &[Version]) -> (Vec<String>, Option<String>) {
    let name = |at: usize| String::from_utf8_lossy(&available[at].text).into_owned();
    let offers = offers(now.as_bytes(), default.as_bytes(), available);
    (
        offers.places.iter().map(|&at| name(at)).collect(),
        offers.chosen.map(name),
    )
}

/// The account is number 1 and has level 100 in a room of version 11, which
/// asks for 100. With it are number 2, who has 100 too, and number 3.
fn facts<'a>(available: &'a [Version], people: &'a [Other]) -> Facts<'a> {
    Facts {
        me: 1,
        own: Own {
            joined: true,
            power: Power::Level(100),
        },
        needed: 100,
        replaced: false,
        version: b"11",
        unlimited: false,
        available,
        people,
        others: 2,
        join: JoinRule::Invite,
        encrypted: true,
    }
}

fn people() -> [Other; 2] {
    [
        Other {
            user: 2,
            joined: true,
            power: Power::Level(100),
        },
        Other {
            user: 3,
            joined: true,
            power: Power::Level(0),
        },
    ]
}

fn wish(version: &str, creators: &[u64]) -> Wish {
    Wish {
        version: version.as_bytes().to_vec(),
        creators: creators.to_vec(),
    }
}

#[test]
fn newer_versions_are_offered_from_the_newest_down() {
    let mut available: Vec<Version> = ["1", "10", "11", "12", "9", "x"]
        .map(|text| version(text, text == "12"))
        .into();
    let names = |list: &[&str]| -> Vec<String> { list.iter().map(ToString::to_string).collect() };
    assert_eq!(
        offered_names("9", "11", &available),
        (names(&["12", "11", "10", "x"]), Some("11".to_owned()))
    );
    assert_eq!(
        offered_names("11", "11", &available),
        (names(&["12", "x"]), Some("12".to_owned()))
    );
    // Without "12" only a name is left, and nothing is chosen.
    available[3].known = false;
    assert_eq!(offered_names("11", "11", &available), (names(&["x"]), None));
    assert_eq!(offered_names("12", "11", &[]), (Vec::new(), None));
}

#[test]
fn an_unfinished_version_is_last_and_never_chosen() {
    let mut available = vec![version("13", true), version("12", true)];
    available[0].stable = false;
    let (names, chosen) = offered_names("11", "13", &available);
    assert_eq!(names, ["12", "13"]);
    assert_eq!(chosen.as_deref(), Some("12"));
}

#[test]
fn a_long_number_is_compared_and_a_longer_one_is_a_name() {
    let most = "9".repeat(18);
    let more = "9".repeat(19);
    let mut available = vec![version(&most, false), version(&more, false)];
    assert_eq!(
        offered_names("12", "", &available).0,
        [most.clone(), more.clone()]
    );
    // Unfinished, only a number can be newer.
    for one in &mut available {
        one.stable = false;
    }
    assert_eq!(offered_names("12", "", &available).0, [most]);
}

#[test]
fn who_can_be_a_creator_of_the_new_room() {
    let people = people();
    let mut facts = facts(&[], &people);
    assert_eq!(
        creators_offer(&facts, true),
        CreatorsOffer {
            people: vec![2],
            on: false
        }
    );
    assert_eq!(creators_offer(&facts, false).people, Vec::<u64>::new());
    // Of a room that has creators, only these, and one who left too.
    let creators = [
        people[0],
        Other {
            user: 3,
            joined: false,
            power: Power::Creator,
        },
    ];
    facts.unlimited = true;
    facts.people = &creators;
    assert_eq!(
        creators_offer(&facts, true),
        CreatorsOffer {
            people: vec![3],
            on: true
        }
    );
}

#[test]
fn nothing_is_sent_without_a_yes_to_what_is_asked_now() {
    let available = [version("12", true)];
    let people = people();
    let mut facts = facts(&available, &people);
    let wish = wish("12", &[2, 2]);
    let UpgradeStep::Ask(mut shown) = upgrade_step(7, &facts, &wish, None) else {
        panic!("it does not ask");
    };
    assert_eq!(
        shown,
        Question {
            room: 7,
            account: 1,
            version: b"12".to_vec(),
            unstable: false,
            others: 2,
            shut: true,
            encrypted: true,
            unlimited: true,
            creators: vec![2],
        }
    );
    let UpgradeStep::Do(permit) = upgrade_step(7, &facts, &wish, Some(&shown)) else {
        panic!("it does not do what was agreed to");
    };
    assert_eq!(
        (permit.room(), permit.version(), permit.creators()),
        (7, b"12".as_slice(), [2].as_slice())
    );
    // One more person comes: no new question. The last one goes: a new one.
    facts.others = 3;
    assert!(matches!(
        upgrade_step(7, &facts, &wish, Some(&shown)),
        UpgradeStep::Do(_)
    ));
    facts.others = 0;
    assert!(matches!(
        upgrade_step(7, &facts, &wish, Some(&shown)),
        UpgradeStep::Ask(now) if now.others == 0 && !now.shut
    ));
    facts.others = 2;
    // A yes for another room, or to fewer creators.
    assert!(matches!(
        upgrade_step(8, &facts, &wish, Some(&shown)),
        UpgradeStep::Ask(now) if now.room == 8
    ));
    shown.creators.clear();
    assert!(matches!(
        upgrade_step(7, &facts, &wish, Some(&shown)),
        UpgradeStep::Ask(now) if now.creators == [2]
    ));
}

#[test]
fn why_a_wish_is_refused() {
    let available = [version("10", false), version("12", true)];
    let people = people();
    let why = |facts: &Facts<'_>, wish: &Wish| match upgrade_step(7, facts, wish, None) {
        UpgradeStep::Refuse(refusal) => Some(refusal),
        UpgradeStep::Ask(_) | UpgradeStep::Do(_) => None,
    };
    let mut facts = facts(&available, &people);
    assert_eq!(why(&facts, &wish("12", &[])), None);
    assert_eq!(
        why(&facts, &wish("12", &[2, 3, 4])),
        Some(Refusal::Creator(3))
    );
    for text in ["10", "11", "13", ""] {
        assert_eq!(why(&facts, &wish(text, &[])), Some(Refusal::Version));
    }
    facts.own.power = Power::Level(99);
    assert_eq!(why(&facts, &wish("12", &[])), Some(Refusal::Level(100)));
    facts.replaced = true;
    assert_eq!(why(&facts, &wish("12", &[])), Some(Refusal::Replaced));
    facts.own.joined = false;
    assert_eq!(why(&facts, &wish("12", &[])), Some(Refusal::NotInRoom));
}

#[test]
fn what_follows_an_upgrade() {
    assert!(invite_at_first(JoinRule::Restricted, 1));
    assert!(!invite_at_first(JoinRule::Public, 1));
    assert!(!invite_at_first(JoinRule::Invite, 0));
    assert_eq!(place_step(true, false, true), PlaceStep::Put);
    assert_eq!(place_step(true, true, true), PlaceStep::TakeOut);
    assert_eq!(place_step(false, true, true), PlaceStep::Done);
    assert_eq!(place_step(true, false, false), PlaceStep::Refuse);
    assert_eq!(place_step(false, false, false), PlaceStep::Done);
}

#[test]
fn what_manage_room_has_beside_the_version() {
    let own = |level| Own {
        joined: true,
        power: Power::Level(level),
    };
    assert_eq!(line(own(100), 100, false, false, Some(true)), Line::Upgrade);
    assert_eq!(
        line(own(100), 100, false, false, Some(false)),
        Line::Nothing(Why::Newest)
    );
    assert_eq!(
        line(own(50), 100, false, false, None),
        Line::Nothing(Why::Level(100))
    );
    assert_eq!(line(own(50), 100, true, true, None), Line::BringAlong);
    assert_eq!(
        line(own(50), 100, true, false, None),
        Line::Nothing(Why::NotInNewRoom)
    );
}

/// The number a name stands for: up to 18 digits that don't begin with 0.
fn number(name: &[u8]) -> Option<u64> {
    let text = std::str::from_utf8(name).ok()?;
    let digits = (1..=18).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
    (digits && !text.starts_with('0')).then(|| text.parse().ok())?
}

/// What is offered, in order, by its place, and the one chosen: written from
/// the prose of UP-1 to UP-3.
fn by_the_prose(now: &[u8], default: &[u8], all: &[Version]) -> (Vec<usize>, Option<usize>) {
    let first = |at: usize| all[..at].iter().all(|earlier| earlier.text != all[at].text);
    let newer = |version: &Version| match (number(now), number(&version.text)) {
        (Some(now), Some(new)) => new > now,
        _ => version.stable,
    };
    let mut places: Vec<usize> = (0..all.len())
        .filter(|at| first(*at) && all[*at].known && all[*at].text != now && newer(&all[*at]))
        .collect();
    places.sort_by_key(|at| {
        let version = &all[*at];
        match number(&version.text) {
            Some(number) if version.stable => (0, std::cmp::Reverse(number), 0),
            _ if version.stable => (1, std::cmp::Reverse(0), *at),
            _ => (2, std::cmp::Reverse(0), *at),
        }
    });
    let finished = || places.iter().copied().filter(|at| all[*at].stable);
    let chosen = finished()
        .find(|at| all[*at].text == default)
        .or_else(|| finished().find(|at| number(&all[*at].text).is_some()));
    (places, chosen)
}

const NAMES: [&str; 14] = [
    "1",
    "2",
    "9",
    "10",
    "11",
    "12",
    "13",
    "012",
    "1a",
    "",
    "org.new",
    "org.old",
    "999999999999999999",
    "9999999999999999999",
];

fn a_name() -> impl Strategy<Value = Vec<u8>> {
    select(&NAMES[..]).prop_map(|name| name.as_bytes().to_vec())
}

fn a_version() -> impl Strategy<Value = Version> {
    let facts = (
        a_name(),
        any::<bool>(),
        prop::bool::weighted(0.8),
        any::<bool>(),
    );
    facts.prop_map(|(text, stable, known, creators)| Version {
        text,
        stable,
        known,
        creators,
    })
}

const RULES: [JoinRule; 7] = [
    JoinRule::Public,
    JoinRule::Invite,
    JoinRule::Knock,
    JoinRule::Restricted,
    JoinRule::KnockRestricted,
    JoinRule::Private,
    JoinRule::Other,
];

/// Whether the rule to join lets anybody in by themselves.
fn open_to_all(rule: JoinRule) -> bool {
    match rule {
        JoinRule::Public => true,
        JoinRule::Invite
        | JoinRule::Knock
        | JoinRule::Restricted
        | JoinRule::KnockRestricted
        | JoinRule::Private
        | JoinRule::Other => false,
    }
}

/// The same versions once more: the core's own type is not `Clone`.
fn copies(versions: &[Version]) -> Vec<Version> {
    let copy = |version: &Version| Version {
        text: version.text.clone(),
        ..*version
    };
    versions.iter().map(copy).collect()
}

/// A room with up to five others, which owns what [`Facts`] borrows.
#[derive(Debug)]
struct Room {
    own: Own,
    replaced: bool,
    version: Vec<u8>,
    unlimited: bool,
    available: Vec<Version>,
    people: Vec<Other>,
    others: u64,
    join: JoinRule,
    encrypted: bool,
}

impl Clone for Room {
    fn clone(&self) -> Self {
        Self {
            version: self.version.clone(),
            available: copies(&self.available),
            people: self.people.clone(),
            ..*self
        }
    }
}

/// The level an upgrade takes in every [`Room`].
const NEEDED: i64 = 100;

impl Room {
    fn facts(&self) -> Facts<'_> {
        Facts {
            me: 1,
            own: self.own,
            needed: NEEDED,
            replaced: self.replaced,
            version: &self.version,
            unlimited: self.unlimited,
            available: &self.available,
            people: &self.people,
            others: self.others,
            join: self.join,
            encrypted: self.encrypted,
        }
    }

    /// What is asked about `wish`, where it is not refused.
    fn asked(&self, wish: &Wish) -> Option<Question> {
        match upgrade_step(7, &self.facts(), wish, None) {
            UpgradeStep::Ask(question) => Some(question),
            UpgradeStep::Refuse(_) => None,
            UpgradeStep::Do(_) => unreachable!("an upgrade nobody was asked about"),
        }
    }
}

fn a_power(creators: bool) -> impl Strategy<Value = Power> {
    let level = select(&[0_i64, 50, 99, 100, 150][..]).prop_map(Power::Level);
    let creator = u32::from(creators);
    prop_oneof![3 => level, creator => Just(Power::Creator)]
}

prop_compose! {
    fn a_room()(unlimited in any::<bool>())(
        unlimited in Just(unlimited),
        power in a_power(unlimited),
        joined in prop::bool::weighted(0.9),
        replaced in prop::bool::weighted(0.1),
        version in a_name(),
        available in vec(a_version(), 0..6),
        people in vec((1_u64..7, any::<bool>(), a_power(unlimited)), 0..6),
        others in 0_u64..4,
        join in select(&RULES[..]),
        encrypted in any::<bool>(),
    ) -> Room {
        let people = people.into_iter().map(|(user, joined, power)| Other { user, joined, power });
        Room {
            own: Own { joined, power },
            replaced,
            version,
            unlimited,
            available,
            people: people.collect(),
            others,
            join,
            encrypted,
        }
    }
}

/// Who can be a creator beside the account 1, by the prose of UP-4.
fn leaders(room: &Room, unlimited: bool) -> Vec<u64> {
    let may = |other: &Other| match other.power {
        Power::Creator => room.unlimited || other.joined,
        Power::Level(level) => !room.unlimited && other.joined && level >= NEEDED,
    };
    let mut users = Vec::new();
    for other in room
        .people
        .iter()
        .filter(|other| unlimited && other.user != 1 && may(other))
    {
        if !users.contains(&other.user) {
            users.push(other.user);
        }
    }
    users
}

/// A room and a wish for one of its versions, with some of those who can be
/// creators; most are not refused.
fn a_room_and_a_wish() -> impl Strategy<Value = (Room, Wish)> {
    a_room().prop_flat_map(|room| {
        let versions = copies(&room.available);
        let index = any::<prop::sample::Index>();
        (Just(room), index, option::weighted(0.1, 1_u64..7)).prop_flat_map(
            move |(room, at, odd)| {
                let version = versions.get(at.index(versions.len().max(1)));
                let (text, unlimited) =
                    version.map_or((Vec::new(), false), |v| (v.text.clone(), v.creators));
                let can = leaders(&room, unlimited);
                let count = can.len();
                (Just(room), subsequence(can, 0..=count)).prop_map(move |(room, mut creators)| {
                    creators.extend(odd);
                    let version = text.clone();
                    (room, Wish { version, creators })
                })
            },
        )
    })
}

proptest! {
    /// UP-1 to UP-3.
    #[test]
    fn the_versions_are_offered_as_the_prose_says(
        now in a_name(), default in a_name(), all in vec(a_version(), 0..9)
    ) {
        let given = offers(&now, &default, &all);
        prop_assert_eq!((given.places, given.chosen), by_the_prose(&now, &default, &all));
    }

    /// UP-4.
    #[test]
    fn creators_are_who_the_prose_says(room in a_room(), unlimited in any::<bool>()) {
        let offer = creators_offer(&room.facts(), unlimited);
        prop_assert_eq!(&offer.people, &leaders(&room, unlimited));
        prop_assert_eq!(offer.on && !offer.people.is_empty(),
            room.unlimited && unlimited && !offer.people.is_empty());
    }

    /// UP-5 to UP-7: the reason is the first of the list; each sentence of
    /// the question is there exactly when it is true; and a yes counts for
    /// that question alone.
    #[test]
    fn an_upgrade_is_asked_about_sentence_by_sentence((room, wish) in a_room_and_a_wish()) {
        let (places, _) = by_the_prose(&room.version, b"", &room.available);
        let chosen = places.iter().map(|at| &room.available[*at]).find(|v| v.text == wish.version);
        let reached = match room.own.power {
            Power::Creator => true,
            Power::Level(level) => level >= NEEDED,
        };
        let can = leaders(&room, chosen.is_some_and(|version| version.creators));
        let odd = wish.creators.iter().copied().find(|user| !can.contains(user));
        let why = if !room.own.joined {
            Some(Refusal::NotInRoom)
        } else if room.replaced {
            Some(Refusal::Replaced)
        } else if !reached {
            Some(Refusal::Level(NEEDED))
        } else if chosen.is_none() {
            Some(Refusal::Version)
        } else {
            odd.map(Refusal::Creator)
        };
        let facts = room.facts();
        let first = upgrade_step(7, &facts, &wish, None);
        let (UpgradeStep::Ask(asked), None, Some(chosen)) = (&first, why, chosen) else {
            let refused = match first {
                UpgradeStep::Refuse(refusal) => Some(refusal),
                UpgradeStep::Ask(_) | UpgradeStep::Do(_) => None,
            };
            prop_assert!(why.is_some());
            prop_assert_eq!(refused, why);
            return Ok(());
        };
        let mut creators = Vec::new();
        for user in &wish.creators {
            if !creators.contains(user) {
                creators.push(*user);
            }
        }
        prop_assert_eq!((asked.room, asked.account), (7, 1));
        prop_assert_eq!(&asked.version, &wish.version);
        prop_assert_eq!(asked.unstable, !chosen.stable);
        prop_assert_eq!(asked.others, room.others);
        prop_assert_eq!(asked.shut, room.others > 0 && !open_to_all(room.join));
        prop_assert_eq!(asked.encrypted, room.encrypted);
        prop_assert_eq!(asked.unlimited, chosen.creators);
        prop_assert_eq!(&asked.creators, &creators);
        let UpgradeStep::Do(permit) = upgrade_step(7, &facts, &wish, Some(asked)) else {
            return Err(TestCaseError::fail("a yes to what is asked now"));
        };
        // It is no yes for another account in the same room, or for another
        // room.
        let another = Facts { me: 9, ..room.facts() };
        for other in [
            upgrade_step(7, &another, &wish, Some(asked)),
            upgrade_step(8, &facts, &wish, Some(asked)),
        ] {
            prop_assert!(matches!(other, UpgradeStep::Ask(_)), "{other:?}");
        }
        prop_assert_eq!(permit.room(), 7);
        prop_assert_eq!(permit.version(), wish.version.as_slice());
        prop_assert_eq!(permit.creators(), creators.as_slice());
    }

    /// UP-7: one fact changes between the question and the yes. What is done
    /// is done only where not one sentence would be another now.
    #[test]
    fn a_yes_to_an_older_question_counts_only_where_it_says_the_same(
        (room, wish) in a_room_and_a_wish(), which in 0..6, to in a_room()
    ) {
        let Some(agreed) = room.asked(&wish) else { return Ok(()); };
        let mut now = room.clone();
        match which {
            0 => now.others = to.others,
            1 => now.join = to.join,
            2 => now.encrypted = to.encrypted,
            3 => now.available.iter_mut().for_each(|version| version.stable ^= true),
            4 => now.available.iter_mut().for_each(|version| version.creators ^= true),
            _ => now.people = to.people,
        }
        let does = matches!(
            upgrade_step(7, &now.facts(), &wish, Some(&agreed)),
            UpgradeStep::Do(_)
        );
        let same = now.asked(&wish).is_some_and(|mut question| {
            if (question.others > 0) == (agreed.others > 0) {
                question.others = agreed.others;
            }
            question == agreed
        });
        prop_assert_eq!(does, same);
    }

    /// UP-10: a space that is changed by these steps alone, stopped after any
    /// of them and gone on with, names one of the two rooms at every point.
    #[test]
    fn a_space_always_names_one_of_the_two(stops in vec(any::<bool>(), 0..8)) {
        let (mut old, mut new) = (true, false);
        let mut requests = 0;
        for may in stops.into_iter().chain([true, true, true]) {
            match place_step(old, new, may) {
                PlaceStep::Put => { new = true; requests += 1; }
                PlaceStep::TakeOut => { old = false; requests += 1; }
                PlaceStep::Refuse => prop_assert!(!may),
                PlaceStep::Done => prop_assert!(!old),
            }
            prop_assert!(old || new);
        }
        prop_assert_eq!((old, new, requests), (false, true, 2));
    }

    /// UP-11: "Upgrade" stands beside the version exactly where some wish is
    /// not refused.
    #[test]
    fn what_is_offered_can_be_done(room in a_room(), in_new in any::<bool>()) {
        let newer = !by_the_prose(&room.version, b"", &room.available).0.is_empty();
        let can = room.available.iter().any(|version| {
            let wish = Wish { version: version.text.clone(), creators: Vec::new() };
            room.asked(&wish).is_some()
        });
        let line = line(room.own, NEEDED, room.replaced, in_new, Some(newer));
        prop_assert_eq!(line == Line::Upgrade, can);
        prop_assert_eq!(line == Line::BringAlong, room.own.joined && room.replaced && in_new);
    }
}

/// UP-9, rule by rule.
#[test]
fn the_others_are_invited_where_they_cannot_get_in_by_themselves() {
    for rule in RULES {
        assert_eq!(invite_at_first(rule, 2), !open_to_all(rule), "{rule:?}");
        assert!(!invite_at_first(rule, 0), "{rule:?}");
    }
}
