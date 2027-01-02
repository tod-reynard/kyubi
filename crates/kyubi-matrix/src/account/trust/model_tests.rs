// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Random tests of `kyubi_core::own_master` and `kyubi_core::trust_chain`
//! (components 238 and 239 of verification.md, OI-1 to OI-8 and GV-1 to
//! GV-11), of `same_emoji` (KV-26) and of [`super::signed`], which hands the
//! core its signatures (D77).
//!
//! Written by neither Verus role, from D1414, D1415, D1417, the plan, the
//! prose of the three components, and the public types, signatures and doc
//! comments.
//!
//! The keys and signatures are real, and vodozemac makes them, where the code
//! under test has `aws-lc-rs`. The model checks no signature. It keeps who
//! signed which words ([`Signature::over`]), and a signature holds where the
//! object still says those very words. From the signatures that hold it
//! follows the keys from one to the next, as sets, and answers in the words
//! of the design. A key is its number in [`pool`] there, and a user or a
//! device its place in a list.
//!
//! Where the prose is silent or says two things, a comment that starts with
//! "Silent" names the reading taken.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Debug;
use std::sync::LazyLock;

use kyubi_core::key_verification::same_emoji;
use kyubi_core::own_master::{
    Arrival, Came, Comparison, Held as Private, Key, NamedKey, OwnFacts, OwnMaster, OwnRefusal,
    Verdict, came, only_key, own_master, to_keep, verdict,
};
use kyubi_core::person::SendTo;
use kyubi_core::trust_chain::{
    Checked, GiveRefusal, Heard, Owner, Payload, Recipient, Says, Sender, back_up, give,
    person_verified, sender,
};
use matrix_sdk_base::crypto::vodozemac::{
    Curve25519PublicKey, Curve25519SecretKey, Ed25519SecretKey, base64_encode,
};
use proptest::collection::vec;
use proptest::option;
use proptest::prelude::*;
use proptest::sample::{Index, select};
use proptest::test_runner::{RngSeed, TestRunner};
use serde_json::{Map, Value, json};

use super::signed::{Held, Signed, bytes, key, opens_as, signs_as, spelled};

/// The seed of every random test, so that each run tries the same cases.
const SEED: u64 = 238;

/// Runs `check` on `cases` random values.
fn random<S: Strategy>(
    cases: u32,
    strategy: S,
    check: impl Fn(S::Value) -> Result<(), TestCaseError>,
) {
    let config = ProptestConfig {
        cases,
        rng_seed: RngSeed::Fixed(SEED),
        failure_persistence: None,
        ..ProptestConfig::default()
    };
    if let Err(error) = TestRunner::new(config).run(&strategy, check) {
        panic!("{error}");
    }
}

