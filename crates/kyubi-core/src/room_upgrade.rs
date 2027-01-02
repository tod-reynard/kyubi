// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What the upgrade of a room to a newer version may do (D1266).
//!
//! Component 244 of [verification.md](../../../docs/verification.md),
//! properties UP-1 to UP-12. The homeserver makes the new room, marks the old
//! one as replaced, and neither can be taken back. So [`offers`] says which
//! versions there are to choose from, [`creators_offer`] who can have unlimited
//! power in the new room, and [`upgrade_step`] gives the permission for the
//! request only after the user agreed to what it means. Around it,
//! [`line`] says what "Manage room" shows, [`invite_at_first`] whether the
//! others are to be invited, and [`place_step`] how the new room takes the old
//! one's place in a space. Rooms and people are the shell's interned keys,
//! never Matrix identifiers.
use crate::membership::JoinRule;
#[cfg(verus_only)]
use crate::moderation::spec_reaches;
use crate::moderation::{Own, Power, reaches};
use vstd::prelude::*;
use vstd::slice::slice_to_vec;

verus! {

/// A room version that the account's homeserver says it has.
#[derive(Debug, PartialEq, Eq)]
pub struct Version {
    /// Its name, as the homeserver writes it.
    pub text: Vec<u8>,
    /// The homeserver calls it stable: it is finished.
    pub stable: bool,
    /// The Matrix library has its rules.
    pub known: bool,
    /// By those rules the creators of a room have unlimited power.
    pub creators: bool,
}

/// A [`Version`] as the specification reads it.
#[verifier::ext_equal]
pub ghost struct VersionModel {
    /// [`Version::text`].
    pub text: Seq<u8>,
    /// [`Version::stable`].
    pub stable: bool,
    /// [`Version::known`].
    pub known: bool,
    /// [`Version::creators`].
    pub creators: bool,
}

impl View for Version {
    type V = VersionModel;

    open spec fn view(&self) -> VersionModel {
        VersionModel {
            text: self.text@,
            stable: self.stable,
            known: self.known,
            creators: self.creators,
        }
    }
}

/// The versions a room can be upgraded to. Both fields name them by their
/// places in the list that [`offers`] was given.
#[derive(Debug, PartialEq, Eq)]
pub struct Offers {
    /// The versions in the order in which they are shown. Those the homeserver
    /// does not call stable are the last.
    pub places: Vec<usize>,
    /// The one that is chosen before the user chose any.
    pub chosen: Option<usize>,
}

/// Somebody other than the account who is in the room or is one of its
/// creators.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Other {
    /// Who, by the shell's key.
    pub user: u64,
    /// They are in the room.
    pub joined: bool,
    /// Their power there. It is [`Power::Creator`] only in a room whose version
    /// gives its creators unlimited power.
    pub power: Power,
}

/// Who can be a creator of the new room beside the account.
#[derive(Debug, PartialEq, Eq)]
pub struct CreatorsOffer {
    /// The people.
    pub people: Vec<u64>,
    /// Whether they are to be, before the user chose.
    pub on: bool,
}

/// What is known of a room that is to be upgraded, and of the homeserver.
#[derive(Clone, Copy, Debug)]
pub struct Facts<'a> {
    /// The account, by the key its user would have in `people`.
    pub me: u64,
    /// The account in the room.
    pub own: Own,
    /// The level the room asks for before it can be marked as replaced
    /// (`m.room.tombstone`).
    pub needed: i64,
    /// The room is marked as replaced.
    pub replaced: bool,
    /// The room's version.
    pub version: &'a [u8],
    /// That version gives the creators of a room unlimited power.
    pub unlimited: bool,
    /// What the homeserver says it has.
    pub available: &'a [Version],
    /// Everybody but the account who is in the room or is one of its creators.
    pub people: &'a [Other],
    /// How many others are in the room.
    pub others: u64,
    /// Who can join the room. The new one gets the same rule.
    pub join: JoinRule,
    /// The room is encrypted.
    pub encrypted: bool,
}

/// [`Facts`] in the specification.
#[verifier::ext_equal]
pub ghost struct FactsModel {
    /// [`Facts::me`].
    pub me: u64,
    /// [`Facts::own`].
    pub own: Own,
    /// [`Facts::needed`].
    pub needed: i64,
    /// [`Facts::replaced`].
    pub replaced: bool,
    /// [`Facts::version`].
    pub version: Seq<u8>,
    /// [`Facts::unlimited`].
    pub unlimited: bool,
    /// [`Facts::available`].
    pub available: Seq<VersionModel>,
    /// [`Facts::people`].
    pub people: Seq<Other>,
    /// [`Facts::others`].
    pub others: u64,
    /// [`Facts::join`].
    pub join: JoinRule,
    /// [`Facts::encrypted`].
    pub encrypted: bool,
}

impl View for Facts<'_> {
    type V = FactsModel;

    open spec fn view(&self) -> FactsModel {
        FactsModel {
            me: self.me,
            own: self.own,
            needed: self.needed,
            replaced: self.replaced,
            version: self.version@,
            unlimited: self.unlimited,
            available: spec_versions(self.available@),
            people: self.people@,
            others: self.others,
            join: self.join,
            encrypted: self.encrypted,
        }
    }
}

/// What the user wants of the new room.
#[derive(Debug, PartialEq, Eq)]
pub struct Wish {
    /// Its version.
    pub version: Vec<u8>,
    /// Who is to be a creator of it beside the account.
    pub creators: Vec<u64>,
}

/// [`Wish`] in the specification.
#[verifier::ext_equal]
pub ghost struct WishModel {
    /// [`Wish::version`].
    pub version: Seq<u8>,
    /// [`Wish::creators`].
    pub creators: Seq<u64>,
}

impl View for Wish {
    type V = WishModel;

    open spec fn view(&self) -> WishModel {
        WishModel { version: self.version@, creators: self.creators@ }
    }
}

/// What the user is asked before a room is upgraded: what this upgrade of this
/// room means. That it can't be undone is true of every one.
#[derive(Debug, PartialEq, Eq)]
#[expect(clippy::struct_excessive_bools, reason = "each is one sentence of the question")]
pub struct Question {
    /// The room.
    pub room: u64,
    /// The account that would do it.
    pub account: u64,
    /// The version of the new room.
    pub version: Vec<u8>,
    /// The homeserver does not call that version stable.
    pub unstable: bool,
    /// How many others are in the room, and would not be in the new one.
    pub others: u64,
    /// There are such others, and the rule to join does not let just anybody
    /// in: they need an invitation.
    pub shut: bool,
    /// What was written so far is encrypted, and nobody reads it from the new
    /// room.
    pub encrypted: bool,
    /// The account gets unlimited power in the new room, which nobody can take
    /// away.
    pub unlimited: bool,
    /// Who would get the same beside it, each once.
    pub creators: Vec<u64>,
}

/// [`Question`] in the specification.
#[verifier::ext_equal]
pub ghost struct QuestionModel {
    /// [`Question::room`].
    pub room: u64,
    /// [`Question::account`].
    pub account: u64,
    /// [`Question::version`].
    pub version: Seq<u8>,
    /// [`Question::unstable`].
    pub unstable: bool,
    /// [`Question::others`].
    pub others: u64,
    /// [`Question::shut`].
    pub shut: bool,
    /// [`Question::encrypted`].
    pub encrypted: bool,
    /// [`Question::unlimited`].
    pub unlimited: bool,
    /// [`Question::creators`].
    pub creators: Seq<u64>,
}

impl View for Question {
    type V = QuestionModel;

    open spec fn view(&self) -> QuestionModel {
        QuestionModel {
            room: self.room,
            account: self.account,
            version: self.version@,
            unstable: self.unstable,
            others: self.others,
            shut: self.shut,
            encrypted: self.encrypted,
            unlimited: self.unlimited,
            creators: self.creators@,
        }
    }
}

/// Why a room is not upgraded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The account is not in the room.
    NotInRoom,
    /// The room is replaced already.
    Replaced,
    /// The account's power does not reach this level, which the room asks for.
    Level(i64),
    /// The version is none of those that are offered for this room.
    Version,
    /// This person is none of those who can be made a creator. The first such
    /// one.
    Creator(u64),
}

/// What a room is upgraded to, as an [`UpgradePermit`] names it.
#[verifier::ext_equal]
pub ghost struct UpgradeModel {
    /// The room.
    pub room: u64,
    /// The version of the new one.
    pub version: Seq<u8>,
    /// Its creators beside the account.
    pub creators: Seq<u64>,
}

/// What [`upgrade_step`] was given, besides the room, when it issued an
/// [`UpgradePermit`].
#[verifier::ext_equal]
pub ghost struct UpgradeFacts {
    /// The room as it was.
    pub facts: FactsModel,
    /// What the user wanted.
    pub wish: WishModel,
    /// What they had agreed to.
    pub agreed: Option<QuestionModel>,
}

/// What a wish to upgrade a room leads to, as the specification reads it: an
/// [`UpgradeStep`] with what its permit names in the permit's place.
#[verifier::ext_equal]
pub ghost enum UpgradeStepModel {
    /// [`UpgradeStep::Refuse`].
    Refuse(Refusal),
    /// [`UpgradeStep::Ask`].
    Ask(QuestionModel),
    /// [`UpgradeStep::Do`].
    Do(UpgradeModel),
}

/// The permission for one upgrade of one room. Its fields are private and it
/// cannot be copied: the only way to one is [`upgrade_step`], and the call that
/// sends the request takes it by value.
pub struct UpgradePermit {
    /// The room.
    room: u64,
    /// The version of the new one.
    version: Vec<u8>,
    /// Its creators beside the account.
    creators: Vec<u64>,
    /// What the permit was issued under.
    _issued: Ghost<UpgradeFacts>,
}

impl View for UpgradePermit {
    type V = UpgradeModel;

    closed spec fn view(&self) -> UpgradeModel {
        UpgradeModel { room: self.room, version: self.version@, creators: self.creators@ }
    }
}

impl UpgradePermit {
    /// What this permit was issued under.
    pub closed spec fn issued_under(self) -> UpgradeFacts {
        self._issued@
    }

    /// UP-8. What the permit was issued under leads to the upgrade it names.
    #[verifier::type_invariant]
    spec fn issued_for_this_upgrade(self) -> bool {
        spec_upgrade_allowed(self._issued@, self@)
    }

    /// The room that is upgraded. The call that takes the permit checks that it
    /// upgrades this room.
    ///
    /// UP-8: the permit satisfies its invariant.
    pub fn room(&self) -> (room: u64)
        ensures
            room == self@.room,
            spec_upgrade_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.room
    }

    /// The version of the new room.
    ///
    /// UP-8: the permit satisfies its invariant.
    pub fn version(&self) -> (version: &[u8])
        ensures
            version@ == self@.version,
            spec_upgrade_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.version.as_slice()
    }

    /// The creators of the new room beside the account.
    ///
    /// UP-8: the permit satisfies its invariant.
    pub fn creators(&self) -> (creators: &[u64])
        ensures
            creators@ == self@.creators,
            spec_upgrade_allowed(self.issued_under(), self@),
    {
        proof {
            use_type_invariant(self);
        }
        self.creators.as_slice()
    }
}

/// What a wish to upgrade a room leads to. It is not `Copy` and not `Clone`,
/// since it may carry a permit.
#[derive(Debug)]
pub enum UpgradeStep {
    /// Nothing is sent, and the user is told why.
    Refuse(Refusal),
    /// Nothing is sent yet: the user is asked this. The same wish comes again
    /// when they agree, with the question they were shown.
    Ask(Question),
    /// Send the request the permit names.
    Do(UpgradePermit),
}

impl View for UpgradeStep {
    type V = UpgradeStepModel;