/// How often each answer came to each question, so that a test that hardly
/// sees one fails.
#[derive(Default)]
struct Tally(RefCell<BTreeMap<[&'static str; 3], usize>>);

impl Tally {
    fn count(&self, kind: [&'static str; 3]) {
        *self.0.borrow_mut().entry(kind).or_default() += 1;
    }

    /// Each of `kinds` came up at least `least` times.
    fn saw(&self, least: usize, kinds: impl IntoIterator<Item = [&'static str; 3]>) {
        let seen = self.0.borrow();
        for kind in kinds {
            let times = seen.get(&kind).copied().unwrap_or_default();
            assert!(times >= least, "{kind:?} came {times} times, of {seen:#?}");
        }
    }
}

// Who and what there is.

/// The users. The first is the account's own.
const USERS: [&str; 3] = ["@hana:hs.test", "@hina:hs.test", "@hana:hs2.test"];
const ME: usize = 0;

/// The IDs of devices, which two users may share.
const DEVICES: [&str; 3] = ["KITSUNE", "KITSUNO", "KITSUN"];

/// A key, by its number in [`pool`].
type K = usize;

const fn master_key(user: usize, which: usize) -> K {
    user * 8 + which
}

const fn self_signing_key(user: usize, which: usize) -> K {
    user * 8 + 2 + which
}

const fn user_signing_key(user: usize, which: usize) -> K {
    user * 8 + 4 + which
}

const fn device_key(user: usize, which: usize) -> K {
    user * 8 + 6 + which
}

/// The Ed25519 keys: four kinds of two for each user, and two of a stranger.
const SIGNERS: usize = USERS.len() * 8 + 2;

const fn agreement_key(user: usize, which: usize) -> K {
    SIGNERS + user * 2 + which
}

const fn backup_key(which: usize) -> K {
    SIGNERS + USERS.len() * 2 + which
}

/// All keys with a private half.
const REAL: usize = SIGNERS + USERS.len() * 2 + 2;

/// A key that differs from a real one in one bit of one of its four words.
/// Nobody has its private half.
const fn twin(of: K, word: usize) -> K {
    REAL + of * 4 + word
}

struct Pair {
    public: [u8; 32],
    /// The public key as the core takes it.
    key: Key,
    /// The private half in Base64, none for a twin.
    private: Option<String>,
}

fn seed(number: K) -> [u8; 32] {
    let number = u8::try_from(number).expect("there are few keys");
    std::array::from_fn(|at| number.wrapping_mul(31).wrapping_add(at.to_le_bytes()[0]))
}

fn pool() -> &'static [Pair] {
    static POOL: LazyLock<Vec<Pair>> = LazyLock::new(|| {
        let mut all: Vec<Pair> = (0..REAL)
            .map(|number| {
                let seed = seed(number);
                let public = if number < SIGNERS {
                    *Ed25519SecretKey::from_slice(&seed).public_key().as_bytes()
                } else {
                    let private = Curve25519SecretKey::from_slice(&seed);
                    Curve25519PublicKey::from(&private).to_bytes()
                };
                Pair {
                    public,
                    key: words(public),
                    private: Some(base64_encode(seed)),
                }
            })
            .collect();
        for (of, word) in (0..REAL).flat_map(|of| (0..4).map(move |word| (of, word))) {
            let mut public = all[of].public;
            public[word * 8 + (of % 8)] ^= 1;
            assert_eq!(all.len(), twin(of, word), "the twins stand in order");
            all.push(Pair {
                public,
                key: words(public),
                private: None,
            });
        }
        all
    });
    &POOL
}

fn spell(number: K) -> String {
    base64_encode(pool()[number].public)
}

fn core_key(number: K) -> Key {
    pool()[number].key
}

/// A key as the core takes it: four numbers of eight bytes, the first bytes
/// first and big-endian.
fn words(bytes: [u8; 32]) -> Key {
    let word = |at: usize| {
        bytes[at * 8..at * 8 + 8]
            .iter()
            .fold(0, |word, byte| word << 8 | u64::from(*byte))
    };
    Key {
        a: word(0),
        b: word(1),
        c: word(2),
        d: word(3),
    }
}

/// The number of a key the code under test gave back.
fn number(key: Key) -> K {
    static NUMBERS: LazyLock<HashMap<[u64; 4], K>> = LazyLock::new(|| {
        let numbered = (0..pool().len()).map(|number| {
            let Key { a, b, c, d } = core_key(number);
            ([a, b, c, d], number)
        });
        let numbers: HashMap<_, _> = numbered.collect();
        assert_eq!(numbers.len(), pool().len(), "no key is there twice");
        numbers
    });
    let Key { a, b, c, d } = key;
    *NUMBERS
        .get(&[a, b, c, d])
        .expect("only keys of the pool are about")
}

// Signed objects, and who signed them.

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Master,
    SelfSigning,
    UserSigning,
    Device,
    Backup,
}

impl Kind {
    fn usage(self) -> &'static str {
        match self {
            Self::Master => "master",
            Self::SelfSigning => "self_signing",
            Self::UserSigning => "user_signing",
            Self::Device | Self::Backup => "none",
        }
    }
}

/// The name of an entry of `keys`.
#[derive(Clone, Debug, PartialEq)]
enum Name {
    Of(K),
    /// The same key, in Base64 with padding.
    Padded(K),
    /// The name of a key of another algorithm.
    Foreign(K),
    /// No key.
    Word,
}

impl Name {
    fn text(&self) -> String {
        match self {
            Self::Of(key) => format!("ed25519:{}", spell(*key)),
            Self::Padded(key) => format!("ed25519:{}=", spell(*key)),
            Self::Foreign(key) => format!("curve25519:{}", spell(*key)),
            Self::Word => "ed25519:tail".to_owned(),
        }
    }

    fn spells(&self) -> Option<K> {
        match self {
            Self::Of(key) | Self::Padded(key) => Some(*key),
            Self::Foreign(_) | Self::Word => None,
        }
    }
}

/// An entry of the `keys` of a cross-signing key. Without a key its value is
/// something else.
type Entry = (Name, Option<K>);

/// What an object says under its signatures.
#[derive(Clone, Debug, PartialEq)]
struct Words {
    kind: Kind,
    user: Option<usize>,
    device: usize,
    /// The device that the names of a device's keys have in them.
    keys_of: usize,
    usage: Vec<Kind>,
    entries: Vec<Entry>,
    /// A device's Ed25519 key.
    signing: K,
    /// A device's Curve25519 key, and a backup's.
    agreement: K,
    /// A field that nobody knows.
    note: Option<u8>,
}

/// The one key of a cross-signing key: its only entry, under its own name
/// (OI-1).
fn one_key(entries: &[Entry]) -> Option<K> {
    match entries {
        [(name, Some(key))] if name.spells() == Some(*key) => Some(*key),
        _ => None,
    }
}

impl Words {
    fn json(&self) -> Map<String, Value> {
        let mut words = match self.kind {
            Kind::Master | Kind::SelfSigning | Kind::UserSigning => {
                let usage: Vec<_> = self.usage.iter().map(|kind| kind.usage()).collect();
                let keys: Map<_, _> = self
                    .entries
                    .iter()
                    .map(|(name, key)| {
                        let key = key.map_or_else(|| "not a key".to_owned(), spell);
                        (name.text(), Value::String(key))
                    })
                    .collect();
                json!({ "usage": usage, "keys": keys })
            }
            Kind::Device => {
                let of = DEVICES[self.keys_of];
                json!({
                    "algorithms": ["m.olm.v1.curve25519-aes-sha2", "m.megolm.v1.aes-sha2"],
                    "device_id": DEVICES[self.device],
                    "keys": {
                        (format!("ed25519:{of}")): spell(self.signing),
                        (format!("curve25519:{of}")): spell(self.agreement),
                    },
                })
            }
            Kind::Backup => json!({ "public_key": spell(self.agreement) }),
        };
        let words = words.as_object_mut().expect("each is an object");
        if let Some(user) = self.user
            && self.kind != Kind::Backup
        {
            words.insert("user_id".to_owned(), USERS[user].into());
        }
        if let Some(note) = self.note {
            words.insert("note".to_owned(), note.into());
        }
        words.clone()
    }

    /// The `keys` as those of a cross-signing key for `kind`. None of them
    /// counts where it is for something else, or has an entry without a key.
    fn cross_signing(&self, kind: Kind) -> &[Entry] {
        let whole = self.entries.iter().all(|(_, key)| key.is_some());
        if self.usage.contains(&kind) && whole {
            &self.entries
        } else {
            &[]
        }
    }

    /// What a signature on these words says, where they are taken for a
    /// `kind`.
    fn fact(&self, kind: Kind) -> Option<Fact> {
        let one = one_key(self.cross_signing(kind));
        match kind {
            Kind::Master => Some(Fact::Master(self.user?, one?)),
            Kind::SelfSigning => Some(Fact::SelfSigning(self.user?, one?)),
            Kind::UserSigning => Some(Fact::UserSigning(self.user?, one?)),
            Kind::Device => {
                (self.kind == kind && self.keys_of == self.device).then_some(Fact::Device {
                    user: self.user?,
                    device: self.device,
                    signing: self.signing,
                    agreement: self.agreement,
                })
            }
            Kind::Backup => (self.kind == kind).then_some(Fact::Backup(self.agreement)),
        }
    }
}

/// Canonical JSON, for the few kinds of values that are used here.
fn canonical(value: &Value) -> String {
    match value {
        Value::Object(fields) => {
            let sorted: BTreeMap<_, _> = fields.iter().collect();
            let fields: Vec<_> = sorted
                .into_iter()
                .map(|(name, value)| format!("\"{name}\":{}", canonical(value)))
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(items) => {
            let items: Vec<_> = items.iter().map(canonical).collect();
            format!("[{}]", items.join(","))
        }
        other => other.to_string(),
    }
}

/// A signature: who really made it and over what, and what is written beside
/// it.
#[derive(Clone, Debug)]
struct Signature {
    by: K,
    over: Words,
    /// The user it stands under.
    user: usize,
    /// The key it stands under.
    named: K,
    /// Whether a bit of it was changed afterwards.
    bent: bool,
}

#[derive(Clone, Debug)]
struct Object {
    words: Words,
    signatures: Vec<Signature>,
    /// Whether it has something under `unsigned`.
    unsigned: bool,
}

impl Object {
    fn json(&self) -> Value {
        let mut whole = self.words.json();
        let mut signatures = BTreeMap::<&str, BTreeMap<String, String>>::new();
        for signature in &self.signatures {
            let private = Ed25519SecretKey::from_slice(&seed(signature.by));
            let over = canonical(&Value::Object(signature.over.json()));
            let mut made = private.sign(over.as_bytes()).to_bytes();
            if signature.bent {
                made[7] ^= 4;
            }
            signatures
                .entry(USERS[signature.user])
                .or_default()
                .insert(Name::Of(signature.named).text(), base64_encode(made));
        }
        whole.insert("signatures".to_owned(), json!(signatures));
        if self.unsigned {
            whole.insert("unsigned".to_owned(), json!({ "age": 7 }));
        }
        Value::Object(whole)
    }

    fn read(&self) -> Signed {
        Signed::read(&self.json()).expect("it is an object of canonical JSON")
    }

    /// Whether `by`, as a key of `user`, signed what the object says now.
    fn holds(&self, user: usize, by: K) -> bool {
        self.signatures.iter().any(|signature| {
            signature.user == user
                && signature.named == by
                && signature.by == by
                && !signature.bent
                && signature.over.json() == self.words.json()
        })
    }
}

// The world: what is made at random.

/// A change to what an object says. It does nothing to an object that has no
/// such thing.
#[derive(Clone, Debug)]
enum Edit {
    User(Option<usize>),
    Device(usize),
    /// Another device in the names of the keys.
    KeysOf(usize),
    Usage(Vec<Kind>),
    Add(Name, Option<K>),
    Rename(Name),
    /// The keys of the first two entries change places.
    Cross,
    Empty,
    /// Another first key, under its own name.
    Key(K),
    Agreement(K),
    Note(u8),
}

impl Words {
    fn edit(&mut self, edit: Edit) {
        match edit {
            Edit::User(user) => self.user = user,
            Edit::Device(device) => self.device = device,
            Edit::KeysOf(device) => self.keys_of = device,
            Edit::Usage(usage) => self.usage = usage,
            Edit::Add(name, key) => {
                let text = name.text();
                if self.entries.iter().all(|(there, _)| there.text() != text) {
                    self.entries.push((name, key));
                }
            }
            Edit::Rename(name) => {
                if let [(first, _)] = self.entries.as_mut_slice() {
                    *first = name;
                }
            }
            Edit::Cross => {
                if let [(_, first), (_, second), ..] = self.entries.as_mut_slice() {
                    std::mem::swap(first, second);
                }
            }
            Edit::Empty => self.entries.clear(),
            Edit::Key(key) => {
                self.signing = key;
                if let [entry] = self.entries.as_mut_slice() {
                    *entry = (Name::Of(key), Some(key));
                }
            }
            Edit::Agreement(key) => self.agreement = key,
            Edit::Note(note) => self.note = Some(note),
        }
    }
}

/// What happens to an object once it says what it was meant to say.
#[derive(Clone, Debug)]
enum Step {
    /// `by` signs it, and the signature is put under `user` and `named`.
    Sign {
        by: K,
        user: usize,
        named: K,
    },
    Edit(Edit),
    /// A bit of the last signature changes.
    Bend,
    Unsigned,
}

impl Object {
    fn step(&mut self, step: Step) {
        match step {
            Step::Sign { by, user, named } => {
                // A name stands there once: the later signature replaces the
                // earlier.
                self.signatures
                    .retain(|there| (there.user, there.named) != (user, named));
                self.signatures.push(Signature {
                    by,
                    over: self.words.clone(),
                    user,
                    named,
                    bent: false,
                });
            }
            Step::Edit(edit) => self.words.edit(edit),
            Step::Bend => {
                if let Some(last) = self.signatures.last_mut() {
                    last.bent = true;
                }
            }
            Step::Unsigned => self.unsigned = true,
        }
    }
}

fn a_user() -> impl Strategy<Value = usize> {
    0..USERS.len()
}

/// An Ed25519 key that somebody can sign with.
fn a_signer() -> impl Strategy<Value = K> {
    0..SIGNERS
}

/// Any key. One in three differs from another by a bit.
fn a_key() -> impl Strategy<Value = K> {
    prop_oneof![2 => 0..REAL, 1 => (0..SIGNERS, 0_usize..4).prop_map(|(of, word)| twin(of, word))]
}

fn a_name() -> impl Strategy<Value = Name> {
    prop_oneof![
        4 => a_key().prop_map(Name::Of),
        1 => a_key().prop_map(Name::Padded),
        1 => a_key().prop_map(Name::Foreign),
        1 => Just(Name::Word),
    ]
}

fn an_edit() -> impl Strategy<Value = Edit> {
    let usages = [Kind::Master, Kind::SelfSigning, Kind::UserSigning];
    prop_oneof![
        3 => option::weighted(0.8, a_user()).prop_map(Edit::User),
        2 => (0..DEVICES.len()).prop_map(Edit::Device),
        1 => (0..DEVICES.len()).prop_map(Edit::KeysOf),
        2 => vec(select(usages.to_vec()), 0..3).prop_map(Edit::Usage),
        2 => a_key().prop_map(|key| Edit::Add(Name::Of(key), Some(key))),
        2 => (a_name(), option::weighted(0.8, a_key()))
            .prop_map(|(name, key)| Edit::Add(name, key)),
        2 => a_name().prop_map(Edit::Rename),
        1 => Just(Edit::Cross),
        1 => Just(Edit::Empty),
        3 => a_key().prop_map(Edit::Key),
        2 => a_key().prop_map(Edit::Agreement),
        1 => (0_u8..3).prop_map(Edit::Note),
    ]
}

/// Mostly nothing, and else one or two of `what`.
fn seldom<T: Clone + Debug + 'static>(
    what: impl Strategy<Value = T> + 'static,
) -> impl Strategy<Value = Vec<T>> {
    prop_oneof![11 => Just(Vec::new()), 1 => vec(what, 1..3)]
}

/// Mostly the first of two.
fn mostly_first() -> impl Strategy<Value = usize> {
    prop_oneof![5 => Just(0), 1 => Just(1)]
}

fn a_step() -> impl Strategy<Value = Step> {
    prop_oneof![
        4 => an_edit().prop_map(Step::Edit),
        2 => (a_signer(), a_user(), option::of(a_key())).prop_map(|(by, user, named)| {
            Step::Sign { by, user, named: named.unwrap_or(by) }
        }),
        1 => Just(Step::Bend),
        1 => Just(Step::Unsigned),
    ]
}

/// How an object gets the signature it should have.
#[derive(Clone, Debug)]
enum Signing {
    Right,
    /// Somebody else makes it, under the right name.
    Forged(K),
    /// Another key makes it, under its own name.
    By(K),
    /// The right key makes it, under another user's name.
    Under(usize),
    /// The right key makes it, under another key's name.
    Named(K),
    Nobody,
}

/// Who is asked about an object's signatures.
#[derive(Clone, Debug)]
enum Ask {
    /// The one that should have signed it.
    Right,
    /// The one that stands beside one of its signatures.
    Written(Index),
    Any(usize, K),
    /// The right one, but the object is taken for another kind.
    As(Kind),
}

/// An object where it is looked for: as one of `kind`, and of `user`.
#[derive(Clone, Debug)]
struct Place {
    kind: Kind,
    user: usize,
    object: Object,
    /// The user and the key that should have signed it.
    right: (usize, K),
    asks: Vec<Ask>,
}

fn a_place(kind: Kind, user: usize, at: usize) -> impl Strategy<Value = Place> {
    let signing = prop_oneof![
        24 => Just(Signing::Right),
        1 => a_signer().prop_map(Signing::Forged),
        1 => a_signer().prop_map(Signing::By),
        1 => a_user().prop_map(Signing::Under),
        1 => a_key().prop_map(Signing::Named),
        1 => Just(Signing::Nobody),
    ];
    let more = prop_oneof![
        any::<Index>().prop_map(Ask::Written),
        (a_user(), a_key()).prop_map(|(user, key)| Ask::Any(user, key)),
        select(vec![
            Kind::Master,
            Kind::SelfSigning,
            Kind::UserSigning,
            Kind::Device,
            Kind::Backup
        ])
        .prop_map(Ask::As),
    ];
    (
        (mostly_first(), mostly_first()),
        // Another user's name has a chance of its own: it is what a planted
        // key comes under.
        option::weighted(0.08, a_user()),
        seldom(an_edit()),
        signing,
        seldom(a_step()),
        prop_oneof![1 => Just(0_usize), 17 => Just(1), 2 => Just(2)],
        seldom(more),
    )
        .prop_map(
            move |((which, signer), names, edits, signing, steps, times, more)| {
                let own = match kind {
                    Kind::Master => master_key(user, which),
                    Kind::SelfSigning => self_signing_key(user, which),
                    Kind::UserSigning => user_signing_key(user, which),
                    Kind::Device | Kind::Backup => device_key(user, at),
                };
                let right = match kind {
                    Kind::Master => (ME, user_signing_key(ME, signer)),
                    Kind::SelfSigning | Kind::UserSigning | Kind::Backup => {
                        (user, master_key(user, signer))
                    }
                    Kind::Device => (user, self_signing_key(user, signer)),
                };
                let mut words = Words {
                    kind,
                    user: Some(names.unwrap_or(user)),
                    device: at,
                    keys_of: at,
                    usage: Vec::new(),
                    entries: Vec::new(),
                    signing: own,
                    agreement: agreement_key(user, at % 2),
                    note: None,
                };
                match kind {
                    Kind::Device => {}
                    Kind::Backup => words.agreement = backup_key(which),
                    Kind::Master | Kind::SelfSigning | Kind::UserSigning => {
                        words.usage.push(kind);
                        words.entries.push((Name::Of(own), Some(own)));
                    }
                }
                for edit in edits {
                    words.edit(edit);
                }
                let mut object = Object {
                    words,
                    signatures: Vec::new(),
                    unsigned: false,
                };
                let (under, named) = right;
                let sign = |by, user, named| Some(Step::Sign { by, user, named });
                let signed = match signing {
                    Signing::Right => sign(named, under, named),
                    Signing::Forged(by) => sign(by, under, named),
                    Signing::By(by) => sign(by, under, by),
                    Signing::Under(user) => sign(named, user, named),
                    Signing::Named(name) => sign(named, under, name),
                    Signing::Nobody => None,
                };
                for step in signed.into_iter().chain(steps) {
                    object.step(step);
                }
                let mut asks = vec![Ask::Right; times];
                asks.extend(more);
                Place {
                    kind,
                    user,
                    object,
                    right,
                    asks,
                }
            },
        )
}

/// A change to the list of signatures that held, which makes it say what
/// nobody signed. Kyubi never does that; the core still has to read it as it
/// stands.
#[derive(Clone, Debug)]
enum Slip {
    LeftOut(Index),
    Twice(Index),
    /// Two signatures change their makers.
    Crossed(Index, Index),
}

/// A device as somebody else might have it.
#[derive(Clone, Debug)]
enum Stray {
    User(usize),
    Device(usize),
    Signing(K),
    SigningTwin(usize),
    Agreement(K),
    AgreementTwin(usize),
}

#[derive(Clone, Debug)]
struct World {
    places: Vec<Place>,
    slips: Vec<Slip>,
    strays: Vec<(Index, Stray)>,
    evidence: Evidence,
}

fn a_world() -> impl Strategy<Value = World> {
    let mut places = Vec::new();
    for user in 0..USERS.len() {
        let mut some = |kind, count| {
            for at in 0..count {
                let place = a_place(kind, user, at);
                let there = if at == 0 { 0.95 } else { 0.4 };
                places.push(option::weighted(there, place).boxed());
            }
        };
        some(Kind::Master, 2);
        some(Kind::SelfSigning, 2);
        some(Kind::UserSigning, if user == ME { 2 } else { 1 });
        some(Kind::Device, if user == ME { 2 } else { 1 });
        some(Kind::Backup, if user == ME { 2 } else { 0 });
    }
    let places = places
        .prop_map(|places| places.into_iter().flatten().collect::<Vec<_>>())
        .prop_shuffle();
    let slip = prop_oneof![
        any::<Index>().prop_map(Slip::LeftOut),
        any::<Index>().prop_map(Slip::Twice),
        any::<(Index, Index)>().prop_map(|(one, other)| Slip::Crossed(one, other)),
    ];
    let stray = prop_oneof![
        a_user().prop_map(Stray::User),
        (0..DEVICES.len()).prop_map(Stray::Device),
        a_key().prop_map(Stray::Signing),
        (0_usize..4).prop_map(Stray::SigningTwin),
        a_key().prop_map(Stray::Agreement),
        (0_usize..4).prop_map(Stray::AgreementTwin),
    ];
    let evidence = prop_oneof![
        6 => Just(Evidence {
            me: ME,
            kept: Some(Which::This),
            held: None,
            compared: None,
        }),
        1 => an_evidence(),
    ];
    (
        places,
        seldom(slip),
        vec((any::<Index>(), stray), 1..3),
        evidence,
    )
        .prop_map(|(places, slips, strays, evidence)| World {
            places,
            slips,
            strays,
            evidence,
        })
}

// The own master key (OI-1 to OI-5).

/// A key beside an identity: the identity's own first key, or another.
#[derive(Clone, Copy, Debug)]
enum Which {
    This,
    Other(K),
}

/// What the user saw of the emoji that were confirmed.
#[derive(Clone, Debug)]
enum Seen {
    Same,
    Nothing,
    Changed(Index),
    Shorter,
    Longer(u8),
    Turned,
}

/// Which keys a comparison covered.
#[derive(Clone, Debug)]
enum Covered {
    Nothing,
    /// Whatever the identity has.
    Same,
    One(Which),
    /// One, under another's name.
    Misnamed(Which, K),
    Several(Which, K),
}

#[derive(Clone, Debug)]
struct Emoji {
    with: usize,
    confirmed: Vec<u8>,
    seen: Seen,
    covered: Covered,
}

/// What speaks for an identity.
#[derive(Clone, Debug)]
struct Evidence {
    me: usize,
    kept: Option<Which>,
    held: Option<(Which, How)>,
    compared: Option<Emoji>,
}

/// [`Came`], which cannot be printed.
#[derive(Clone, Copy, Debug, PartialEq)]
enum How {
    Made,
    Recovered,
    Found,
    Sent,
}

const EVERY_HOW: [How; 4] = [How::Made, How::Recovered, How::Found, How::Sent];

impl How {
    fn core(self) -> Came {
        match self {
            Self::Made => Came::Made,
            Self::Recovered => Came::Recovered,
            Self::Found => Came::Found,
            Self::Sent => Came::Sent,
        }
    }

    fn said(self) -> &'static str {
        match self {
            Self::Made => "made",
            Self::Recovered => "recovered",
            Self::Found => "found",
            Self::Sent => "sent",
        }
    }
}

impl From<Came> for How {
    fn from(came: Came) -> Self {
        match came {
            Came::Made => Self::Made,
            Came::Recovered => Self::Recovered,
            Came::Found => Self::Found,
            Came::Sent => Self::Sent,
        }
    }
}

fn a_which() -> impl Strategy<Value = Which> {
    prop_oneof![3 => Just(Which::This), 1 => a_key().prop_map(Which::Other)]
}

fn emoji() -> impl Strategy<Value = Vec<u8>> {
    prop_oneof![9 => vec(0_u8..64, 7), 1 => vec(0_u8..3, 0..4)]
}

fn a_sight() -> impl Strategy<Value = Seen> {
    prop_oneof![
        8 => Just(Seen::Same),
        1 => Just(Seen::Nothing),
        1 => any::<Index>().prop_map(Seen::Changed),
        1 => Just(Seen::Shorter),
        1 => (0_u8..64).prop_map(Seen::Longer),
        1 => Just(Seen::Turned),
    ]
}

fn an_evidence() -> impl Strategy<Value = Evidence> {
    let covered = prop_oneof![
        1 => Just(Covered::Nothing),
        3 => Just(Covered::Same),
        2 => a_which().prop_map(Covered::One),
        1 => (a_which(), a_key()).prop_map(|(key, name)| Covered::Misnamed(key, name)),
        1 => (a_which(), a_key()).prop_map(|(one, other)| Covered::Several(one, other)),
    ];
    let compared = (
        prop_oneof![5 => Just(ME), 1 => a_user()],
        emoji(),
        a_sight(),
        covered,
    )
        .prop_map(|(with, confirmed, seen, covered)| Emoji {
            with,
            confirmed,
            seen,
            covered,
        });
    (
        prop_oneof![9 => Just(ME), 1 => a_user()],
        option::weighted(0.3, a_which()),
        option::of((a_which(), select(EVERY_HOW.to_vec()))),
        option::of(compared),
    )
        .prop_map(|(me, kept, held, compared)| Evidence {
            me,
            kept,
            held,
            compared,
        })
}