    open spec fn view(&self) -> UpgradeStepModel {
        match self {
            UpgradeStep::Refuse(refusal) => UpgradeStepModel::Refuse(*refusal),
            UpgradeStep::Ask(question) => UpgradeStepModel::Ask(question@),
            UpgradeStep::Do(permit) => UpgradeStepModel::Do(permit@),
        }
    }
}

/// The next request that puts the new room into the old one's place in a space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlaceStep {
    /// Put the new room into the space's list.
    Put,
    /// Take the old room out of it.
    TakeOut,
    /// There is nothing to do.
    Done,
    /// There is, and the account may not change the list.
    Refuse,
}

/// What "Manage room" has beside the room's version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Line {
    /// "Upgrade".
    Upgrade,
    /// "Bring the others along".
    BringAlong,
    /// No button, and why.
    Nothing(Why),
}

/// Why "Manage room" has no button beside the room's version.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Why {
    /// The account is not in the room.
    NotInRoom,
    /// The room is replaced, and the account is not in the new one.
    NotInNewRoom,
    /// The account's power does not reach this level, which an upgrade takes.
    Level(i64),
    /// What versions the homeserver has is not known.
    NotRead,
    /// The homeserver has no newer version that can be used.
    Newest,
}

/// The versions as the specification reads them.
pub open spec fn spec_versions(available: Seq<Version>) -> Seq<VersionModel> {
    available.map_values(|version: Version| version@)
}

/// Places in a list, as the specification counts them.
pub open spec fn spec_places(places: Seq<usize>) -> Seq<int> {
    places.map_values(|at: usize| at as int)
}

/// A place in a list or none, as the specification counts it.
pub open spec fn spec_place_or_none(place: Option<usize>) -> Option<int> {
    match place {
        Some(at) => Some(at as int),
        None => None,
    }
}

/// What the user agreed to, as the specification reads it.
pub open spec fn spec_agreed(agreed: Option<&Question>) -> Option<QuestionModel> {
    match agreed {
        Some(question) => Some(question@),
        None => None,
    }
}

/// The value of decimal digits.
pub open spec fn spec_value(text: Seq<u8>) -> nat
    decreases text.len(),
{
    if text.len() == 0 {
        0
    } else {
        spec_value(text.drop_last()) * 10 + (text.last() - 0x30) as nat
    }
}

/// UP-1. The number that a version is: one to 18 decimal digits of which the
/// first is not 0. `None` for any other name.
pub open spec fn spec_number(text: Seq<u8>) -> Option<nat> {
    if 1 <= text.len() <= 18 && text[0] != 0x30 && forall|i: int|
        0 <= i < text.len() ==> 0x30 <= #[trigger] text[i] <= 0x39 {
        Some(spec_value(text))
    } else {
        None
    }
}

/// UP-1. Whether a version is newer than the room's: of two numbers the greater
/// one, and where one of the two is no number, and so nothing says which is the
/// older, any other one that is finished.
pub open spec fn spec_newer(now: Seq<u8>, version: VersionModel) -> bool {
    match (spec_number(now), spec_number(version.text)) {
        (Some(old), Some(new)) => new > old,
        _ => version.stable && version.text != now,
    }
}

/// The first place at which a version is in the list.
pub open spec fn spec_first(available: Seq<VersionModel>, text: Seq<u8>) -> Option<int>
    decreases available.len(),
{
    if available.len() == 0 {
        None
    } else if spec_first(available.drop_last(), text) is Some {
        spec_first(available.drop_last(), text)
    } else if available.last().text == text {
        Some(available.len() - 1)
    } else {
        None
    }
}

/// UP-1. Whether the version at a place is offered: it is known, newer than the
/// room's, and in no earlier place.
pub open spec fn spec_offered(now: Seq<u8>, available: Seq<VersionModel>, at: int) -> bool {
    &&& 0 <= at < available.len()
    &&& available[at].known
    &&& spec_newer(now, available[at])
    &&& spec_first(available, available[at].text) == Some(at)
}

/// UP-2. Which part of the list a version is in: first the finished ones that
/// are numbers, then the other finished ones, then the rest.
pub open spec fn spec_part(version: VersionModel) -> int {
    if !version.stable {
        2
    } else if spec_number(version.text) is None {
        1
    } else {
        0
    }
}

/// UP-2. Whether the version at one place is shown before the one at another.
pub open spec fn spec_before(available: Seq<VersionModel>, one: int, other: int) -> bool {
    let (a, b) = (available[one], available[other]);
    if spec_part(a) != spec_part(b) {
        spec_part(a) < spec_part(b)
    } else if spec_part(a) == 0 && spec_number(a.text) != spec_number(b.text) {
        spec_number(a.text)->0 > spec_number(b.text)->0
    } else {
        one < other
    }
}

/// UP-2. Whether places are in the order in which they are shown.
pub open spec fn spec_in_order(available: Seq<VersionModel>, places: Seq<int>) -> bool {
    forall|i: int, j: int|
        0 <= i < j < places.len() ==> spec_before(
            available,
            #[trigger] places[i],
            #[trigger] places[j],
        )
}

/// UP-1 and UP-2. Whether these places are what is offered: all that is, and
/// nothing else, in order. One list alone is (`lemma_up2_one_list`).
pub open spec fn spec_is_offer(
    now: Seq<u8>,
    available: Seq<VersionModel>,
    places: Seq<int>,
) -> bool {
    &&& spec_in_order(available, places)
    &&& forall|at: int| #[trigger] places.contains(at) <==> spec_offered(now, available, at)
}

/// UP-3. Which of the offered places is chosen at first: the homeserver's
/// default, if it is offered and finished, and else the first one, if it is a
/// finished one that is a number.
pub open spec fn spec_chosen(
    default: Seq<u8>,
    now: Seq<u8>,
    available: Seq<VersionModel>,
    places: Seq<int>,
) -> Option<int> {
    let first = spec_first(available, default);
    if first is Some && spec_offered(now, available, first->0) && available[first->0].stable {
        first
    } else if places.len() > 0 && spec_part(available[places[0]]) == 0 {
        Some(places[0])
    } else {
        None
    }
}

/// A list of people with one more, whom it has once.
pub open spec fn spec_with(list: Seq<u64>, user: u64) -> Seq<u64> {
    if list.contains(user) {
        list
    } else {
        list.push(user)
    }
}

/// People, each once, where they were first.
pub open spec fn spec_each_once(people: Seq<u64>) -> Seq<u64>
    decreases people.len(),
{
    if people.len() == 0 {
        Seq::empty()
    } else {
        spec_with(spec_each_once(people.drop_last()), people.last())
    }
}

/// UP-4. Whether somebody can be a creator of a new room that has any with
/// unlimited power: where the old room has too, its creators, and else who may
/// upgrade it as the account may.
pub open spec fn spec_can_create(facts: FactsModel, other: Other) -> bool {
    other.user != facts.me && if facts.unlimited {
        other.power is Creator
    } else {
        other.joined && spec_reaches(other.power, facts.needed)
    }
}

/// UP-4. Who of the first `n` people can be a creator of the new room.
/// `unlimited` is that its version gives creators unlimited power.
pub open spec fn spec_creators(facts: FactsModel, unlimited: bool, n: nat) -> Seq<u64>
    decreases n,
{
    if n == 0 || !unlimited {
        Seq::empty()
    } else {
        let before = spec_creators(facts, unlimited, (n - 1) as nat);
        if spec_can_create(facts, facts.people[n - 1]) {
            spec_with(before, facts.people[n - 1].user)
        } else {
            before
        }
    }
}

/// UP-5. The first of some people who is none of the offered ones.
pub open spec fn spec_outsider(offered: Seq<u64>, people: Seq<u64>) -> Option<u64>
    decreases people.len(),
{
    if people.len() == 0 {
        None
    } else if spec_outsider(offered, people.drop_last()) is Some {
        spec_outsider(offered, people.drop_last())
    } else if offered.contains(people.last()) {
        None
    } else {
        Some(people.last())
    }
}

/// UP-5. The version the user wants, if it is offered.
pub open spec fn spec_wanted(facts: FactsModel, text: Seq<u8>) -> Option<VersionModel> {
    match spec_first(facts.available, text) {
        Some(at) => if spec_offered(facts.version, facts.available, at) {
            Some(facts.available[at])
        } else {
            None
        },
        None => None,
    }
}

/// UP-9. Whether there are others, and the rule to join keeps some of them out
/// until they are invited.
pub open spec fn spec_shut(join: JoinRule, others: u64) -> bool {
    others > 0 && !(join is Public)
}

/// UP-6. What the user is asked.
pub open spec fn spec_question(
    room: u64,
    facts: FactsModel,
    version: VersionModel,
    creators: Seq<u64>,
) -> QuestionModel {
    QuestionModel {
        room,
        account: facts.me,
        version: version.text,
        unstable: !version.stable,
        others: facts.others,
        shut: spec_shut(facts.join, facts.others),
        encrypted: facts.encrypted,
        unlimited: version.creators,
        creators: spec_each_once(creators),
    }
}

/// UP-7. Whether what the user agreed to is what they would be asked now. How
/// many others there are may have changed, but not whether there are any.
pub open spec fn spec_answered(now: QuestionModel, agreed: Option<QuestionModel>) -> bool {
    agreed matches Some(shown) && {
        &&& shown == QuestionModel { others: shown.others, ..now }
        &&& shown.others == 0 <==> now.others == 0
    }
}

/// UP-5 to UP-8. What the wish to upgrade a room leads to.
pub open spec fn spec_upgrade_step(room: u64, given: UpgradeFacts) -> UpgradeStepModel {
    let facts = given.facts;
    let wish = given.wish;
    if !facts.own.joined {
        UpgradeStepModel::Refuse(Refusal::NotInRoom)
    } else if facts.replaced {
        UpgradeStepModel::Refuse(Refusal::Replaced)
    } else if !spec_reaches(facts.own.power, facts.needed) {
        UpgradeStepModel::Refuse(Refusal::Level(facts.needed))
    } else {
        match spec_wanted(facts, wish.version) {
            None => UpgradeStepModel::Refuse(Refusal::Version),
            Some(version) => {
                let offered = spec_creators(facts, version.creators, facts.people.len());
                match spec_outsider(offered, wish.creators) {
                    Some(user) => UpgradeStepModel::Refuse(Refusal::Creator(user)),
                    None => {
                        let question = spec_question(room, facts, version, wish.creators);
                        if spec_answered(question, given.agreed) {
                            UpgradeStepModel::Do(
                                UpgradeModel {
                                    room,
                                    version: question.version,
                                    creators: question.creators,
                                },
                            )
                        } else {
                            UpgradeStepModel::Ask(question)
                        }
                    },
                }
            },
        }
    }
}

/// UP-8. Whether this leads to that upgrade: what holds of every
/// [`UpgradePermit`] and what it was issued under.
pub open spec fn spec_upgrade_allowed(given: UpgradeFacts, upgrade: UpgradeModel) -> bool {
    spec_upgrade_step(upgrade.room, given) == UpgradeStepModel::Do(upgrade)
}

/// UP-10. The next request for a space whose list has the old room and the new
/// one, or not.
pub open spec fn spec_place_step(old_listed: bool, new_listed: bool, may: bool) -> PlaceStep {
    if !old_listed {
        PlaceStep::Done
    } else if !may {
        PlaceStep::Refuse
    } else if !new_listed {
        PlaceStep::Put
    } else {
        PlaceStep::TakeOut
    }
}

/// Whether the old room and the new one are in a space's list after a request,
/// from whether they were before it.
pub open spec fn spec_placed(step: PlaceStep, old_listed: bool, new_listed: bool) -> (bool, bool) {
    match step {
        PlaceStep::Put => (old_listed, true),
        PlaceStep::TakeOut => (false, new_listed),
        PlaceStep::Done | PlaceStep::Refuse => (old_listed, new_listed),
    }
}