impl Seen {
    fn of(&self, confirmed: &[u8]) -> Vec<u8> {
        let mut shown = confirmed.to_vec();
        match self {
            Self::Same => {}
            Self::Nothing => shown.clear(),
            Self::Changed(at) => {
                if !shown.is_empty() {
                    let at = at.index(shown.len());
                    shown[at] ^= 1;
                }
            }
            Self::Shorter => {
                shown.pop();
            }
            Self::Longer(more) => shown.push(*more),
            Self::Turned => shown.reverse(),
        }
        shown
    }
}

/// An entry of `keys` with the key its name spells.
type Named = (Option<K>, K);

fn named(entries: &[Entry]) -> Vec<Named> {
    let entry = |(name, key): &Entry| Some((name.spells(), (*key)?));
    entries.iter().filter_map(entry).collect()
}

fn only(keys: &[Named]) -> Option<K> {
    match keys {
        [(Some(name), key)] if name == key => Some(*key),
        _ => None,
    }
}

fn core_keys(keys: &[Named]) -> Vec<NamedKey> {
    let entry = |&(name, key): &Named| NamedKey {
        name: name.map(core_key),
        key: core_key(key),
    };
    keys.iter().map(entry).collect()
}

/// A comparison, with its keys as numbers.
#[derive(Clone, Debug)]
struct Seal {
    with: usize,
    shown: Vec<u8>,
    confirmed: Vec<u8>,
    covered: Vec<Named>,
}

/// An identity and what speaks for it, with its keys as numbers.
#[derive(Clone, Debug)]
struct Claim {
    me: usize,
    of: Option<usize>,
    keys: Vec<Named>,
    kept: Option<K>,
    held: Option<(K, How)>,
    compared: Option<Seal>,
}

impl Evidence {
    /// What it says of the identity whose master key is in `words`.
    fn of(&self, words: &Words) -> Claim {
        let keys = named(words.cross_signing(Kind::Master));
        let this = keys.first().map_or(master_key(ME, 0), |&(_, key)| key);
        let key = |which: Which| match which {
            Which::This => this,
            Which::Other(key) => key,
        };
        Claim {
            me: self.me,
            of: words.user,
            kept: self.kept.map(key),
            held: self.held.map(|(which, came)| (key(which), came)),
            compared: self.compared.as_ref().map(|emoji| Seal {
                with: emoji.with,
                shown: emoji.seen.of(&emoji.confirmed),
                confirmed: emoji.confirmed.clone(),
                covered: match emoji.covered {
                    Covered::Nothing => Vec::new(),
                    Covered::Same => keys.clone(),
                    Covered::One(one) => vec![(Some(key(one)), key(one))],
                    Covered::Misnamed(one, name) => vec![(Some(name), key(one))],
                    Covered::Several(one, other) => {
                        vec![(Some(key(one)), key(one)), (Some(other), other)]
                    }
                },
            }),
            keys,
        }
    }
}

/// KV-26.
fn agreed(shown: &[u8], confirmed: &[u8]) -> bool {
    let same = |(one, other)| one == other;
    !shown.is_empty() && shown.len() == confirmed.len() && shown.iter().zip(confirmed).all(same)
}

impl Claim {
    /// The keys that something speaks for (OI-2 to OI-4).
    fn spoken_for(&self) -> BTreeSet<K> {
        let private = self.held.filter(|(_, came)| match came {
            How::Made | How::Recovered => true,
            How::Found => self.kept.is_none(),
            How::Sent => false,
        });
        let compared = self
            .compared
            .as_ref()
            .filter(|seal| seal.with == self.me && agreed(&seal.shown, &seal.confirmed));
        self.kept
            .into_iter()
            .chain(private.map(|(key, _)| key))
            .chain(compared.and_then(|seal| only(&seal.covered)))
            .collect()
    }

    fn expected(&self) -> Result<K, &'static str> {
        if self.of != Some(self.me) {
            return Err("somebody else's");
        }
        let key = only(&self.keys).ok_or("not one key")?;
        let spoken_for = self.spoken_for();
        if spoken_for.contains(&key) {
            return Ok(key);
        }
        if let Some(seal) = &self.compared {
            if seal.with != self.me {
                return Err("a comparison with somebody else");
            }
            if !agreed(&seal.shown, &seal.confirmed) {
                return Err("other emoji");
            }
        }
        if !spoken_for.is_empty() {
            return Err("evidence for another key");
        }
        // Silent: what is said of a private key that was sent and gives
        // another key than this. "Only a key that was sent" is taken for one
        // that would speak for this key if it had come in another way.
        if matches!(self.held, Some((gives, How::Sent)) if gives == key) {
            return Err("only sent");
        }
        Err("nothing")
    }

    fn answer(&self) -> Result<OwnMaster, &'static str> {
        let keys = core_keys(&self.keys);
        let covered = self.compared.as_ref().map(|seal| core_keys(&seal.covered));
        let compared = self.compared.as_ref().zip(covered.as_ref());
        own_master(OwnFacts {
            me: USERS[self.me],
            of: self.of.map_or("", |of| USERS[of]),
            keys: &keys,
            kept: self.kept.map(core_key),
            held: self.held.map(|(gives, came)| Private {
                gives: derived(gives),
                came: came.core(),
            }),
            compared: compared.map(|(seal, covered)| Comparison {
                with: USERS[seal.with],
                shown: &seal.shown,
                confirmed: &seal.confirmed,
                covered,
            }),
        })
        .map_err(|refusal| match refusal {
            OwnRefusal::OtherUser => "somebody else's",
            OwnRefusal::NotOneKey => "not one key",
            OwnRefusal::OtherPerson => "a comparison with somebody else",
            OwnRefusal::OtherComparison => "other emoji",
            OwnRefusal::OtherKey => "evidence for another key",
            OwnRefusal::OnlySent => "only sent",
            OwnRefusal::NoEvidence => "nothing",
        })
    }
}

/// The public key as the shell derives it from the private one. A twin has
/// none and is given as it is.
fn derived(number: K) -> Key {
    let pair = &pool()[number];
    let Some(private) = &pair.private else {
        return core_key(number);
    };
    let public = if number < SIGNERS {
        signs_as(private)
    } else {
        opens_as(private)
    };
    public.expect("a private key gives a public one")
}

/// The key of a token, for each user that might ask for it.
fn asked_for(own: Option<&OwnMaster>) -> Vec<Option<K>> {
    let ask = |user: &&str| own.and_then(|own| own.key_for(user)).map(number);
    USERS.iter().map(ask).collect()
}

#[test]
fn an_own_master_key_has_something_that_speaks_for_it() {
    let tally = Tally::default();
    let identity = (prop_oneof![9 => Just(ME), 1 => a_user()], seldom(a_step()))
        .prop_flat_map(|(user, steps)| (a_place(Kind::Master, user, 0), Just(steps)));
    let kept = option::of(a_which());
    random(
        6000,
        (identity, an_evidence(), kept),
        |((place, steps), evidence, kept)| {
            let mut object = place.object;
            for step in steps {
                object.step(step);
            }
            let read = object.read().cross_signing_keys("master");
            let mut claim = evidence.of(&object.words);
            prop_assert_eq!(read.len(), claim.keys.len(), "{:?}", object);
            let only_one = only(&claim.keys);
            prop_assert!(only_key(&read).map(number) == only_one, "{:?}", object);
            // In the order that the shell gives them.
            claim.keys = read
                .iter()
                .map(|entry| (entry.name.map(number), number(entry.key)))
                .collect();
            let (mut there, mut expected) = (
                claim.keys.clone(),
                named(object.words.cross_signing(Kind::Master)),
            );
            there.sort_unstable();
            expected.sort_unstable();
            prop_assert_eq!(there, expected);

            let answer = claim.answer();
            let expected = claim.expected();
            let reason = answer.as_ref().err().copied();
            prop_assert_eq!(reason, expected.err(), "{:?}", claim);
            tally.count(["own", "", reason.unwrap_or("yes")]);
            let for_me = |user| expected.ok().filter(|_| user == claim.me);
            let for_each: Vec<_> = (0..USERS.len()).map(for_me).collect();
            prop_assert_eq!(asked_for(answer.as_ref().ok()), for_each, "{:?}", claim);

            let (Ok(own), Ok(key)) = (&answer, expected) else {
                return Ok(());
            };
            let kept = kept.map(|which| match which {
                Which::This => key,
                Which::Other(other) => other,
            });
            for (user, name) in USERS.iter().enumerate() {
                let write = to_keep(own, name, kept.map(core_key)).map(number);
                let wanted = (user == claim.me && kept != Some(key)).then_some(key);
                prop_assert_eq!(write, wanted, "{:?}, kept {:?}", claim, kept);
                tally.count([
                    "to keep",
                    if user == claim.me {
                        "mine"
                    } else {
                        "another's"
                    },
                    yes(write.is_some()),
                ]);
            }
            Ok(())
        },
    );
    let own = [
        "yes",
        "somebody else's",
        "not one key",
        "a comparison with somebody else",
        "other emoji",
        "evidence for another key",
        "only sent",
        "nothing",
    ];
    tally.saw(50, own.map(|answer| ["own", "", answer]));
    tally.saw(
        50,
        [
            ["to keep", "mine", "yes"],
            ["to keep", "mine", "no"],
            ["to keep", "another's", "no"],
        ],
    );
}

fn yes(yes: bool) -> &'static str {
    if yes { "yes" } else { "no" }
}

// How a private key came (OI-6), and what a whole life of one account comes
// to.

#[test]
fn how_a_private_key_came_is_told_from_every_arrival() {
    let this = master_key(ME, 0);
    let mut others = vec![master_key(ME, 1)];
    others.extend((0..4).map(|word| twin(this, word)));
    let keys = || others.iter().copied().chain([this]);
    let mut known = vec![None];
    for key in keys() {
        known.extend(EVERY_HOW.map(|how| Some((key, how))));
    }
    for opened in keys().map(Some).chain([None]) {
        for &known in &known {
            for (first_look, with_identity) in
                [(false, false), (false, true), (true, false), (true, true)]
            {
                let answer = came(Arrival {
                    gives: core_key(this),
                    opened: opened.map(core_key),
                    known: known.map(|(key, how)| Private {
                        gives: core_key(key),
                        came: how.core(),
                    }),
                    first_look,
                    with_identity,
                });
                let before = known.filter(|&(key, _)| key == this);
                let new = match (first_look, with_identity) {
                    (true, _) => How::Found,
                    (false, true) => How::Made,
                    (false, false) => How::Sent,
                };
                let expected = if opened == Some(this) {
                    How::Recovered
                } else {
                    before.map_or(new, |(_, how)| how)
                };
                assert_eq!(
                    How::from(answer),
                    expected,
                    "opened {opened:?}, known {known:?}, first look {first_look}, with the identity {with_identity}",
                );
            }
        }
    }
}

/// What happens to an account's own keys.
#[derive(Clone, Debug)]
enum Event {
    /// matrix-sdk stores a private master key.
    Stored {
        key: usize,
        /// What the recovery key has just opened.
        opened: Option<usize>,
        with_identity: bool,
    },
    /// Kyubi looks at the identity that matrix-sdk has.
    Look {
        keys: Vec<usize>,
        compared: Option<(usize, bool)>,
    },
}