/// The same after `n` requests, the next one asked for each time, as long as
/// the account may change the list.
pub open spec fn spec_placed_after(old_listed: bool, new_listed: bool, n: nat) -> (bool, bool)
    decreases n,
{
    if n == 0 {
        (old_listed, new_listed)
    } else {
        let (old, new) = spec_placed_after(old_listed, new_listed, (n - 1) as nat);
        spec_placed(spec_place_step(old, new, true), old, new)
    }
}

/// UP-11. What "Manage room" has beside the room's version. `newer` is whether
/// any version is offered.
pub open spec fn spec_line(
    own: Own,
    needed: i64,
    replaced: bool,
    in_new_room: bool,
    newer: Option<bool>,
) -> Line {
    if !own.joined {
        Line::Nothing(Why::NotInRoom)
    } else if replaced {
        if in_new_room {
            Line::BringAlong
        } else {
            Line::Nothing(Why::NotInNewRoom)
        }
    } else if !spec_reaches(own.power, needed) {
        Line::Nothing(Why::Level(needed))
    } else {
        match newer {
            None => Line::Nothing(Why::NotRead),
            Some(false) => Line::Nothing(Why::Newest),
            Some(true) => Line::Upgrade,
        }
    }
}

/// Says which versions a room can be upgraded to, in which order they are
/// shown, and which is chosen at first. `now` is the room's version, `default`
/// the one the homeserver recommends, `available` all that it says it has.
///
/// - UP-1: offered is what the library knows and what is newer than the room's
///   version, each once. Of two numbers the greater one is newer; where one of
///   the two is no number, every other finished version counts as newer. The
///   room's own version is never offered.
/// - UP-2: finished numbers come first, from the newest to the oldest, then the
///   other finished ones and then the unfinished ones, both as they were given.
/// - UP-3: chosen is the homeserver's default if it is offered and finished,
///   and else the newest finished number; never an unfinished one.
/// - UP-12: the function has no precondition and never panics.
pub fn offers(now: &[u8], default: &[u8], available: &[Version]) -> (offers: Offers)
    ensures
        spec_is_offer(now@, spec_versions(available@), spec_places(offers.places@)),
        spec_place_or_none(offers.chosen) == spec_chosen(
            default@,
            now@,
            spec_versions(available@),
            spec_places(offers.places@),
        ),
        // UP-1 in literal terms.
        forall|i: int|
            0 <= i < offers.places@.len() ==> {
                let at = #[trigger] offers.places@[i] as int;
                &&& at < available@.len()
                &&& available@[at].known
                &&& available@[at].text@ != now@
            },
        // UP-2 in literal terms: the unfinished ones are the last.
        forall|i: int, j: int|
            0 <= i < j < offers.places@.len()
                && available@[#[trigger] offers.places@[j] as int].stable
                ==> available@[#[trigger] offers.places@[i] as int].stable,
        // UP-3 in literal terms.
        offers.chosen matches Some(at) ==> at < available@.len() && available@[at as int].stable
            && offers.places@.contains(at),
{
    let ghost all = spec_versions(available@);
    let mut places: Vec<usize> = Vec::new();
    let mut next: usize = 0;
    while next < available.len()
        invariant
            next <= available@.len(),
            all == spec_versions(available@),
            forall|i: int| 0 <= i < places@.len() ==> #[trigger] places@[i] < available@.len(),
            spec_in_order(all, spec_places(places@)),
            forall|at: int| #[trigger]
                spec_places(places@).contains(at) <==> spec_offered(now@, all, at) && at < next,
        decreases available@.len() - next,
    {
        if offered(now, available, next) {
            let at = place_for(available, places.as_slice(), next);
            proof {
                lemma_put_in(now@, all, spec_places(places@), next as int, at as int);
                assert(spec_places(places@.insert(at as int, next)) =~= spec_places(places@).insert(
                    at as int,
                    next as int,
                ));
            }
            places.insert(at, next);
        }
        next += 1;
    }
    let chosen = chosen(default, now, available, places.as_slice());
    proof {
        let shown = spec_places(places@);
        assert forall|i: int| 0 <= i < places@.len() implies spec_offered(
            now@,
            all,
            #[trigger] places@[i] as int,
        ) by {
            assert(shown.contains(shown[i]));
        }
        assert forall|i: int, j: int|
            0 <= i < j < places@.len()
                && available@[#[trigger] places@[j] as int].stable implies available@[#[trigger] places@[i] as int].stable by {
            assert(spec_before(all, shown[i], shown[j]));
        }
        if let Some(at) = chosen {
            assert(shown.contains(at as int));
        }
    }
    Offers { places, chosen }
}

/// Says who can be a creator of the new room beside the account. `unlimited` is
/// that the new room's version gives its creators unlimited power.
///
/// - UP-4: nobody where it doesn't. Where both versions do, exactly the other
///   creators of the room, and they are to be it unless the user says
///   otherwise. Where only the new one does, exactly the others in the room who
///   may upgrade it too, and only if the user says so. Each once, and never the
///   account.
/// - UP-12: the function has no precondition and never panics.
pub fn creators_offer(facts: &Facts<'_>, unlimited: bool) -> (offer: CreatorsOffer)
    ensures
        offer.people@ == spec_creators(facts@, unlimited, facts@.people.len()),
        offer.on == (unlimited && facts.unlimited),
        // UP-4 in literal terms.
        !unlimited ==> offer.people@.len() == 0,
        !offer.people@.contains(facts.me),
        forall|user: u64| #[trigger]
            offer.people@.contains(user) ==> exists|k: int|
                0 <= k < facts.people@.len() && (#[trigger] facts.people@[k]).user == user && (
                facts.people@[k].power is Creator || !facts.unlimited && facts.people@[k].joined),
{
    proof {
        lemma_creators(facts@, unlimited, facts@.people.len());
    }
    CreatorsOffer { people: creators(facts, unlimited), on: unlimited && facts.unlimited }
}

/// Decides what the wish to upgrade a room leads to. `facts` are read just
/// before, and `agreed` is the question the user said yes to, as they were
/// shown it.
///
/// - UP-5: the wish is refused outside the room, for a room that is replaced
///   already, below the level that is asked for, for a version that is not
///   offered, and for a creator who is not. The first of these that holds is
///   the reason.
/// - UP-6: nothing is done without a question, whatever the wish. It says what
///   the upgrade means in this room as it is now.
/// - UP-7: what was agreed to counts if it is for this room, this account and
///   this wish, and says what the question would say now. Only how many others
///   there are may differ, if there were and are any.
/// - UP-8: the permit names this room, this version and these creators, and was
///   issued under these facts.
/// - UP-12: the function has no precondition and never panics.
pub fn upgrade_step(
    room: u64,
    facts: &Facts<'_>,
    wish: &Wish,
    agreed: Option<&Question>,
) -> (answer: UpgradeStep)
    ensures
        answer@ == spec_upgrade_step(
            room,
            UpgradeFacts { facts: facts@, wish: wish@, agreed: spec_agreed(agreed) },
        ),
        // UP-5 in literal terms.
        answer == UpgradeStep::Refuse(Refusal::NotInRoom) <==> !facts.own.joined,
        answer == UpgradeStep::Refuse(Refusal::Replaced) <==> facts.own.joined && facts.replaced,
        answer == UpgradeStep::Refuse(Refusal::Level(facts.needed)) <==> {
            &&& facts.own.joined && !facts.replaced
            &&& facts.own.power matches Power::Level(level) && level < facts.needed
        },
        !(answer is Refuse) ==> exists|k: int|
            {
                &&& 0 <= k < facts.available@.len()
                &&& (#[trigger] facts.available@[k]).text@ == wish.version@
                &&& facts.available@[k].known
                &&& wish.version@ != facts.version@
            },
        // UP-6 in literal terms.
        agreed is None ==> !(answer is Do),
        answer matches UpgradeStep::Ask(question) ==> {
            &&& question.room == room
            &&& question.account == facts.me
            &&& question.version@ == wish.version@
            &&& question.others == facts.others
            &&& question.shut <==> facts.others != 0 && facts.join != JoinRule::Public
            &&& question.encrypted == facts.encrypted
            &&& forall|user: u64| #[trigger]
                question.creators@.contains(user) <==> wish.creators@.contains(user)
        },
        // UP-7 in literal terms.
        answer is Do ==> {
            let shown = agreed->0;
            &&& agreed is Some
            &&& shown.room == room
            &&& shown.account == facts.me
            &&& shown.version@ == wish.version@
            &&& shown.others != 0 <==> facts.others != 0
            &&& shown.shut <==> facts.others != 0 && facts.join != JoinRule::Public
            &&& shown.encrypted == facts.encrypted
            &&& forall|user: u64| #[trigger]
                shown.creators@.contains(user) <==> wish.creators@.contains(user)
        },
        // UP-8.
        answer matches UpgradeStep::Do(permit) ==> {
            &&& permit@.room == room
            &&& permit@.version == wish.version@
            &&& permit@.creators == agreed->0.creators@
            &&& permit.issued_under() == (UpgradeFacts {
                facts: facts@,
                wish: wish@,
                agreed: spec_agreed(agreed),
            })
        },
{
    let ghost given = UpgradeFacts { facts: facts@, wish: wish@, agreed: spec_agreed(agreed) };
    if !facts.own.joined {
        return UpgradeStep::Refuse(Refusal::NotInRoom);
    }
    if facts.replaced {
        return UpgradeStep::Refuse(Refusal::Replaced);
    }
    if !reaches(facts.own.power, facts.needed) {
        return UpgradeStep::Refuse(Refusal::Level(facts.needed));
    }
    let Some(at) = wanted(facts, wish.version.as_slice()) else {
        return UpgradeStep::Refuse(Refusal::Version);
    };
    let version = &facts.available[at];
    let offered = creators(facts, version.creators);
    if let Some(user) = outsider(offered.as_slice(), wish.creators.as_slice()) {
        return UpgradeStep::Refuse(Refusal::Creator(user));
    }
    proof {
        lemma_each_once(wish@.creators);
    }
    let question = question(room, facts, version, wish.creators.as_slice());
    if answered(&question, agreed) {
        UpgradeStep::Do(
            UpgradePermit {
                room,
                version: question.version,
                creators: question.creators,
                _issued: Ghost(given),
            },
        )
    } else {
        UpgradeStep::Ask(question)
    }
}

/// Says whether the others are to be invited to the new room, before the user
/// chose.
///
/// - UP-9: exactly where there are others and the rule to join does not let just
///   anybody in.
/// - UP-12: the function has no precondition and never panics.
pub fn invite_at_first(join: JoinRule, others: u64) -> (invite: bool)
    ensures
        invite == spec_shut(join, others),
        // UP-9 in literal terms.
        others == 0 ==> !invite,
        join is Public ==> !invite,
        others != 0 && (join is Knock || join is Restricted || join is KnockRestricted
            || join is Invite || join is Private || join is Other) ==> invite,
{
    shut(join, others)
}

/// Says the next request that puts the new room into the old one's place in one
/// space: `old_listed` and `new_listed` are whether the space's list has them
/// now, and `may` whether the account may change it. It is asked again before
/// each request.
///
/// - UP-10: where the old room is not in the list, there is nothing to do. Where
///   it is and the account may change the list, the new one is put in, and once
///   it is in, the old one is taken out.
/// - UP-12: the function has no precondition and never panics.
pub fn place_step(old_listed: bool, new_listed: bool, may: bool) -> (step: PlaceStep)
    ensures
        step == spec_place_step(old_listed, new_listed, may),
        // UP-10 in literal terms.
        step is TakeOut <==> old_listed && new_listed && may,
        step is Put <==> old_listed && !new_listed && may,
        step is Refuse <==> old_listed && !may,
{
    if !old_listed {
        PlaceStep::Done
    } else if !may {
        PlaceStep::Refuse
    } else if new_listed {
        PlaceStep::TakeOut
    } else {
        PlaceStep::Put
    }
}

/// Says what "Manage room" has beside the room's version. `needed` is the level
/// the room asks for before it can be marked as replaced, `replaced` whether it
/// is, `in_new_room` whether the account is in the room that took its place, and
/// `newer` whether [`offers`] offers anything; `None` as long as it is not known
/// what versions the homeserver has.
///
/// - UP-11: in a room that is not replaced, "Upgrade" exactly where a wish for
///   an offered version is not refused. In a replaced one, "Bring the others
///   along" exactly where the account is in both rooms, whatever its level.
///   Otherwise nothing, and why.
/// - UP-12: the function has no precondition and never panics.
pub fn line(own: Own, needed: i64, replaced: bool, in_new_room: bool, newer: Option<bool>) -> (line:
    Line)
    ensures
        line == spec_line(own, needed, replaced, in_new_room, newer),
        // UP-11 in literal terms.
        line is BringAlong <==> own.joined && replaced && in_new_room,
        line is Upgrade <==> {
            &&& own.joined && !replaced && newer == Some(true)
            &&& own.power matches Power::Level(level) ==> level >= needed
        },
        line == Line::Nothing(Why::NotInRoom) <==> !own.joined,
        line == Line::Nothing(Why::NotInNewRoom) <==> own.joined && replaced && !in_new_room,
        line matches Line::Nothing(Why::Level(level)) ==> level == needed,
{
    if !own.joined {
        Line::Nothing(Why::NotInRoom)
    } else if replaced {
        if in_new_room {
            Line::BringAlong
        } else {
            Line::Nothing(Why::NotInNewRoom)
        }
    } else if !reaches(own.power, needed) {
        Line::Nothing(Why::Level(needed))
    } else {
        match newer {
            None => Line::Nothing(Why::NotRead),
            Some(false) => Line::Nothing(Why::Newest),
            Some(true) => Line::Upgrade,
        }
    }
}

/// Whether two names are the same, byte by byte.
fn same_text(one: &[u8], other: &[u8]) -> (same: bool)
    ensures
        same == (one@ == other@),
{
    if one.len() != other.len() {
        return false;
    }
    let mut next: usize = 0;
    while next < one.len()
        invariant
            next <= one@.len() == other@.len(),
            forall|k: int| 0 <= k < next ==> (#[trigger] one@[k]) == other@[k],
        decreases one@.len() - next,
    {
        if one[next] != other[next] {
            return false;
        }
        next += 1;
    }
    assert(one@ =~= other@);
    true
}

/// Whether two lists of people are the same, place by place.
fn same_people(one: &[u64], other: &[u64]) -> (same: bool)
    ensures
        same == (one@ == other@),
{
    if one.len() != other.len() {
        return false;
    }
    let mut next: usize = 0;
    while next < one.len()
        invariant
            next <= one@.len() == other@.len(),
            forall|k: int| 0 <= k < next ==> (#[trigger] one@[k]) == other@[k],
        decreases one@.len() - next,
    {
        if one[next] != other[next] {
            return false;
        }
        next += 1;
    }
    assert(one@ =~= other@);
    true
}

/// Whether somebody is in a list of people.
fn holds(list: &[u64], user: u64) -> (holds: bool)
    ensures
        holds == list@.contains(user),
{
    let mut next: usize = 0;
    while next < list.len()
        invariant
            next <= list@.len(),
            forall|k: int| 0 <= k < next ==> (#[trigger] list@[k]) != user,
        decreases list@.len() - next,
    {
        if list[next] == user {
            return true;
        }
        next += 1;
    }
    false
}

/// A list of people with one more, whom it has once.
fn with(list: Vec<u64>, user: u64) -> (more: Vec<u64>)
    ensures
        more@ == spec_with(list@, user),
{
    let mut more = list;
    if !holds(more.as_slice(), user) {
        more.push(user);
    }
    more
}

/// People, each once, where they were first.
fn each_once(people: &[u64]) -> (once: Vec<u64>)
    ensures
        once@ == spec_each_once(people@),
{
    let mut once: Vec<u64> = Vec::new();
    let mut next: usize = 0;
    while next < people.len()
        invariant
            next <= people@.len(),
            once@ == spec_each_once(people@.take(next as int)),
        decreases people@.len() - next,
    {
        proof {
            assert(people@.take(next + 1).drop_last() =~= people@.take(next as int));
        }
        once = with(once, people[next]);
        next += 1;
    }
    assert(people@.take(next as int) =~= people@);
    once
}

/// UP-1. The number that a version is.
fn number(text: &[u8]) -> (number: Option<u64>)
    ensures
        match number {
            Some(value) => spec_number(text@) == Some(value as nat),
            None => spec_number(text@) is None,
        },
{
    if text.is_empty() || text.len() > 18 || text[0] == b'0' {
        return None;
    }
    let mut value: u64 = 0;
    let mut next: usize = 0;
    while next < text.len()
        invariant
            next <= text@.len() <= 18,
            forall|i: int| 0 <= i < next ==> 0x30 <= #[trigger] text@[i] <= 0x39,
            value == spec_value(text@.take(next as int)),
        decreases text@.len() - next,
    {
        let digit = match text[next].checked_sub(b'0') {
            Some(digit) if digit <= 9 => digit,
            _ => return None,
        };
        proof {
            let more = text@.take(next + 1);
            assert(more.drop_last() =~= text@.take(next as int));
            lemma_value(more);
            lemma_ten_grows((next + 1) as nat, 18);
            assert(spec_ten(18) == 1_000_000_000_000_000_000) by (compute_only);
        }
        value = value * 10 + u64::from(digit);
        next += 1;
    }
    assert(text@.take(next as int) =~= text@);
    Some(value)
}

/// UP-1. Whether a version is newer than the room's.
fn is_newer(now: &[u8], version: &Version) -> (newer: bool)
    ensures
        newer == spec_newer(now@, version@),
{
    match (number(now), number(version.text.as_slice())) {
        (Some(old), Some(new)) => new > old,
        _ => version.stable && !same_text(version.text.as_slice(), now),
    }
}

/// The first place at which a version is in the list.
fn first(available: &[Version], text: &[u8]) -> (first: Option<usize>)
    ensures
        spec_place_or_none(first) == spec_first(spec_versions(available@), text@),
        first matches Some(at) ==> at < available@.len(),
{
    proof {
        lemma_first(spec_versions(available@), text@);
    }
    let mut next: usize = 0;
    while next < available.len()
        invariant
            next <= available@.len(),
            forall|k: int|
                0 <= k < next ==> (#[trigger] spec_versions(available@)[k]).text != text@,
        decreases available@.len() - next,
    {
        assert(spec_versions(available@)[next as int] == available@[next as int]@);
        if same_text(available[next].text.as_slice(), text) {
            proof {
                lemma_first(spec_versions(available@), text@);
            }
            return Some(next);
        }
        next += 1;
    }
    None
}

/// UP-1. Whether the version at a place is offered.
fn offered(now: &[u8], available: &[Version], at: usize) -> (offered: bool)
    requires
        at < available@.len(),
    ensures
        offered == spec_offered(now@, spec_versions(available@), at as int),
{
    let version = &available[at];
    version.known && is_newer(now, version) && first(available, version.text.as_slice()) == Some(at)
}

/// UP-2. Which part of the list a version is in.
fn part(version: &Version) -> (part: u8)
    ensures
        part == spec_part(version@),
{
    if version.stable {
        match number(version.text.as_slice()) {
            Some(_) => 0,
            None => 1,
        }
    } else {
        2
    }
}

/// UP-2. Whether the version at one place is shown before the one at another.
fn is_before(available: &[Version], one: usize, other: usize) -> (before: bool)
    requires
        one < available@.len(),
        other < available@.len(),
    ensures
        before == spec_before(spec_versions(available@), one as int, other as int),
{
    let (a, b) = (&available[one], &available[other]);
    let (part_a, part_b) = (part(a), part(b));
    if part_a != part_b {
        return part_a < part_b;
    }
    match (number(a.text.as_slice()), number(b.text.as_slice())) {
        (Some(number_a), Some(number_b)) if part_a == 0 && number_a != number_b => number_a
            > number_b,
        _ => one < other,
    }
}

/// UP-2. Where in the list so far a place goes: before the first that is not
/// shown before it.
fn place_for(available: &[Version], places: &[usize], new: usize) -> (at: usize)
    requires
        new < available@.len(),
        forall|i: int| 0 <= i < places@.len() ==> #[trigger] places@[i] < available@.len(),
    ensures
        at <= places@.len(),
        forall|i: int|
            0 <= i < at ==> spec_before(
                spec_versions(available@),
                #[trigger] spec_places(places@)[i],
                new as int,
            ),
        at < places@.len() ==> !spec_before(
            spec_versions(available@),
            spec_places(places@)[at as int],
            new as int,
        ),
{
    let mut at: usize = 0;
    while at < places.len()
        invariant
            at <= places@.len(),
            new < available@.len(),
            forall|i: int| 0 <= i < places@.len() ==> #[trigger] places@[i] < available@.len(),
            forall|i: int|
                0 <= i < at ==> spec_before(
                    spec_versions(available@),
                    #[trigger] spec_places(places@)[i],
                    new as int,
                ),
        decreases places@.len() - at,
    {
        if !is_before(available, places[at], new) {
            return at;
        }
        at += 1;
    }
    at
}

/// UP-3. Which of the offered places is chosen at first.
fn chosen(default: &[u8], now: &[u8], available: &[Version], places: &[usize]) -> (chosen: Option<
    usize,
>)
    requires
        forall|i: int| 0 <= i < places@.len() ==> #[trigger] places@[i] < available@.len(),
    ensures
        spec_place_or_none(chosen) == spec_chosen(
            default@,
            now@,
            spec_versions(available@),
            spec_places(places@),
        ),
{
    match first(available, default) {
        Some(at) if offered(now, available, at) && available[at].stable => Some(at),
        _ => if !places.is_empty() && part(&available[places[0]]) == 0 {
            Some(places[0])
        } else {
            None
        },
    }
}

/// UP-4. Whether somebody can be a creator of a new room that has any with
/// unlimited power.
fn can_create(facts: &Facts<'_>, other: Other) -> (can: bool)
    ensures
        can == spec_can_create(facts@, other),
{
    other.user != facts.me && if facts.unlimited {
        matches!(other.power, Power::Creator)
    } else {
        other.joined && reaches(other.power, facts.needed)
    }
}

/// UP-4. Who can be a creator of the new room.
fn creators(facts: &Facts<'_>, unlimited: bool) -> (creators: Vec<u64>)
    ensures
        creators@ == spec_creators(facts@, unlimited, facts@.people.len()),
{
    let mut creators: Vec<u64> = Vec::new();
    if !unlimited {
        return creators;
    }
    let mut next: usize = 0;
    while next < facts.people.len()
        invariant
            next <= facts.people@.len(),
            unlimited,
            creators@ == spec_creators(facts@, unlimited, next as nat),
        decreases facts.people@.len() - next,
    {
        let other = facts.people[next];
        if can_create(facts, other) {
            creators = with(creators, other.user);
        }
        next += 1;
    }
    creators
}

/// UP-5. The first of some people who is none of the offered ones.
fn outsider(offered: &[u64], people: &[u64]) -> (outsider: Option<u64>)
    ensures
        outsider == spec_outsider(offered@, people@),
{
    proof {
        lemma_outsider(offered@, people@);
    }
    let mut next: usize = 0;
    while next < people.len()
        invariant
            next <= people@.len(),
            forall|k: int| 0 <= k < next ==> offered@.contains(#[trigger] people@[k]),
        decreases people@.len() - next,
    {
        if !holds(offered, people[next]) {
            proof {
                lemma_outsider(offered@, people@);
            }
            return Some(people[next]);
        }
        next += 1;
    }
    None
}

/// UP-5. The place of the version the user wants, if it is offered.
fn wanted(facts: &Facts<'_>, text: &[u8]) -> (wanted: Option<usize>)
    ensures
        match wanted {
            Some(at) => {
                &&& at < facts.available@.len()
                &&& spec_offered(facts@.version, facts@.available, at as int)
                &&& spec_wanted(facts@, text@) == Some(facts@.available[at as int])
                &&& facts@.available[at as int].text == text@
            },
            None => spec_wanted(facts@, text@) is None,
        },
{
    proof {
        lemma_first(facts@.available, text@);
    }
    match first(facts.available, text) {
        Some(at) if offered(facts.version, facts.available, at) => Some(at),
        _ => None,
    }
}

/// UP-9. Whether there are others whom the rule to join keeps out.
fn shut(join: JoinRule, others: u64) -> (shut: bool)
    ensures
        shut == spec_shut(join, others),
{
    others > 0 && !matches!(join, JoinRule::Public)
}

/// UP-6. What the user is asked.
fn question(room: u64, facts: &Facts<'_>, version: &Version, creators: &[u64]) -> (question:
    Question)
    ensures
        question@ == spec_question(room, facts@, version@, creators@),
{
    Question {
        room,
        account: facts.me,
        version: slice_to_vec(version.text.as_slice()),
        unstable: !version.stable,
        others: facts.others,
        shut: shut(facts.join, facts.others),
        encrypted: facts.encrypted,
        unlimited: version.creators,
        creators: each_once(creators),
    }
}

/// UP-7. Whether what the user agreed to is what they would be asked now.
fn answered(now: &Question, agreed: Option<&Question>) -> (answered: bool)
    ensures
        answered == spec_answered(now@, spec_agreed(agreed)),
{
    match agreed {
        Some(shown) => {
            shown.room == now.room && shown.account == now.account && same_text(
                shown.version.as_slice(),
                now.version.as_slice(),
            ) && shown.unstable == now.unstable && (shown.others == 0) == (now.others == 0)
                && shown.shut == now.shut && shown.encrypted == now.encrypted && shown.unlimited
                == now.unlimited && same_people(shown.creators.as_slice(), now.creators.as_slice())
        },
        None => false,
    }
}

/// UP-2. With a new place put in where it goes, the places are in order still.
proof fn lemma_put_in(
    now: Seq<u8>,
    available: Seq<VersionModel>,
    places: Seq<int>,
    new: int,
    at: int,
)
    requires
        spec_in_order(available, places),
        forall|k: int| #[trigger]
            places.contains(k) <==> spec_offered(now, available, k) && k < new,
        spec_offered(now, available, new),
        0 <= at <= places.len(),
        forall|i: int| 0 <= i < at ==> spec_before(available, #[trigger] places[i], new),
        at < places.len() ==> !spec_before(available, places[at], new),
    ensures
        spec_in_order(available, places.insert(at, new)),
        forall|k: int| #[trigger]
            places.insert(at, new).contains(k) <==> spec_offered(now, available, k) && k < new + 1,
{
    let more = places.insert(at, new);
    assert forall|i: int| at <= i < places.len() implies spec_before(
        available,
        new,
        #[trigger] places[i],
    ) by {
        assert(places.contains(places[at]));
    }
    assert forall|k: int| #[trigger]
        more.contains(k) <==> spec_offered(now, available, k) && k < new + 1 by {
        if k == new {
            assert(more[at] == new);
        } else if places.contains(k) {
            let i = places.index_of(k);
            assert(more[if i < at {
                i
            } else {
                i + 1
            }] == k);
        }
    }
}

// What the recursive functions come to. For the proofs below and for those of
// the bodies.
/// The first place of a version in a list.
pub proof fn lemma_first(available: Seq<VersionModel>, text: Seq<u8>)
    ensures
        match spec_first(available, text) {
            Some(at) => {
                &&& 0 <= at < available.len()
                &&& available[at].text == text
                &&& forall|j: int| 0 <= j < at ==> (#[trigger] available[j]).text != text
            },
            None => forall|j: int|
                0 <= j < available.len() ==> (#[trigger] available[j]).text != text,
        },
    decreases available.len(),
{
    if available.len() > 0 {
        let before = available.drop_last();
        lemma_first(before, text);
        assert forall|j: int| 0 <= j < before.len() implies #[trigger] available[j]
            == before[j] by {}
    }
}

/// One more in a list of people.
pub proof fn lemma_with(list: Seq<u64>, user: u64)
    ensures
        list.no_duplicates() ==> spec_with(list, user).no_duplicates(),
        forall|u: u64| #[trigger]
            spec_with(list, user).contains(u) <==> list.contains(u) || u == user,
{
    let more = list.push(user);
    assert(more[list.len() as int] == user);
    assert forall|u: u64| #[trigger] more.contains(u) <==> list.contains(u) || u == user by {
        if list.contains(u) {
            assert(more[list.index_of(u)] == u);
        }
    }
}

/// People, each once, are the same people.
pub proof fn lemma_each_once(people: Seq<u64>)
    ensures
        spec_each_once(people).no_duplicates(),
        forall|u: u64| #[trigger] spec_each_once(people).contains(u) <==> people.contains(u),
        people.no_duplicates() ==> spec_each_once(people) == people,
    decreases people.len(),
{
    if people.len() > 0 {
        let before = people.drop_last();
        lemma_each_once(before);
        lemma_with(spec_each_once(before), people.last());
        assert forall|u: u64| #[trigger]
            spec_each_once(people).contains(u) <==> people.contains(u) by {
            if before.contains(u) {
                assert(people[before.index_of(u)] == u);
            }
            if people.contains(u) && u != people.last() {
                assert(before[people.index_of(u)] == u);
            }
        }
        if people.no_duplicates() {
            assert(!before.contains(people.last())) by {
                if before.contains(people.last()) {
                    assert(people[before.index_of(people.last())] == people[people.len() - 1]);
                }
            }
            assert(before.push(people.last()) =~= people);
        }
    }
}

/// The people of an offer, of the first `n`.
pub proof fn lemma_creators(facts: FactsModel, unlimited: bool, n: nat)
    requires
        n <= facts.people.len(),
    ensures
        spec_creators(facts, unlimited, n).no_duplicates(),
        forall|u: u64| #[trigger]
            spec_creators(facts, unlimited, n).contains(u) <==> unlimited && exists|k: int|
                0 <= k < n && (#[trigger] facts.people[k]).user == u && spec_can_create(
                    facts,
                    facts.people[k],
                ),
    decreases n,
{
    if n > 0 && unlimited {
        lemma_creators(facts, unlimited, (n - 1) as nat);
        lemma_with(spec_creators(facts, unlimited, (n - 1) as nat), facts.people[n - 1].user);
    }
}

/// The first who is not offered.
pub proof fn lemma_outsider(offered: Seq<u64>, people: Seq<u64>)
    ensures
        match spec_outsider(offered, people) {
            Some(user) => exists|i: int|
                {
                    &&& 0 <= i < people.len()
                    &&& #[trigger] people[i] == user
                    &&& !offered.contains(user)
                    &&& forall|j: int| 0 <= j < i ==> offered.contains(#[trigger] people[j])
                },
            None => forall|j: int| 0 <= j < people.len() ==> offered.contains(#[trigger] people[j]),
        },
    decreases people.len(),
{
    if people.len() > 0 {
        let n = people.len() - 1;
        let before = people.drop_last();
        lemma_outsider(offered, before);
        if let Some(user) = spec_outsider(offered, before) {
            let i = choose|i: int|
                {
                    &&& 0 <= i < before.len()
                    &&& #[trigger] before[i] == user
                    &&& forall|j: int| 0 <= j < i ==> offered.contains(#[trigger] before[j])
                };
            assert(people[i] == user);
            assert forall|j: int| 0 <= j < i implies offered.contains(#[trigger] people[j]) by {
                assert(before[j] == people[j]);
            }
        } else {
            assert forall|j: int| 0 <= j < n implies offered.contains(#[trigger] people[j]) by {
                assert(before[j] == people[j]);
            }
            assert(people[n] == people.last());
        }
    }
}

/// Ten to the power of `n`.
pub open spec fn spec_ten(n: nat) -> nat
    decreases n,
{
    if n == 0 {
        1
    } else {
        10 * spec_ten((n - 1) as nat)
    }
}

/// How great a number with so many digits is.
pub proof fn lemma_value(text: Seq<u8>)
    requires
        forall|i: int| 0 <= i < text.len() ==> 0x30 <= #[trigger] text[i] <= 0x39,
    ensures
        spec_value(text) < spec_ten(text.len()),
        text.len() > 0 && text[0] != 0x30 ==> spec_value(text) >= spec_ten((text.len() - 1) as nat),
    decreases text.len(),
{
    if text.len() > 0 {
        let before = text.drop_last();
        assert forall|i: int| 0 <= i < before.len() implies 0x30 <= #[trigger] before[i]
            <= 0x39 by {
            assert(text[i] == before[i]);
        }
        lemma_value(before);
        assert(0x30 <= text[text.len() - 1] <= 0x39);
        if before.len() > 0 {
            assert(before[0] == text[0]);
        }
    }
}

/// A version's number fits 64 bits.
pub proof fn lemma_number_fits(text: Seq<u8>)
    ensures
        spec_number(text) matches Some(number) ==> 0 < number < 1_000_000_000_000_000_000,
{
    if spec_number(text) is Some {
        lemma_value(text);
        lemma_ten_grows((text.len() - 1) as nat, 17);
        lemma_ten_grows(0, (text.len() - 1) as nat);
        assert(spec_ten(18) == 1_000_000_000_000_000_000) by (compute_only);
        lemma_ten_grows(text.len(), 18);
    }
}

/// A higher power of ten is not smaller.
proof fn lemma_ten_grows(less: nat, more: nat)
    requires
        less <= more,
    ensures
        0 < spec_ten(less) <= spec_ten(more),
    decreases more,
{
    if less < more {
        lemma_ten_grows(less, (more - 1) as nat);
    } else if more > 0 {
        lemma_ten_grows((less - 1) as nat, (more - 1) as nat);
    }
}

// The properties a second time, in the words of D1266.
/// UP-1. Which of two numbers is the newer version, by their digits and without
/// their values: the longer one, and of two that are as long the one with the
/// greater digit at the first place where they differ.
pub proof fn lemma_up1_newer_by_the_digits(now: Seq<u8>, version: VersionModel, k: int)
    requires
        spec_number(now) is Some,
        spec_number(version.text) is Some,
    ensures
        version.text.len() > now.len() ==> spec_newer(now, version),
        version.text.len() < now.len() ==> !spec_newer(now, version),
        version.text == now ==> !spec_newer(now, version),
        version.text.len() == now.len() && 0 <= k < now.len() && version.text.take(k) == now.take(k)
            && version.text[k] != now[k] ==> (spec_newer(now, version) <==> version.text[k]
            > now[k]),
{
    let text = version.text;
    lemma_value(now);
    lemma_value(text);
    if text.len() > now.len() {
        lemma_ten_grows(now.len(), (text.len() - 1) as nat);
    } else if text.len() < now.len() {
        lemma_ten_grows(text.len(), (now.len() - 1) as nat);
    } else if 0 <= k < now.len() && text.take(k) == now.take(k) {
        if text[k] > now[k] {
            lemma_first_digit(text, now, k);
        } else if text[k] < now[k] {
            lemma_first_digit(now, text, k);
        }
    }
}

/// Of two numbers of one length the one with the greater first other digit is
/// the greater.
proof fn lemma_first_digit(more: Seq<u8>, less: Seq<u8>, k: int)
    requires
        more.len() == less.len(),
        0 <= k < more.len(),
        more.take(k) == less.take(k),
        more[k] > less[k],
        forall|i: int| 0 <= i < more.len() ==> 0x30 <= #[trigger] more[i] <= 0x39,
        forall|i: int| 0 <= i < less.len() ==> 0x30 <= #[trigger] less[i] <= 0x39,
    ensures
        spec_value(more) > spec_value(less),
    decreases more.len(),
{
    let n = more.len() - 1;
    let (a, b) = (more.drop_last(), less.drop_last());
    assert(0x30 <= more[n] <= 0x39 && 0x30 <= less[n] <= 0x39);
    if k == n {
        assert(a =~= more.take(k));
        assert(b =~= less.take(k));
    } else {
        assert(a.take(k) =~= more.take(k));
        assert(b.take(k) =~= less.take(k));
        assert forall|i: int| 0 <= i < a.len() implies 0x30 <= #[trigger] a[i] <= 0x39 by {
            assert(a[i] == more[i]);
        }
        assert forall|i: int| 0 <= i < b.len() implies 0x30 <= #[trigger] b[i] <= 0x39 by {
            assert(b[i] == less[i]);
        }
        lemma_first_digit(a, b, k);
    }
}

/// UP-1. Which names are numbers, and what they are.
pub proof fn lemma_up1_numbers_in_values()
    ensures
// "9", "10" and "12".

        spec_number(seq![0x39u8]) == Some(9nat),
        spec_number(seq![0x31u8, 0x30u8]) == Some(10nat),
        spec_number(seq![0x31u8, 0x32u8]) == Some(12nat),
        // "", "0", "09", "1a", "1.2" and "-1".
        spec_number(Seq::empty()) is None,
        spec_number(seq![0x30u8]) is None,
        spec_number(seq![0x30u8, 0x39u8]) is None,
        spec_number(seq![0x31u8, 0x61u8]) is None,
        spec_number(seq![0x31u8, 0x2eu8, 0x32u8]) is None,
        spec_number(seq![0x2du8, 0x31u8]) is None,
{
    assert(spec_value(seq![0x39u8]) == 9) by (compute_only);
    assert(spec_value(seq![0x31u8, 0x30u8]) == 10) by (compute_only);
    assert(spec_value(seq![0x31u8, 0x32u8]) == 12) by (compute_only);
    assert(seq![0x31u8, 0x61u8][1] == 0x61);
    assert(seq![0x31u8, 0x2eu8, 0x32u8][1] == 0x2e);
    assert(seq![0x2du8, 0x31u8][0] == 0x2d);
}

/// UP-1. What is offered, and what never is: an unknown version, the room's
/// own, an older one, an unfinished one that nothing says is newer, and any a
/// second time. An offer can't be taken back by another upgrade.
pub proof fn lemma_up1_what_is_offered(now: Seq<u8>, available: Seq<VersionModel>, at: int)
    ensures
        spec_offered(now, available, at) ==> {
            let version = available[at];
            &&& 0 <= at < available.len()
            &&& version.known
            &&& version.text != now
            &&& forall|j: int| 0 <= j < at ==> (#[trigger] available[j]).text != version.text
            &&& !version.stable ==> spec_number(now) is Some && spec_number(version.text) is Some
            &&& spec_number(now) is Some && spec_number(version.text) is Some ==> spec_number(
                version.text,
            )->0 > spec_number(now)->0
            &&& forall|old: VersionModel|
                old.text == now && spec_number(now) is Some && spec_number(version.text) is Some
                    ==> !#[trigger] spec_newer(version.text, old)
        },
        0 <= at < available.len() && available[at].known && (forall|j: int|
            0 <= j < at ==> (#[trigger] available[j]).text != available[at].text) ==> {
            let version = available[at];
            // A greater number is offered, finished or not.
            &&& spec_number(now) is Some && spec_number(version.text) is Some && spec_number(
                version.text,
            )->0 > spec_number(now)->0 ==> spec_offered(
                now,
                available,
                at,
            )
            // A name that is no number is, if it is finished and not the room's.
            &&& spec_number(version.text) is None && version.stable && version.text != now
                ==> spec_offered(
                now,
                available,
                at,
            )
            // And so is a number for a room whose version is none.
            &&& spec_number(now) is None && version.stable && version.text != now ==> spec_offered(
                now,
                available,
                at,
            )
        },
{
    if 0 <= at < available.len() {
        lemma_first(available, available[at].text);
    }
}

/// UP-2. What comes before what: the finished ones before the others, numbers
/// before names and a greater one before a smaller one, and the rest as the
/// homeserver gave them.
pub proof fn lemma_up2_what_comes_first(
    now: Seq<u8>,
    available: Seq<VersionModel>,
    places: Seq<int>,
    i: int,
    j: int,
)
    requires
        spec_is_offer(now, available, places),
        0 <= i < j < places.len(),
    ensures
        ({
            let (one, other) = (available[places[i]], available[places[j]]);
            &&& places[i] != places[j]
            &&& other.stable ==> one.stable
            &&& other.stable && spec_number(other.text) is Some ==> spec_number(one.text) is Some
                && spec_number(one.text)->0 >= spec_number(other.text)->0
            &&& one.stable && spec_number(one.text) is None && other.stable ==> places[i]
                < places[j]
            &&& !one.stable ==> places[i] < places[j]
        }),
{
    assert(spec_before(available, places[i], places[j]));
}

/// UP-1 and UP-2. There is one list only that is what is offered.
pub proof fn lemma_up2_one_list(
    now: Seq<u8>,
    available: Seq<VersionModel>,
    one: Seq<int>,
    other: Seq<int>,
)
    requires
        spec_is_offer(now, available, one),
        spec_is_offer(now, available, other),
    ensures
        one == other,
{
    lemma_same_from(now, available, one, other, one.len());
    lemma_same_from(now, available, other, one, other.len());
    assert(one =~= other);
}

/// The first `n` of one such list are the first of any other.
proof fn lemma_same_from(
    now: Seq<u8>,
    available: Seq<VersionModel>,
    one: Seq<int>,
    other: Seq<int>,
    n: nat,
)
    requires
        spec_is_offer(now, available, one),
        spec_is_offer(now, available, other),
        n <= one.len(),
    ensures
        n <= other.len(),
        forall|i: int| 0 <= i < n ==> #[trigger] one[i] == other[i],
    decreases n,
{
    if n > 0 {
        let k = n - 1;
        lemma_same_from(now, available, one, other, k as nat);
        let at = one[k];
        assert(one.contains(at));
        assert(other.contains(at));
        let m = other.index_of(at);
        if m < k {
            assert(one[m] == at);
            assert(spec_before(available, one[m], one[k]));
        }
        let it = other[k];
        assert(other.contains(it));
        assert(one.contains(it));
        let l = one.index_of(it);
        if l < k {
            assert(other[l] == it);
            assert(spec_before(available, other[l], other[k]));
        }
        if m > k && l > k {
            assert(spec_before(available, other[k], other[m]));
            assert(spec_before(available, one[k], one[l]));
        }
    }
}

/// UP-3. The chosen one without the list: the homeserver's default where it is
/// offered and finished, else the greatest finished number that is offered, and
/// none where there is neither.
pub proof fn lemma_up3_the_chosen_one(
    default: Seq<u8>,
    now: Seq<u8>,
    available: Seq<VersionModel>,
    places: Seq<int>,
)
    requires
        spec_is_offer(now, available, places),
    ensures
        match spec_chosen(default, now, available, places) {
            Some(at) => {
                &&& spec_offered(now, available, at)
                &&& available[at].stable
                &&& available[at].text == default || {
                    &&& spec_number(available[at].text) is Some
                    &&& forall|k: int| #[trigger]
                        spec_offered(now, available, k) && available[k].stable ==> {
                            &&& available[k].text != default
                            &&& spec_number(available[k].text) matches Some(number) ==> number
                                <= spec_number(available[at].text)->0
                        }
                }
            },
            None => forall|k: int| #[trigger]
                spec_offered(now, available, k) && available[k].stable ==> available[k].text
                    != default && spec_number(available[k].text) is None,
        },
{
    lemma_first(available, default);
    if places.len() > 0 {
        assert(places.contains(places[0]));
    }
    assert forall|k: int| #[trigger] spec_offered(now, available, k) implies places.contains(k)
        && places.len() > 0 && (places[0] == k || spec_before(available, places[0], k)) by {
        assert(places.contains(k));
        let i = places.index_of(k);
        if i > 0 {
            assert(spec_before(available, places[0], places[i]));
        }
    }
}

/// A version for the examples.
pub open spec fn spec_example(text: Seq<u8>, stable: bool, known: bool) -> VersionModel {
    VersionModel { text, stable, known, creators: false }
}

/// What a homeserver has in the examples: "9", "10", "11", "x", "12", "13",
/// "y", "14" and "12" again. "13" and "y" are not finished, and nobody knows
/// "14".
pub open spec fn spec_example_server() -> Seq<VersionModel> {
    seq![
        spec_example(seq![0x39u8], true, true),
        spec_example(seq![0x31u8, 0x30u8], true, true),
        spec_example(seq![0x31u8, 0x31u8], true, true),
        spec_example(seq![0x78u8], true, true),
        spec_example(seq![0x31u8, 0x32u8], true, true),
        spec_example(seq![0x31u8, 0x33u8], false, true),
        spec_example(seq![0x79u8], false, true),
        spec_example(seq![0x31u8, 0x34u8], true, false),
        spec_example(seq![0x31u8, 0x32u8], true, true),
    ]
}

/// What is offered by that homeserver in a room, for the two lemmas below.
proof fn lemma_example_list(now: Seq<u8>, places: Seq<int>)
    requires
        now == seq![0x31u8, 0x30u8] && places == seq![4int, 2, 3, 5] || now == seq![0x78u8]
            && places == seq![4int, 2, 1, 0],
    ensures
        spec_is_offer(now, spec_example_server(), places),
{
    let all = spec_example_server();
    lemma_up1_numbers_in_values();
    assert(spec_value(seq![0x31u8, 0x31u8]) == 11) by (compute_only);
    assert(spec_value(seq![0x31u8, 0x33u8]) == 13) by (compute_only);
    assert(seq![0x78u8][0] == 0x78);
    assert(seq![0x79u8][0] == 0x79);
    assert(all[0].text[0] == 0x39 && all[0].text.len() == 1);
    assert(all[1].text[0] == 0x31 && all[1].text[1] == 0x30);
    assert(all[2].text[0] == 0x31 && all[2].text[1] == 0x31);
    assert(all[3].text[0] == 0x78 && all[3].text.len() == 1);
    assert(all[4].text[0] == 0x31 && all[4].text[1] == 0x32);
    assert(all[5].text[0] == 0x31 && all[5].text[1] == 0x33);
    assert(all[6].text[0] == 0x79 && all[6].text.len() == 1);
    assert(spec_number(all[2].text) == Some(11nat));
    assert(spec_number(all[5].text) == Some(13nat));
    assert forall|at: int| #[trigger] places.contains(at) <==> spec_offered(now, all, at) by {
        if 0 <= at < all.len() {
            lemma_first(all, all[at].text);
            if at == 8 {
                assert(all[4].text == all[8].text);
            }
        }
        assert(places[0] == 4 && places[1] == 2);
        assert(places[2] == 3 || places[2] == 1);
        assert(places[3] == 5 || places[3] == 0);
    }
}

/// UP-1 to UP-3, in a room of version 10: 12, 11, "x" and then 13, each once;
/// no 9, no 10, no "y" and no 14. Chosen is the homeserver's default, 11, and
/// 12 where that is the room's own version, not finished, not known or
/// older.
pub proof fn lemma_up3_a_numbered_room_in_values(places: Seq<int>)
    requires
        spec_is_offer(seq![0x31u8, 0x30u8], spec_example_server(), places),
    ensures
        places == seq![4int, 2, 3, 5],
        spec_chosen(seq![0x31u8, 0x31u8], seq![0x31u8, 0x30u8], spec_example_server(), places)
            == Some(2int),
        spec_chosen(seq![0x31u8, 0x30u8], seq![0x31u8, 0x30u8], spec_example_server(), places)
            == Some(4int),
        spec_chosen(seq![0x31u8, 0x33u8], seq![0x31u8, 0x30u8], spec_example_server(), places)
            == Some(4int),
        spec_chosen(seq![0x31u8, 0x34u8], seq![0x31u8, 0x30u8], spec_example_server(), places)
            == Some(4int),
        spec_chosen(seq![0x39u8], seq![0x31u8, 0x30u8], spec_example_server(), places) == Some(
            4int,
        ),
{
    let now = seq![0x31u8, 0x30u8];
    let list = seq![4int, 2, 3, 5];
    lemma_example_list(now, list);
    lemma_up2_one_list(now, spec_example_server(), places, list);
    assert(places[1] == 2);
    assert(places.contains(2));
    assert(!places.contains(0));
    lemma_example_chosen(now, places);
}

/// UP-1 to UP-3, in a room whose version is the name "x": every finished
/// number, from the greatest down, and no "x", nothing unfinished and nothing
/// unknown.
pub proof fn lemma_up3_a_named_room_in_values(places: Seq<int>)
    requires
        spec_is_offer(seq![0x78u8], spec_example_server(), places),
    ensures
        places == seq![4int, 2, 1, 0],
        spec_chosen(seq![0x31u8, 0x30u8], seq![0x78u8], spec_example_server(), places) == Some(
            1int,
        ),
        spec_chosen(seq![0x78u8], seq![0x78u8], spec_example_server(), places) == Some(4int),
{
    let now = seq![0x78u8];
    let list = seq![4int, 2, 1, 0];
    lemma_example_list(now, list);
    lemma_up2_one_list(now, spec_example_server(), places, list);
    lemma_example_chosen(now, places);
}

/// The places of some versions in the examples, and which are offered.
proof fn lemma_example_chosen(now: Seq<u8>, places: Seq<int>)
    requires
        places.len() == 4,
        places[0] == 4,
    ensures
        spec_first(spec_example_server(), seq![0x39u8]) == Some(0int),
        spec_first(spec_example_server(), seq![0x31u8, 0x30u8]) == Some(1int),
        spec_first(spec_example_server(), seq![0x31u8, 0x31u8]) == Some(2int),
        spec_first(spec_example_server(), seq![0x78u8]) == Some(3int),
        spec_first(spec_example_server(), seq![0x31u8, 0x33u8]) == Some(5int),
        spec_first(spec_example_server(), seq![0x31u8, 0x34u8]) == Some(7int),
        spec_part(spec_example_server()[places[0]]) == 0,
{
    let all = spec_example_server();
    lemma_up1_numbers_in_values();
    lemma_first(all, seq![0x39u8]);
    lemma_first(all, seq![0x31u8, 0x30u8]);
    lemma_first(all, seq![0x31u8, 0x31u8]);
    lemma_first(all, seq![0x78u8]);
    lemma_first(all, seq![0x31u8, 0x33u8]);
    lemma_first(all, seq![0x31u8, 0x34u8]);
    assert(all[0].text[0] == 0x39 && all[0].text.len() == 1);
    assert(all[1].text[0] == 0x31 && all[1].text[1] == 0x30);
    assert(all[2].text[0] == 0x31 && all[2].text[1] == 0x31);
    assert(all[3].text[0] == 0x78 && all[3].text.len() == 1);
    assert(all[4].text[0] == 0x31 && all[4].text[1] == 0x32);
    assert(all[5].text[0] == 0x31 && all[5].text[1] == 0x33);
    assert(all[6].text[0] == 0x79 && all[6].text.len() == 1);
    assert(all[7].text[0] == 0x31 && all[7].text[1] == 0x34);
    assert(all[8].text[0] == 0x31 && all[8].text[1] == 0x32);
}

/// UP-4. Who can be a creator of the new room, without the functions above.
/// Where both versions give creators unlimited power, those who have it now, in
/// the room or not; where only the new one does, those in the room whose level
/// reaches the one that is asked for.
pub proof fn lemma_up4_who_can_be_a_creator(facts: FactsModel, unlimited: bool, user: u64)
    ensures
        ({
            let people = spec_creators(facts, unlimited, facts.people.len());
            &&& people.no_duplicates()
            &&& !unlimited ==> people.len() == 0
            &&& !people.contains(facts.me)
            &&& unlimited && facts.unlimited ==> (people.contains(user) <==> user != facts.me
                && exists|k: int|
                0 <= k < facts.people.len() && (#[trigger] facts.people[k]).user == user
                    && facts.people[k].power == Power::Creator)
            &&& unlimited && !facts.unlimited ==> (people.contains(user) <==> user != facts.me
                && exists|k: int|
                0 <= k < facts.people.len() && (#[trigger] facts.people[k]).user == user
                    && facts.people[k].joined && (facts.people[k].power matches Power::Level(level)
                    ==> level >= facts.needed))
        }),
{
    lemma_creators(facts, unlimited, facts.people.len());
}

/// A room for the examples: account 1 with level 100 in a room of version 11,
/// which asks for 100, and persons 2, with 100 too, 3, with 50, 4, who had 100
/// and left, and 2 once more. The homeserver has version 12, where creators
/// have unlimited power.
pub open spec fn spec_example_room() -> FactsModel {
    FactsModel {
        me: 1,
        own: Own { joined: true, power: Power::Level(100) },
        needed: 100,
        replaced: false,
        version: seq![0x31u8, 0x31u8],
        unlimited: false,
        available: seq![
            VersionModel { text: seq![0x31u8, 0x32u8], stable: true, known: true, creators: true },
        ],
        people: seq![
            Other { user: 2, joined: true, power: Power::Level(100) },
            Other { user: 3, joined: true, power: Power::Level(50) },
            Other { user: 4, joined: false, power: Power::Level(100) },
            Other { user: 2, joined: true, power: Power::Level(100) },
            Other { user: 1, joined: true, power: Power::Level(100) },
        ],
        others: 2,
        join: JoinRule::Invite,
        encrypted: true,
    }
}

/// UP-4, in that room: only person 2, once. In one whose version has such
/// creators, 5, who left, and 2, and not the account, which is one too, nor 3.
pub proof fn lemma_up4_in_values()
    ensures
        ({
            let old = spec_example_room();
            let new = FactsModel {
                unlimited: true,
                people: seq![
                    Other { user: 5, joined: false, power: Power::Creator },
                    Other { user: 3, joined: true, power: Power::Level(150) },
                    Other { user: 1, joined: true, power: Power::Creator },
                    Other { user: 2, joined: true, power: Power::Creator },
                    Other { user: 5, joined: false, power: Power::Creator },
                ],
                ..old
            };
            &&& spec_creators(old, true, 5) == seq![2u64]
            &&& spec_creators(old, false, 5) == Seq::<u64>::empty()
            &&& spec_creators(new, true, 5) == seq![5u64, 2]
            &&& spec_creators(new, false, 5) == Seq::<u64>::empty()
        }),
{
    reveal_with_fuel(spec_creators, 6);
    let none = Seq::<u64>::empty();
    assert(none.push(2) =~= seq![2u64]);
    assert(seq![2u64][0] == 2);
    assert(none.push(5) =~= seq![5u64]);
    assert(seq![5u64].push(2) =~= seq![5u64, 2]);
    assert(seq![5u64, 2][0] == 5);
}

/// UP-5 to UP-8 in literal terms, for all of the contract of [`upgrade_step`]:
/// why a wish is refused, what the user is asked and when they are not.
pub proof fn lemma_up5_why_it_is_refused(room: u64, given: UpgradeFacts)
    ensures
        ({
            let (facts, wish) = (given.facts, given.wish);
            let answer = spec_upgrade_step(room, given);
            let may = facts.own.joined && !facts.replaced && (facts.own.power matches Power::Level(
                level,
            ) ==> level >= facts.needed);
            // The version is offered, at this place.
            let offered = |k: int|
                0 <= k < facts.available.len() && facts.available[k].text == wish.version
                    && spec_offered(facts.version, facts.available, k);
            &&& answer == UpgradeStepModel::Refuse(Refusal::NotInRoom) <==> !facts.own.joined
            &&& answer == UpgradeStepModel::Refuse(Refusal::Replaced) <==> facts.own.joined
                && facts.replaced
            &&& answer == UpgradeStepModel::Refuse(Refusal::Level(facts.needed))
                <==> facts.own.joined && !facts.replaced && (facts.own.power matches Power::Level(
                level,
            ) && level < facts.needed)
            &&& answer matches UpgradeStepModel::Refuse(Refusal::Level(level)) ==> level
                == facts.needed
            &&& answer == UpgradeStepModel::Refuse(Refusal::Version) <==> may && forall|k: int|
                !#[trigger] offered(k)
            &&& answer matches UpgradeStepModel::Refuse(Refusal::Creator(user)) ==> may && exists|
                k: int,
                i: int,
            |
                {
                    let people = spec_creators(
                        facts,
                        facts.available[k].creators,
                        facts.people.len(),
                    );
                    &&& #[trigger] offered(k)
                    &&& 0 <= i < wish.creators.len()
                    &&& #[trigger] wish.creators[i] == user
                    &&& !people.contains(user)
                    &&& forall|j: int| 0 <= j < i ==> people.contains(#[trigger] wish.creators[j])
                }
            &&& !(answer is Refuse) <==> may && exists|k: int|
                {
                    &&& #[trigger] offered(k)
                    &&& forall|i: int|
                        0 <= i < wish.creators.len() ==> spec_creators(
                            facts,
                            facts.available[k].creators,
                            facts.people.len(),
                        ).contains(#[trigger] wish.creators[i])
                }
        }),
{
    let (facts, wish) = (given.facts, given.wish);
    let offered = |k: int|
        0 <= k < facts.available.len() && facts.available[k].text == wish.version && spec_offered(
            facts.version,
            facts.available,
            k,
        );
    lemma_first(facts.available, wish.version);
    if let Some(version) = spec_wanted(facts, wish.version) {
        let k = spec_first(facts.available, wish.version)->0;
        assert(offered(k));
        assert(forall|other: int| #[trigger] offered(other) ==> other == k);
        lemma_outsider(spec_creators(facts, version.creators, facts.people.len()), wish.creators);
    } else {
        assert(forall|k: int| !#[trigger] offered(k));
    }
}

/// UP-6. What the question says, whatever was agreed to: each of its sentences
/// by what is so in the room now.
pub proof fn lemma_up6_what_is_asked(room: u64, given: UpgradeFacts, k: int)
    requires
        0 <= k < given.facts.available.len(),
        given.facts.available[k].text == given.wish.version,
        forall|j: int|
            0 <= j < k ==> (#[trigger] given.facts.available[j]).text != given.wish.version,
    ensures
        ({
            let (facts, wish) = (given.facts, given.wish);
            let version = facts.available[k];
            spec_upgrade_step(room, given) matches UpgradeStepModel::Ask(question) ==> {
                &&& question.room == room
                &&& question.account == facts.me
                &&& question.version == wish.version
                &&& question.unstable <==> !version.stable
                &&& question.others == facts.others
                &&& question.shut <==> facts.others != 0 && (facts.join is Knock
                    || facts.join is Restricted || facts.join is KnockRestricted
                    || facts.join is Invite || facts.join is Private || facts.join is Other)
                &&& question.encrypted <==> facts.encrypted
                &&& question.unlimited <==> version.creators
                &&& question.creators.no_duplicates()
                &&& forall|user: u64| #[trigger]
                    question.creators.contains(user) <==> wish.creators.contains(user)
                &&& question.creators.len() > 0 ==> question.unlimited
            }
        }),
{
    let (facts, wish) = (given.facts, given.wish);
    lemma_first(facts.available, wish.version);
    lemma_each_once(wish.creators);
    if spec_upgrade_step(room, given) is Ask {
        let people = spec_creators(facts, facts.available[k].creators, facts.people.len());
        lemma_creators(facts, facts.available[k].creators, facts.people.len());
        lemma_outsider(people, wish.creators);
        if spec_each_once(wish.creators).len() > 0 {
            let user = spec_each_once(wish.creators)[0];
            assert(spec_each_once(wish.creators).contains(user));
            assert(wish.creators.contains(user));
            assert(people.contains(user));
        }
    }
}

/// UP-6 and UP-7. Nothing is done unasked, a yes to what is asked is enough, and
/// a yes to anything else is none, sentence by sentence. Only how many others
/// there are may have changed, if there were some and are some.
pub proof fn lemma_up7_which_yes_counts(room: u64, given: UpgradeFacts, shown: QuestionModel)
    ensures
        ({
            let unasked = UpgradeFacts { agreed: None, ..given };
            let answered = UpgradeFacts { agreed: Some(shown), ..given };
            let first = spec_upgrade_step(room, unasked);
            &&& first is Refuse || first is Ask
            &&& first is Refuse ==> spec_upgrade_step(room, answered) == first
            &&& first matches UpgradeStepModel::Ask(question) ==> {
                let same = {
                    &&& shown.room == room
                    &&& shown.account == question.account
                    &&& shown.version == question.version
                    &&& shown.unstable == question.unstable
                    &&& shown.shut == question.shut
                    &&& shown.encrypted == question.encrypted
                    &&& shown.unlimited == question.unlimited
                    &&& shown.creators == question.creators
                    &&& shown.others == question.others || shown.others > 0 && question.others > 0
                };
                &&& same ==> spec_upgrade_step(room, answered) == UpgradeStepModel::Do(
                    UpgradeModel { room, version: question.version, creators: question.creators },
                )
                &&& !same ==> spec_upgrade_step(room, answered) == first
            }
        }),
{
}

/// UP-8. What a permit stands for: the account is in the room and has the level,
/// the room is not replaced, the version is one that is known and newer, who is
/// to be a creator can be, and the user agreed to all of it.
pub proof fn lemma_up8_what_a_permit_stands_for(given: UpgradeFacts, upgrade: UpgradeModel)
    requires
        spec_upgrade_allowed(given, upgrade),
    ensures
        ({
            let facts = given.facts;
            &&& facts.own.joined && !facts.replaced
            &&& facts.own.power matches Power::Level(level) ==> level >= facts.needed
            &&& upgrade.version == given.wish.version
            &&& upgrade.version != facts.version
            &&& upgrade.creators.no_duplicates()
            &&& forall|user: u64| #[trigger]
                upgrade.creators.contains(user) ==> given.wish.creators.contains(user) && user
                    != facts.me && exists|i: int|
                    0 <= i < facts.people.len() && (#[trigger] facts.people[i]).user == user && (
                    facts.people[i].power is Creator || facts.people[i].joined)
            &&& exists|k: int|
                {
                    &&& 0 <= k < facts.available.len()
                    &&& (#[trigger] facts.available[k]).text == upgrade.version
                    &&& facts.available[k].known
                    &&& upgrade.creators.len() > 0 ==> facts.available[k].creators
                }
            &&& given.agreed matches Some(shown) && shown.room == upgrade.room && shown.account
                == facts.me && shown.version == upgrade.version && shown.creators
                == upgrade.creators && (shown.others == 0 <==> facts.others == 0)
        }),
{
    let (facts, wish) = (given.facts, given.wish);
    lemma_first(facts.available, wish.version);
    let k = spec_first(facts.available, wish.version)->0;
    lemma_up1_what_is_offered(facts.version, facts.available, k);
    lemma_each_once(wish.creators);
    let people = spec_creators(facts, facts.available[k].creators, facts.people.len());
    lemma_creators(facts, facts.available[k].creators, facts.people.len());
    lemma_outsider(people, wish.creators);
    assert forall|user: u64| #[trigger] upgrade.creators.contains(user) implies people.contains(
        user,
    ) by {
        assert(wish.creators.contains(user));
    }
    if upgrade.creators.len() > 0 {
        assert(upgrade.creators.contains(upgrade.creators[0]));
    }
    assert(facts.available[k].text == upgrade.version);
}

/// What the wish for version 12, with these people as creators, leads to in the
/// example's room, which is number 7, after this was agreed to.
pub open spec fn spec_example_step(
    creators: Seq<u64>,
    agreed: Option<QuestionModel>,
) -> UpgradeStepModel {
    spec_upgrade_step(
        7,
        UpgradeFacts {
            facts: spec_example_room(),
            wish: WishModel { version: seq![0x31u8, 0x32u8], creators },
            agreed,
        },
    )
}

/// What is asked there, with room, number of others and creators as given.
pub open spec fn spec_example_question(
    room: u64,
    others: u64,
    creators: Seq<u64>,
) -> QuestionModel {
    QuestionModel {
        room,
        account: 1,
        version: seq![0x31u8, 0x32u8],
        unstable: false,
        others,
        shut: others > 0,
        encrypted: true,
        unlimited: true,
        creators,
    }
}

/// UP-5 to UP-8, in the example's room. The account wants version 12 with person
/// 2 as a creator. It is asked, and only with that very question in hand may it
/// go on. Person 3 can't be a creator.
pub proof fn lemma_up6_in_values()
    ensures
        ({
            let two = seq![2u64];
            let ask = UpgradeStepModel::Ask(spec_example_question(7, 2, two));
            let done = UpgradeStepModel::Do(
                UpgradeModel { room: 7, version: seq![0x31u8, 0x32u8], creators: two },
            );
            &&& spec_example_step(two, None) == ask
            &&& spec_example_step(two, Some(spec_example_question(7, 2, two))) == done
            &&& spec_example_step(two, Some(spec_example_question(7, 30, two))) == done
            &&& spec_example_step(two, Some(spec_example_question(7, 0, two))) == ask
            &&& spec_example_step(two, Some(spec_example_question(8, 2, two))) == ask
            &&& spec_example_step(two, Some(spec_example_question(7, 2, Seq::empty()))) == ask
            &&& spec_example_step(seq![2u64, 3], Some(spec_example_question(7, 2, two)))
                == UpgradeStepModel::Refuse(Refusal::Creator(3))
        }),
{
    let facts = spec_example_room();
    let all = facts.available;
    let (now, new) = (seq![0x31u8, 0x31u8], seq![0x31u8, 0x32u8]);
    lemma_up1_numbers_in_values();
    lemma_up4_in_values();
    assert(spec_value(seq![0x31u8, 0x31u8]) == 11) by (compute_only);
    assert(now[0] == 0x31 && now[1] == 0x31 && new[1] == 0x32);
    assert(spec_number(now) == Some(11nat));
    lemma_first(all, new);
    assert(all[0].text == new);
    assert(spec_wanted(facts, new) == Some(all[0]));
    let two = seq![2u64];
    let people = spec_creators(facts, true, facts.people.len());
    assert(people == two);
    assert(two[0] == 2);
    assert(people.contains(2));
    assert(!people.contains(3));
    lemma_each_once(two);
    lemma_outsider(people, two);
    let more = seq![2u64, 3];
    assert(more[0] == 2 && more[1] == 3);
    lemma_outsider(people, more);
    assert(two.len() != Seq::<u64>::empty().len());
}

/// UP-10. Whatever the lists are and whatever others do to them between two
/// requests, no request of this takes both rooms out of a space: the old one
/// goes only while the new one is there. And nothing is put into a space that
/// the old room is not in.
pub proof fn lemma_up10_never_takes_both_out(old_listed: bool, new_listed: bool, may: bool)
    ensures
        ({
            let (old, new) = spec_placed(
                spec_place_step(old_listed, new_listed, may),
                old_listed,
                new_listed,
            );
            &&& old_listed || new_listed ==> old || new
            &&& !old_listed ==> !old && new == new_listed
            &&& new_listed ==> new
            &&& !may ==> old == old_listed && new == new_listed
        }),
{
}

/// UP-10. From a space that has the old room alone: after one request both are
/// there, after two only the new one, and then it stays so. At no point is
/// neither.
pub proof fn lemma_up10_the_way_of_a_room(n: nat)
    ensures
        ({
            let (old, new) = spec_placed_after(true, false, n);
            &&& old || new
            &&& n == 0 ==> old && !new
            &&& n == 1 ==> old && new
            &&& n >= 2 ==> !old && new
        }),
        n >= 2 ==> spec_place_step(
            spec_placed_after(true, false, n).0,
            spec_placed_after(true, false, n).1,
            true,
        ) == PlaceStep::Done,
    decreases n,
{
    if n > 0 {
        lemma_up10_the_way_of_a_room((n - 1) as nat);
    }
}

/// UP-11. What the line promises is what [`upgrade_step`] does: no wish goes
/// through without "Upgrade" there, and with it every offered version does, as
/// far as the question.
pub proof fn lemma_up11_the_line_keeps_its_word(
    room: u64,
    given: UpgradeFacts,
    in_new_room: bool,
    newer: bool,
    at: int,
)
    requires
        newer <==> exists|k: int| #[trigger]
            spec_offered(given.facts.version, given.facts.available, k),
    ensures
        ({
            let facts = given.facts;
            let line = spec_line(facts.own, facts.needed, facts.replaced, in_new_room, Some(newer));
            &&& !(spec_upgrade_step(room, given) is Refuse) ==> line == Line::Upgrade
            &&& line == Line::Upgrade && spec_offered(facts.version, facts.available, at) ==> !(
            spec_upgrade_step(
                room,
                UpgradeFacts {
                    wish: WishModel { version: facts.available[at].text, creators: Seq::empty() },
                    ..given
                },
            ) is Refuse)
        }),
{
    let facts = given.facts;
    if let Some(version) = spec_wanted(facts, given.wish.version) {
        assert(spec_offered(
            facts.version,
            facts.available,
            spec_first(facts.available, given.wish.version)->0,
        ));
    }
}

/// UP-11, in the words of D1266: what an account with level 50 sees in a room
/// that asks for 100. Nothing before the room is replaced, and "Bring the others
/// along" after it, once it is in the new one.
pub proof fn lemma_up11_in_values()
    ensures
        ({
            let low = Own { joined: true, power: Power::Level(50) };
            let high = Own { joined: true, power: Power::Level(100) };
            let gone = Own { joined: false, power: Power::Creator };
            &&& spec_line(low, 100, false, false, Some(true)) == Line::Nothing(Why::Level(100))
            &&& spec_line(low, 100, true, false, Some(true)) == Line::Nothing(Why::NotInNewRoom)
            &&& spec_line(low, 100, true, true, None) == Line::BringAlong
            &&& spec_line(high, 100, false, false, Some(true)) == Line::Upgrade
            &&& spec_line(high, 100, false, false, Some(false)) == Line::Nothing(Why::Newest)
            &&& spec_line(high, 100, false, false, None) == Line::Nothing(Why::NotRead)
            &&& spec_line(high, 100, true, true, Some(true)) == Line::BringAlong
            &&& spec_line(gone, 100, true, true, Some(true)) == Line::Nothing(Why::NotInRoom)
        }),
{
}

} // verus!
#[cfg(test)]
mod tests {
    use super::*;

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
    fn offered_names(
        now: &str,
        default: &str,
        available: &[Version],
    ) -> (Vec<String>, Option<String>) {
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
        let names =
            |list: &[&str]| -> Vec<String> { list.iter().map(ToString::to_string).collect() };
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
        assert_eq!(creators_offer(&facts, false).people, []);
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
}