/// The model keeps the history and reads each answer off it, where the code
/// under test keeps a note of the last arrival.
#[test]
fn a_private_key_stays_what_it_was_when_it_first_came() {
    const KEYS: [K; 3] = [
        master_key(ME, 0),
        master_key(ME, 1),
        twin(master_key(ME, 0), 2),
    ];
    let tally = Tally::default();
    let a_choice = || prop_oneof![4 => Just(0_usize), 2 => Just(1), 1 => Just(2)];
    let event = prop_oneof![
        3 => (a_choice(), option::weighted(0.25, a_choice()), prop::bool::weighted(0.3))
            .prop_map(|(key, opened, with_identity)| Event::Stored { key, opened, with_identity }),
        2 => (
            prop_oneof![9 => vec(a_choice(), 1), 1 => vec(a_choice(), 0..3)],
            option::weighted(0.2, (a_choice(), prop::bool::weighted(0.8))),
        )
            .prop_map(|(keys, compared)| Event::Look { keys, compared }),
    ];
    random(
        3000,
        (any::<bool>(), vec(event, 1..10)),
        |(known_before, events)| {
            let mut note: Option<Private> = None;
            let mut kept: Option<Key> = None;
            // The arrivals so far: the key, whether the recovery key opened this
            // very one, whether it was the first look, and the identity.
            let mut arrivals: Vec<(K, bool, bool, bool)> = Vec::new();
            let mut on_record: Option<K> = None;
            for (at, event) in events.iter().enumerate() {
                let first_look = at == 0 && !known_before;
                match event {
                    Event::Stored {
                        key,
                        opened,
                        with_identity,
                    } => {
                        let gives = core_key(KEYS[*key]);
                        let how = came(Arrival {
                            gives,
                            opened: opened.map(|opened| core_key(KEYS[opened])),
                            known: note,
                            first_look,
                            with_identity: *with_identity,
                        });
                        note = Some(Private { gives, came: how });
                        arrivals.push((
                            KEYS[*key],
                            *opened == Some(*key),
                            first_look,
                            *with_identity,
                        ));
                    }
                    Event::Look { keys, compared } => {
                        let shown: Vec<u8> = (0..7).collect();
                        let private = arrivals.last().map(|&(key, ..)| {
                            let stay = arrivals.iter().rev().take_while(|there| there.0 == key);
                            let stay: Vec<_> = stay.collect();
                            let &&(_, _, first_look, with_identity) =
                                stay.last().expect("the last arrival is one of them");
                            let came = if stay.iter().any(|there| there.1) {
                                How::Recovered
                            } else if first_look {
                                How::Found
                            } else if with_identity {
                                How::Made
                            } else {
                                How::Sent
                            };
                            (key, came)
                        });
                        prop_assert_eq!(
                            note.map(|note| (number(note.gives), How::from(note.came))),
                            private,
                            "{:?}",
                            events
                        );
                        let claim = Claim {
                            me: ME,
                            of: Some(ME),
                            keys: keys
                                .iter()
                                .map(|&key| (Some(KEYS[key]), KEYS[key]))
                                .collect(),
                            kept: on_record,
                            held: private,
                            compared: compared.map(|(key, same)| Seal {
                                with: ME,
                                shown: if same { shown.clone() } else { vec![9; 7] },
                                confirmed: shown,
                                covered: vec![(Some(KEYS[key]), KEYS[key])],
                            }),
                        };
                        prop_assert_eq!(kept.map(number), on_record, "{:?}", events);
                        let answer = claim.answer();
                        let expected = claim.expected();
                        prop_assert_eq!(
                            answer.as_ref().err().copied(),
                            expected.err(),
                            "{:?}",
                            events
                        );
                        tally.count([
                            "life",
                            private.map_or("none", |(_, how)| how.said()),
                            expected.err().unwrap_or("yes"),
                        ]);
                        if let Ok(own) = answer
                            && let Some(write) = to_keep(&own, USERS[ME], kept)
                        {
                            kept = Some(write);
                        }
                        if let Ok(key) = expected {
                            on_record = Some(key);
                        }
                    }
                }
            }
            Ok(())
        },
    );
    for how in EVERY_HOW.map(How::said) {
        tally.saw(
            20,
            [
                ["life", how, "yes"],
                ["life", how, "evidence for another key"],
            ],
        );
    }
    tally.saw(
        20,
        [["life", "sent", "only sent"], ["life", "sent", "nothing"]],
    );
}

#[test]
fn two_answers_make_one() {
    let told = |verdict| match verdict {
        Verdict::Trusted => "trusted",
        Verdict::NotTrusted => "not trusted",
        Verdict::Disagree => "they disagree",
    };
    assert_eq!(told(verdict(true, true)), "trusted");
    assert_eq!(told(verdict(true, false)), "they disagree");
    assert_eq!(told(verdict(false, true)), "not trusted");
    assert_eq!(told(verdict(false, false)), "not trusted");
}

#[test]
fn a_yes_goes_to_the_emoji_that_were_seen() {
    let tally = Tally::default();
    random(4000, (emoji(), a_sight()), |(confirmed, seen)| {
        let shown = seen.of(&confirmed);
        let expected = agreed(&shown, &confirmed);
        prop_assert_eq!(same_emoji(&shown, &confirmed), expected);
        tally.count([
            "emoji",
            if shown.is_empty() { "nothing" } else { "some" },
            yes(expected),
        ]);
        Ok(())
    });
    tally.saw(
        50,
        [
            ["emoji", "some", "yes"],
            ["emoji", "some", "no"],
            ["emoji", "nothing", "no"],
        ],
    );
}

// What hangs from a master key (GV-1 to GV-11).

/// What a signature that held says.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fact {
    Master(usize, K),
    SelfSigning(usize, K),
    UserSigning(usize, K),
    Device {
        user: usize,
        device: usize,
        signing: K,
        agreement: K,
    },
    Backup(K),
}

/// A signature that held: who made it, and what it says.
type Edge = (K, Fact);

/// An entry of the list for the core, as the model has it.
fn edge(checked: &Checked<'_>) -> Edge {
    let place = |all: &[&str], text: &str| {
        let found = all.iter().position(|there| *there == text);
        found.expect("only the world's names are about")
    };
    let fact = match checked.says {
        Says::SelfSigning { user, key } => Fact::SelfSigning(place(&USERS, user), number(key)),
        Says::UserSigning { user, key } => Fact::UserSigning(place(&USERS, user), number(key)),
        Says::Master { user, key } => Fact::Master(place(&USERS, user), number(key)),
        Says::Device {
            user,
            device,
            signing,
            agreement,
        } => Fact::Device {
            user: place(&USERS, user),
            device: place(&DEVICES, device),
            signing: number(signing),
            agreement: number(agreement),
        },
        Says::Backup { key } => Fact::Backup(number(key)),
    };
    (number(checked.by), fact)
}

/// A device, by its keys.
#[derive(Clone, Copy, Debug)]
struct Device {
    user: usize,
    id: usize,
    signing: K,
    agreement: K,
}

/// What a message is that is about to go to a device, and what is known of
/// the device's owner.
#[derive(Clone, Copy, Debug)]
struct Question {
    own: Option<K>,
    payload: &'static str,
    send_to: &'static str,
    to: Device,
    blocked: bool,
    master: Option<K>,
    verified_as: Option<K>,
}

/// Who really signed what.
#[derive(Debug, Default)]
struct Graph(Vec<Edge>);

impl Graph {
    /// The keys that one of `by` signed as what `hop` looks for.
    fn follow(&self, by: &BTreeSet<K>, hop: impl Fn(Fact) -> Option<K>) -> BTreeSet<K> {
        self.0
            .iter()
            .filter(|(maker, _)| by.contains(maker))
            .filter_map(|&(_, fact)| hop(fact))
            .collect()
    }

    /// The devices that `master` leads to as `user`'s (GV-1).
    fn devices(&self, master: Option<K>, user: usize) -> Vec<Device> {
        let signers = self.follow(&master.into_iter().collect(), |fact| match fact {
            Fact::SelfSigning(of, key) if of == user => Some(key),
            _ => None,
        });
        let device = |&(by, fact): &Edge| match fact {
            Fact::Device {
                user: of,
                device: id,
                signing,
                agreement,
            } if of == user && signers.contains(&by) => Some(Device {
                user,
                id,
                signing,
                agreement,
            }),
            _ => None,
        };
        self.0.iter().filter_map(device).collect()
    }

    /// Whether the account of the own master key `own` has verified `person`
    /// under `master` (GV-2).
    fn verified(&self, own: Option<K>, person: usize, master: Option<K>) -> bool {
        let signers = self.follow(&own.into_iter().collect(), |fact| match fact {
            Fact::UserSigning(ME, key) => Some(key),
            _ => None,
        });
        let people = self.follow(&signers, |fact| match fact {
            Fact::Master(of, key) if of == person => Some(key),
            _ => None,
        });
        master.is_some_and(|master| people.contains(&master))
    }

    /// GV-3 to GV-8, each refusal the first that holds.
    fn given(&self, asked: Question) -> &'static str {
        let Question {
            own,
            payload,
            send_to,
            to,
            blocked,
            master,
            verified_as,
        } = asked;
        // GV-3.
        match payload {
            "nothing" => return "yes",
            "unknown" => return "no rule",
            _ if blocked => return "blocked",
            _ => {}
        }
        let others = to.user != ME;
        let verified = self.verified(own, to.user, master);
        // GV-7, before what `all-devices` gives and before the question of an
        // own master key. Silent: somebody verified whose identity has no one
        // key now. The words on a person without an identity would give them
        // what `all-devices` gives, and *not signed* for the rest. The core
        // takes none for another key than the one they were verified under,
        // which is the stricter reading, and so does this.
        let (broken, lapsed) = match verified_as {
            Some(then) if others && !verified => (master != Some(then), master == Some(then)),
            _ => (false, false),
        };
        if broken {
            return "the owner changed";
        }
        // GV-4.
        if payload == "room key" && send_to == "all-devices" {
            return "yes";
        }
        // GV-5.
        if own.is_none() {
            return "no own master key";
        }
        // GV-6.
        if others && matches!(payload, "whole key" | "secret") {
            return "not an own device";
        }
        // A person without an identity is given nothing else, and the reason is
        // *not signed*.
        if others && master.is_none() {
            return "not signed";
        }
        if lapsed {
            return "the owner changed";
        }
        // GV-5 and GV-8.
        let root = if others { master } else { own };
        let led_to = self.devices(root, to.user).iter().any(|device| {
            (device.id, device.signing, device.agreement) == (to.id, to.signing, to.agreement)
        });
        if !led_to {
            return "not signed";
        }
        if others && send_to == "verified-devices" && !verified {
            return "not verified";
        }
        "yes"
    }

    /// GV-10 and GV-11.
    fn from(
        &self,
        own: Option<K>,
        (master, verified_as): (Option<K>, Option<K>),
        device: Device,
        first_hand: bool,
    ) -> &'static str {
        let mine = device.user == ME;
        let root = if mine { own } else { master };
        let led_to = self
            .devices(root, device.user)
            .iter()
            .any(|there| (there.signing, there.agreement) == (device.signing, device.agreement));
        if !first_hand || !led_to {
            "unknown"
        } else if mine || self.verified(own, device.user, master) {
            "verified"
        } else if verified_as.is_some() {
            "changed"
        } else {
            "signed"
        }
    }

    /// GV-9.
    fn backed_up(&self, own: Option<K>, key: K, gives: K, opened: Option<K>) -> bool {
        let signed = own.is_some_and(|own| self.0.contains(&(own, Fact::Backup(key))));
        gives == key && (opened == Some(key) || signed)
    }
}

const PAYLOADS: [(Payload, &str); 6] = [
    (Payload::RoomKey, "room key"),
    (Payload::History, "history"),
    (Payload::WholeKey, "whole key"),
    (Payload::Secret, "secret"),
    (Payload::Nothing, "nothing"),
    (Payload::Unknown, "unknown"),
];

const SEND_TO: [(SendTo, &str); 3] = [
    (SendTo::All, "all-devices"),
    (SendTo::CrossSigned, "cross-signed-devices"),
    (SendTo::Verified, "verified-devices"),
];

fn said_given(given: Result<(), GiveRefusal>) -> &'static str {
    match given {
        Ok(()) => "yes",
        Err(GiveRefusal::NoRule) => "no rule",
        Err(GiveRefusal::Blocked) => "blocked",
        Err(GiveRefusal::NoOwnMaster) => "no own master key",
        Err(GiveRefusal::NotOwn) => "not an own device",
        Err(GiveRefusal::OwnerChanged) => "the owner changed",
        Err(GiveRefusal::NotSigned) => "not signed",
        Err(GiveRefusal::NotVerified) => "not verified",
    }
}

fn said_sender(sender: Sender) -> &'static str {
    match sender {
        Sender::Verified => "verified",
        Sender::Changed => "changed",
        Sender::Signed => "signed",
        Sender::Unknown => "unknown",
    }
}

impl Place {
    /// Asks the code under test whether `by`, as a key of `user`, signed this
    /// as one of `kind`, and compares what it notes and gives back with who
    /// really did.
    fn ask(
        &self,
        (signed, kind): (&Signed, Kind),
        (user, by): (usize, K),
        held: &mut Held,
        graph: &mut Graph,
    ) -> Result<(), TestCaseError> {
        let fact = self.object.words.fact(kind);
        let holds = self.object.holds(user, by);
        let (name, maker) = (USERS[user], core_key(by));
        let back = match kind {
            Kind::Master => {
                held.master(name, maker, signed);
                None
            }
            Kind::SelfSigning => held.self_signing(name, maker, signed),
            Kind::UserSigning => held.user_signing(name, maker, signed),
            Kind::Device => {
                held.device(name, maker, signed);
                None
            }
            Kind::Backup => held.backup(name, Some(maker), signed),
        };
        // Silent: an object that names another user gives its key back too. The
        // core sees the user it names, and nothing hangs from it.
        let expected = match fact {
            Some(Fact::SelfSigning(_, key) | Fact::UserSigning(_, key)) if holds => Some(key),
            Some(Fact::Backup(key)) => Some(key),
            _ => None,
        };
        prop_assert_eq!(
            back.map(number),
            expected,
            "{:?} {:?} {:?}",
            kind,
            (user, by),
            self
        );
        if let Some(fact) = fact
            && holds
        {
            graph.0.push((by, fact));
        }
        Ok(())
    }
}

/// Asks about every object of `world` as its `asks` say.
fn gather(world: &World, tally: &Tally) -> Result<(Held, Graph), TestCaseError> {
    let mut held = Held::default();
    let mut graph = Graph::default();
    for place in &world.places {
        let signed = place.object.read();
        for ask in &place.asks {
            let (kind, by) = match ask {
                Ask::Right => (place.kind, place.right),
                Ask::Written(which) => {
                    let signatures = &place.object.signatures;
                    if signatures.is_empty() {
                        continue;
                    }
                    let one = which.get(signatures);
                    (place.kind, (one.user, one.named))
                }
                Ask::Any(user, key) => (place.kind, (*user, *key)),
                Ask::As(kind) => (*kind, place.right),
            };
            let before = graph.0.len();
            place.ask((&signed, kind), by, &mut held, &mut graph)?;
            tally.count(["signature", kind.usage(), yes(graph.0.len() > before)]);
        }
        if place.kind == Kind::Backup {
            let back = held.backup(USERS[ME], None, &signed).map(number);
            prop_assert_eq!(back, Some(place.object.words.agreement));
        }
    }
    let there: Vec<_> = held.checked().iter().map(edge).collect();
    prop_assert_eq!(&there, &graph.0, "{:?}", world);
    Ok((held, graph))
}

impl World {
    /// The devices that the objects name, and a few that differ from one in
    /// one thing.
    fn devices(&self) -> Vec<Device> {
        let mut all: Vec<_> = self
            .places
            .iter()
            .filter(|place| place.kind == Kind::Device)
            .map(|place| {
                let words = &place.object.words;
                Device {
                    user: words.user.unwrap_or(place.user),
                    id: words.device,
                    signing: words.signing,
                    agreement: words.agreement,
                }
            })
            .collect();
        if all.is_empty() {
            return all;
        }
        let bent = |of: K, word| if of < REAL { twin(of, word) } else { of };
        for (which, stray) in &self.strays {
            let mut device = *which.get(&all);
            match *stray {
                Stray::User(user) => device.user = user,
                Stray::Device(id) => device.id = id,
                Stray::Signing(key) => device.signing = key,
                Stray::SigningTwin(word) => device.signing = bent(device.signing, word),
                Stray::Agreement(key) => device.agreement = key,
                Stray::AgreementTwin(word) => device.agreement = bent(device.agreement, word),
            }
            all.push(device);
        }
        all
    }

    /// The one keys of `user`'s master keys, and none.
    fn masters(&self, user: usize) -> Vec<Option<K>> {
        let masters = self
            .places
            .iter()
            .filter(|place| place.kind == Kind::Master && place.user == user)
            .filter_map(|place| one_key(place.object.words.cross_signing(Kind::Master)));
        let masters: BTreeSet<_> = masters.map(Some).chain([None]).collect();
        masters.into_iter().collect()
    }

    /// The account's own identity: its first master key, and what speaks for
    /// it.
    fn claim(&self) -> Option<Claim> {
        let own = self
            .places
            .iter()
            .find(|place| place.kind == Kind::Master && place.user == ME)?;
        Some(self.evidence.of(&own.object.words))
    }
}

/// The token for an own master key, and the key as the model has it for the
/// account of [`ME`].
type Token = (Option<OwnMaster>, Option<K>);

fn tokens(world: &World) -> Result<Vec<Token>, TestCaseError> {
    let claim = world.claim();
    let own = claim.as_ref().and_then(|claim| claim.answer().ok());
    let key = claim.and_then(|claim| claim.expected().ok().filter(|_| claim.me == ME));
    // The same key, as that of another account of this user's.
    let other = Claim {
        me: 1,
        of: Some(1),
        keys: vec![(Some(master_key(ME, 0)), master_key(ME, 0))],
        kept: Some(master_key(ME, 0)),
        held: None,
        compared: None,
    };
    let other = other.answer().map_err(TestCaseError::fail)?;
    Ok(vec![(own, key), (None, None), (Some(other), None)])
}

#[test]
fn only_what_was_really_signed_is_trusted() {
    let tally = Tally::default();
    random(500, a_world(), |world| {
        let (held, mut graph) = gather(&world, &tally)?;
        let mut checked = held.checked();
        for slip in &world.slips {
            if checked.is_empty() {
                break;
            }
            let count = checked.len();
            match slip {
                Slip::LeftOut(at) => {
                    checked.swap_remove(at.index(count));
                    graph.0.swap_remove(at.index(count));
                }
                Slip::Twice(at) => {
                    checked.push(checked[at.index(count)]);
                    graph.0.push(graph.0[at.index(count)]);
                }
                Slip::Crossed(one, other) => {
                    let (one, other) = (one.index(count), other.index(count));
                    (checked[one].by, checked[other].by) = (checked[other].by, checked[one].by);
                    (graph.0[one].0, graph.0[other].0) = (graph.0[other].0, graph.0[one].0);
                }
            }
        }
        for (at, (token, own)) in tokens(&world)?.iter().enumerate() {
            people(&world, (token, *own), (&checked, &graph), &tally)?;
            // The accounts without an own master key are asked about less.
            let some = if at == 0 { usize::MAX } else { 2 };
            for to in world.devices().into_iter().take(some) {
                device(&world, to, (token, *own), (&checked, &graph), &tally)?;
            }
            backups(&world, (token, *own), (&checked, &graph), &tally)?;
        }
        Ok(())
    });
    for usage in ["master", "self_signing", "user_signing", "none"] {
        tally.saw(
            50,
            [["signature", usage, "yes"], ["signature", usage, "no"]],
        );
    }
    tally.saw(
        50,
        [
            ["person", "another", "yes"],
            ["person", "another", "no"],
            ["person", "mine", "no"],
        ],
    );
    for (payload, mine, others) in [
        ("room key", true, true),
        ("history", true, true),
        ("whole key", true, false),
        ("secret", true, false),
        ("nothing", true, true),
        ("unknown", false, false),
    ] {
        tally.saw(50, mine.then_some([payload, "mine", "yes"]));
        tally.saw(50, others.then_some([payload, "another's", "yes"]));
    }
    for refusal in ["no own master key", "not signed", "blocked"] {
        for payload in ["room key", "history", "whole key", "secret"] {
            tally.saw(50, [[payload, "mine", refusal]]);
        }
    }
    for refusal in [
        "no own master key",
        "the owner changed",
        "not signed",
        "not verified",
        "blocked",
    ] {
        tally.saw(
            50,
            [
                ["room key", "another's", refusal],
                ["history", "another's", refusal],
            ],
        );
    }
    tally.saw(
        50,
        [
            ["unknown", "mine", "no rule"],
            ["unknown", "another's", "no rule"],
        ],
    );
    tally.saw(
        50,
        [
            ["whole key", "another's", "not an own device"],
            ["secret", "another's", "not an own device"],
        ],
    );
    for (_, send_to) in SEND_TO {
        tally.saw(
            50,
            [[send_to, "mine", "yes"], [send_to, "another's", "yes"]],
        );
    }
    tally.saw(
        50,
        ["verified", "changed", "signed", "unknown"].map(|said| ["sender", "another's", said]),
    );
    tally.saw(
        50,
        ["verified", "unknown"].map(|said| ["sender", "mine", said]),
    );
    tally.saw(50, [["backup", "", "yes"], ["backup", "", "no"]]);
}

/// The own master key as the core and as the model have it.
type Own<'a> = (&'a Option<OwnMaster>, Option<K>);

/// The signatures that held, as the core and as the model have them.
type Signatures<'a> = (&'a [Checked<'a>], &'a Graph);

/// GV-2.
fn people(
    world: &World,
    (token, own): Own<'_>,
    (checked, graph): Signatures<'_>,
    tally: &Tally,
) -> Result<(), TestCaseError> {
    for (person, name) in USERS.iter().enumerate() {
        for master in world.masters(person) {
            let answer = person_verified(USERS[ME], token, name, master.map(core_key), checked);
            let expected = graph.verified(own, person, master);
            prop_assert_eq!(
                answer,
                expected,
                "{:?} {:?} {:?} {:?}",
                person,
                master,
                own,
                graph
            );
            let who = if person == ME { "mine" } else { "another" };
            tally.count(["person", who, yes(answer)]);
        }
    }
    Ok(())
}

/// GV-3 to GV-8, GV-10 and GV-11, for one device.
fn device(
    world: &World,
    to: Device,
    (token, own): Own<'_>,
    (checked, graph): Signatures<'_>,
    tally: &Tally,
) -> Result<(), TestCaseError> {
    let masters = world.masters(to.user);
    let who = if to.user == ME { "mine" } else { "another's" };
    let then = [
        None,
        Some(master_key(to.user, 0)),
        Some(master_key(to.user, 1)),
    ];
    for (master, verified_as) in masters.iter().flat_map(|&now| then.map(|then| (now, then))) {
        let owner = Owner {
            master: master.map(core_key),
            verified_as: verified_as.map(core_key),
        };
        for first_hand in [true, false] {
            let heard = Heard {
                from: USERS[to.user],
                signing: core_key(to.signing),
                agreement: core_key(to.agreement),
                first_hand,
            };
            let answer = said_sender(sender(USERS[ME], token, owner, heard, checked));
            let expected = graph.from(own, (master, verified_as), to, first_hand);
            prop_assert_eq!(
                answer,
                expected,
                "{:?} {:?} {:?} {:?} {:?}",
                to,
                own,
                master,
                verified_as,
                graph
            );
            tally.count(["sender", who, answer]);
        }
        for (payload, payload_name) in PAYLOADS {
            for (send_to, send_to_name) in SEND_TO {
                for blocked in [false, true] {
                    let question = Question {
                        own,
                        payload: payload_name,
                        send_to: send_to_name,
                        to,
                        blocked,
                        master,
                        verified_as,
                    };
                    let recipient = Recipient {
                        user: USERS[to.user],
                        device: DEVICES[to.id],
                        signing: core_key(to.signing),
                        agreement: core_key(to.agreement),
                        blocked,
                    };
                    let answer = said_given(give(
                        USERS[ME], token, payload, send_to, recipient, owner, checked,
                    ));
                    prop_assert_eq!(answer, graph.given(question), "{:?} {:?}", question, graph);
                    tally.count([payload_name, who, answer]);
                    if payload_name == "room key" {
                        tally.count([send_to_name, who, answer]);
                    }
                }
            }
        }
    }
    Ok(())
}

/// GV-9.
fn backups(
    world: &World,
    (token, own): Own<'_>,
    (checked, graph): Signatures<'_>,
    tally: &Tally,
) -> Result<(), TestCaseError> {
    let named = world
        .places
        .iter()
        .filter(|place| place.kind == Kind::Backup);
    for key in named.map(|place| place.object.words.agreement) {
        let near = if key < REAL {
            twin(key, key % 4)
        } else {
            key - key % 4
        };
        let others = [backup_key(0), backup_key(1), near, key];
        for gives in others {
            for opened in others.map(Some).into_iter().chain([None]) {
                let answer = back_up(
                    USERS[ME],
                    token,
                    core_key(key),
                    derived(gives),
                    opened.map(derived),
                    checked,
                );
                let expected = graph.backed_up(own, key, gives, opened);
                prop_assert_eq!(
                    answer,
                    expected,
                    "{:?} {:?} {:?} {:?} {:?}",
                    own,
                    key,
                    gives,
                    opened,
                    graph
                );
                tally.count(["backup", "", yes(answer)]);
            }
        }
    }
    Ok(())
}

// What is read from JSON.

#[test]
fn a_key_is_read_from_its_base64_alone() {
    for place in 0..pool().len() {
        let text = spell(place);
        assert_eq!(spelled(&text).map(number), Some(place));
        assert_eq!(spelled(&format!("{text}=")).map(number), Some(place));
        assert_eq!(number(key(pool()[place].public)), place);
        assert_eq!(bytes(core_key(place)), pool()[place].public);
    }
    let long = base64_encode([7; 33]);
    let short = base64_encode([7; 31]);
    for text in ["", "tail", &long, &short, "not Base64!"] {
        assert!(spelled(text).is_none(), "{text}");
        assert!(signs_as(text).is_none(), "{text}");
        assert!(opens_as(text).is_none(), "{text}");
    }
}

#[test]
fn what_is_no_canonical_json_has_no_signatures() {
    for object in [
        json!([]),
        json!("tail"),
        json!(null),
        json!({ "user_id": 0.5 }),
    ] {
        assert!(Signed::read(&object).is_none(), "{object}");
    }
    let bare = Signed::read(&json!({ "signatures": 7 })).expect("it is an object");
    assert!(bare.user().is_none());
    assert_eq!(bare.cross_signing_keys("master").len(), 0);
}
