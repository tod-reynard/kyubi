// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The wish to choose a profile: `kyubi --choose-profile`, from the menu of the
//! taskbar's icon (D1340, D1341).
//!
//! Component 225 of [verification.md](../../../docs/verification.md),
//! properties CP-1 to CP-5.
//!
//! - [`brought`]: what a second start hands to the Kyubi that runs, a link or this
//!   wish, and [`Brought::bytes`]: what it writes for that;
//! - [`launch_or_ask`]: what launch activates where the wish may be there, which is
//!   nothing where it is;
//! - [`on_wish`]: what a Kyubi that runs does about it.
//!
//! The module keeps no state. What a link is stays [`outside_link`]'s to say, and
//! what an ordinary launch does [`profiles`]'.
//!
//! [`outside_link`]: crate::outside_link
//! [`profiles`]: crate::profiles
use crate::layout::ProfileRef;
use crate::outside_link::{OutsideLink, OutsideModel, from_outside};
#[cfg(verus_only)]
use crate::outside_link::{lemma_kl13_what_every_link_is, spec_outside, spec_text, spec_visible};
use crate::profiles::{Launch, Start, Wanted, launch_profile};
#[cfg(verus_only)]
use crate::profiles::{lemma_pf1_launch_in_values, spec_launch};
use crate::settings::bytes_eq;
use vstd::prelude::*;
#[cfg(verus_only)]
use vstd::utf8::{encode_utf8, is_ascii_chars, is_ascii_chars_encode_utf8};

verus! {

/// What a second start writes to the Kyubi that runs for the wish to choose a
/// profile. It is no flag and no command, and nothing stands beside it.
pub const PROFILES: &str = "profiles";

/// What a second start brings, as a spec value.
pub ghost enum BroughtModel {
    /// A link from outside.
    Link {
        /// The link.
        link: OutsideModel,
    },
    /// The wish to choose a profile.
    Profiles,
}

/// CP-1. The bytes of the word `profiles`.
pub open spec fn spec_word() -> Seq<u8> {
    seq![0x70u8, 0x72, 0x6F, 0x66, 0x69, 0x6C, 0x65, 0x73]
}

/// CP-1. What bytes from a second start are: the one word, or a link from outside
/// (KL-13), or nothing that Kyubi takes.
pub closed spec fn spec_brought(given: Seq<u8>) -> Option<BroughtModel> {
    if given == spec_word() {
        Some(BroughtModel::Profiles)
    } else {
        match spec_outside(given) {
            Some(link) => Some(BroughtModel::Link { link }),
            None => None,
        }
    }
}

/// CP-2. The bytes that are written for what a start brings.
pub open spec fn spec_bytes(brought: BroughtModel) -> Seq<u8> {
    match brought {
        BroughtModel::Link { link } => encode_utf8(link.text),
        BroughtModel::Profiles => spec_word(),
    }
}

/// CP-1. What a second start hands to the Kyubi that runs, and there is nothing else
/// that one can. Nothing copies one that is a link.
pub enum Brought {
    /// A link from outside, which is asked about (KL-15).
    Link(OutsideLink),
    /// The wish to choose a profile.
    Profiles,
}

impl View for Brought {
    type V = BroughtModel;

    open spec fn view(&self) -> BroughtModel {
        match self {
            Brought::Link(link) => BroughtModel::Link { link: link@ },
            Brought::Profiles => BroughtModel::Profiles,
        }
    }
}

impl Brought {
    /// What is written to the other end for this.
    ///
    /// - CP-2: [`brought`] reads these bytes as this again. They are the link's own,
    ///   or the word. There is at least one of them and at most 4,096, which is all
    ///   that the other end takes ([`MOST_BYTES`]), and each is a visible ASCII
    ///   character.
    /// - CP-5: the function has no precondition and never panics.
    ///
    /// [`MOST_BYTES`]: crate::outside_link::MOST_BYTES
    pub fn bytes(&self) -> (bytes: &[u8])
        ensures
            bytes@ == spec_bytes(self@),
            spec_brought(bytes@) == Some(self@),
            // CP-2, a second time.
            self is Profiles ==> bytes@ == encode_utf8("profiles"@),
            self matches Brought::Link(link) ==> bytes@ == encode_utf8(link@.text) && spec_outside(
                bytes@,
            ) == Some(link@),
            1 <= bytes@.len() <= 4096 && spec_visible(bytes@),
    {
        proof {
            lemma_cp1_the_word();
        }
        match self {
            Brought::Link(link) => {
                let text = link.text();
                let bytes = text.as_bytes();
                proof {
                    lemma_kl13_what_every_link_is(bytes@);
                    lemma_cp1_every_link_comes_through(bytes@);
                }
                bytes
            },
            Brought::Profiles => PROFILES.as_bytes(),
        }
    }
}

/// Reads what a second start sent, whole and as it came: nothing is trimmed, decoded
/// or folded before.
///
/// - CP-1: it is the wish to choose a profile exactly when the bytes are the word
///   `profiles`, small letters and nothing beside them; a link exactly when
///   [`from_outside`] gives one, and then that one; and nothing in every other case.
///   No bytes are both.
/// - CP-2: what is given back was sent in these bytes and no others.
/// - CP-5: the function has no precondition and never panics.
///
/// [`from_outside`]: crate::outside_link::from_outside
pub fn brought(given: &[u8]) -> (brings: Option<Brought>)
    ensures
        brings is Some <==> spec_brought(given@) is Some,
        brings matches Some(read) ==> spec_brought(given@) == Some(read@) && spec_bytes(read@)
            == given@,
        // What follows does not name the rule.
        brings == Some(Brought::Profiles) <==> given@.len() == 8 && given@[0] == 0x70 && given@[1]
            == 0x72 && given@[2] == 0x6F && given@[3] == 0x66 && given@[4] == 0x69 && given@[5]
            == 0x6C && given@[6] == 0x65 && given@[7] == 0x73,
        brings matches Some(Brought::Link(link)) ==> spec_outside(given@) == Some(link@),
        spec_outside(given@) is Some ==> (brings matches Some(Brought::Link(_))),
{
    proof {
        lemma_cp1_the_word();
        if given@.len() > 0 && given@[0] == 0x70 {
            lemma_cp1_no_link_begins_so(given@);
        }
    }
    if bytes_eq(given, PROFILES.as_bytes()) {
        Some(Brought::Profiles)
    } else {
        proof {
            assert(given@.len() == 8 && given@[0] == 0x70 && given@[1] == 0x72 && given@[2] == 0x6F
                && given@[3] == 0x66 && given@[4] == 0x69 && given@[5] == 0x6C && given@[6] == 0x65
                && given@[7] == 0x73 ==> given@ =~= spec_word());
        }
        Some(Brought::Link(from_outside(given)?))
    }
}

/// CP-3. What launch does where the wish to choose a profile may be there: with it,
/// nothing but ask, and without it what it always does (PF-1).
pub closed spec fn spec_launch_or_ask(
    asked: bool,
    flag: Wanted,
    start: Start,
    last: Wanted,
    default: ProfileRef,
) -> Launch {
    if asked {
        Launch::Ask
    } else {
        spec_launch(flag, start, last, default)
    }
}

/// Decides which profile launch activates. `asked` says that the person wishes to
/// choose one: this start was told so (`--choose-profile`), or a later start was while
/// this one waited for the passphrase, or the Kyubi before this one was locked at the
/// list and nobody had chosen yet. The others are as [`launch_profile`] takes them.
///
/// - CP-3: with the wish the list is shown and nothing is activated, whatever the
///   command line named, the setting says and was shown last. Without it the answer is
///   [`launch_profile`]'s.
/// - CP-5: the function has no precondition and never panics.
///
/// The shell refuses a start whose `--profile` names no profile before this, as soon as
/// it can read which there are, and no wish takes that back.
///
/// [`launch_profile`]: crate::profiles::launch_profile
pub fn launch_or_ask(
    asked: bool,
    flag: Wanted,
    start: Start,
    last: Wanted,
    default: ProfileRef,
) -> (launch: Launch)
    ensures
        launch == spec_launch_or_ask(asked, flag, start, last, default),
        // What follows does not name the rule. With the wish nothing is activated, and
        // nothing is refused.
        asked ==> launch is Ask,
        !asked ==> launch == spec_launch(flag, start, last, default),
        // A profile is activated only without the wish, and where it was named, was
        // shown last or is the first there is.
        launch matches Launch::Activate(p) ==> !asked && {
            ||| flag == Wanted::Known(p)
            ||| flag is Unset && start == Start::Named(Wanted::Known(p))
            ||| flag is Unset && start is Last && last == Wanted::Known(p)
            ||| flag is Unset && start is Last && last is Unset && p == default
        },
        launch is Refuse <==> !asked && flag is Unknown,
{
    if asked {
        Launch::Ask
    } else {
        launch_profile(flag, start, last, default)
    }
}

/// What the window shows when the wish comes.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Showing {
    /// Not the profiles' window yet: the passphrase is asked for, or the start has not
    /// come as far as either. What it shows comes from a launch.
    Locked,
    /// A profile, and the profile switcher is closed.
    Profile,
    /// The switcher, which lists the profiles.
    List {
        /// Whether it is all that the window shows, since no profile is connected. It
        /// makes no difference.
        fills: bool,
    },
    /// The switcher, which asks something of its own, such as what to call a new
    /// profile or whether to delete one.
    Question,
}

/// What is done about the wish to choose a profile.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum OnWish {
    /// The wish waits for the window. It is [`launch_or_ask`]'s `asked`; one that comes
    /// once that has decided is asked about here again when the window shows.
    Waits,
    /// The switcher opens, as it does on `profile::OpenSwitcher` while it is closed.
    Opens,
    /// What the switcher shows stays as it is, with the row that is selected and what
    /// was typed.
    Stays,
}

/// CP-4. What a Kyubi that runs does about the wish.
pub closed spec fn spec_on_wish(showing: Showing) -> OnWish {
    match showing {
        Showing::Locked => OnWish::Waits,
        Showing::Profile => OnWish::Opens,
        Showing::List { .. } | Showing::Question => OnWish::Stays,
    }
}

/// Says what a Kyubi that runs does about the wish to choose a profile, from another
/// start or from `profile::Choose`. Nothing is connected or disconnected for it, and
/// the window comes to the front in every case.
///
/// - CP-4: while the passphrase is asked for, the wish waits. A closed switcher opens.
///   One that is open stays as it is, whether it lists the profiles, in a part of the
///   window or in all of it, or asks something.
/// - CP-5: the function has no precondition and never panics.
pub fn on_wish(showing: Showing) -> (done: OnWish)
    ensures
        done == spec_on_wish(showing),
        // CP-4, a second time, by the answer.
        done is Waits <==> showing is Locked,
        done is Opens <==> showing is Profile,
        done is Stays <==> showing is List || showing is Question,
{
    match showing {
        Showing::Locked => OnWish::Waits,
        Showing::Profile => OnWish::Opens,
        Showing::List { .. } | Showing::Question => OnWish::Stays,
    }
}

/// CP-1, CP-2. The bytes of the word's text are the ones that the rule names.
pub proof fn lemma_cp1_the_word()
    ensures
        PROFILES@ == "profiles"@,
        encode_utf8("profiles"@) == spec_word(),
{
    reveal_strlit("profiles");
    is_ascii_chars_encode_utf8("profiles"@);
    assert(encode_utf8("profiles"@) =~= spec_word());
}

/// CP-1. What begins like the word is no link, whatever follows: a link begins with
/// `m` or `k`, small or not. So the word is no link and no link is the word.
pub proof fn lemma_cp1_no_link_begins_so(given: Seq<u8>)
    requires
        given.len() > 0,
        given[0] == 0x70,
    ensures
        spec_outside(given) is None,
{
    if spec_outside(given) is Some {
        lemma_kl13_what_every_link_is(given);
        assert(spec_text(given)[0] == 0x70u8 as char);
    }
}

/// CP-1. The word brings nothing with it: with anything behind it, such as a
/// profile's name, a second word, a line's end or the word once more, the bytes are
/// nothing that Kyubi takes, and so is a part of the word.
pub proof fn lemma_cp1_the_word_brings_nothing_with_it(more: Seq<u8>, part: int)
    requires
        0 <= part < 8,
    ensures
        more.len() > 0 ==> spec_brought(encode_utf8("profiles"@) + more) is None,
        spec_brought(encode_utf8("profiles"@).take(part)) is None,
{
    lemma_cp1_the_word();
    let longer = spec_word() + more;
    let shorter = spec_word().take(part);
    assert(longer[0] == 0x70);
    lemma_cp1_no_link_begins_so(longer);
    if more.len() > 0 {
        assert(longer.len() != spec_word().len());
    }
    assert(shorter.len() != spec_word().len());
    if part > 0 {
        assert(shorter[0] == 0x70);
        lemma_cp1_no_link_begins_so(shorter);
    } else if spec_outside(shorter) is Some {
        lemma_kl13_what_every_link_is(shorter);
    }
}

// CP-1. A text of ASCII that begins neither like a link nor like the word is nothing
// that Kyubi takes.
proof fn lemma_taken_for_nothing(text: Seq<char>)
    requires
        is_ascii_chars(text),
        text.len() > 0,
        text[0] != 'm' && text[0] != 'M' && text[0] != 'k' && text[0] != 'K' && text[0] != 'p',
    ensures
        spec_brought(encode_utf8(text)) is None,
{
    let given = encode_utf8(text);
    is_ascii_chars_encode_utf8(text);
    assert(text[0] as u8 == given[0]);
    if spec_outside(given) is Some {
        lemma_kl13_what_every_link_is(given);
        assert(spec_text(given)[0] == given[0] as char);
    }
}

/// CP-1, in values. The word; the word in another spelling, with a space before it and
/// as a flag; the flag and the setting's value that say the same elsewhere; a command;
/// a profile's name; nothing at all.
pub proof fn lemma_cp1_in_values()
    ensures
        spec_brought(encode_utf8("profiles"@)) == Some(BroughtModel::Profiles),
        spec_brought(encode_utf8("Profiles"@)) is None,
        spec_brought(encode_utf8("PROFILES"@)) is None,
        spec_brought(encode_utf8(" profiles"@)) is None,
        spec_brought(encode_utf8("--profiles"@)) is None,
        spec_brought(encode_utf8("--choose-profile"@)) is None,
        spec_brought(encode_utf8("ask"@)) is None,
        spec_brought(encode_utf8("quit"@)) is None,
        spec_brought(encode_utf8("default"@)) is None,
        spec_brought(Seq::empty()) is None,
{
    reveal_strlit("Profiles");
    reveal_strlit("PROFILES");
    reveal_strlit(" profiles");
    reveal_strlit("--profiles");
    reveal_strlit("--choose-profile");
    reveal_strlit("ask");
    reveal_strlit("quit");
    reveal_strlit("default");
    lemma_cp1_the_word();
    lemma_taken_for_nothing("Profiles"@);
    lemma_taken_for_nothing("PROFILES"@);
    lemma_taken_for_nothing(" profiles"@);
    lemma_taken_for_nothing("--profiles"@);
    lemma_taken_for_nothing("--choose-profile"@);
    lemma_taken_for_nothing("ask"@);
    lemma_taken_for_nothing("quit"@);
    lemma_taken_for_nothing("default"@);
    lemma_cp1_the_word_brings_nothing_with_it(Seq::empty(), 0);
    assert(spec_word().take(0) =~= Seq::empty());
}

/// CP-1. Every link comes through as the link that it is, and never as the wish.
pub proof fn lemma_cp1_every_link_comes_through(given: Seq<u8>)
    requires
        spec_outside(given) is Some,
    ensures
        spec_brought(given) == Some(BroughtModel::Link { link: spec_outside(given)->0 }),
{
    if given == spec_word() {
        lemma_cp1_no_link_begins_so(given);
    }
}

/// CP-2. Two things that a start can bring are never written in the same bytes.
pub proof fn lemma_cp2_no_two_are_written_alike(one: BroughtModel, other: BroughtModel)
    requires
        spec_brought(spec_bytes(one)) == Some(one),
        spec_brought(spec_bytes(other)) == Some(other),
    ensures
        spec_bytes(one) == spec_bytes(other) ==> one == other,
{
}

/// CP-3. With the wish a start does what one without a flag does where
/// `application.start_profile` is `ask` (D1340), for a profile `q` shown last and for
/// a first start; and it makes no difference what else it was told.
pub proof fn lemma_cp3_as_the_setting_ask_does(
    flag: Wanted,
    start: Start,
    last: Wanted,
    q: ProfileRef,
    default: ProfileRef,
)
    ensures
        spec_launch_or_ask(true, flag, start, last, default) == spec_launch(
            Wanted::Unset,
            Start::Ask,
            Wanted::Known(q),
            default,
        ),
        spec_launch_or_ask(true, flag, start, last, default) == spec_launch(
            Wanted::Unset,
            Start::Ask,
            Wanted::Unset,
            default,
        ),
{
    lemma_pf1_launch_in_values(q, q, default);
}

/// CP-3, in values, for a profile `p` that is named, one `q` that was shown last and
/// `default`. With the wish: an everyday start, a first one, one whose setting names a
/// profile, and one that `--profile` was given and that was asked while it waited for
/// the passphrase. Without it: the same four, and a name that is no profile.
pub proof fn lemma_cp3_in_values(p: ProfileRef, q: ProfileRef, default: ProfileRef)
    ensures
        ({
            let named = Start::Named(Wanted::Known(p));
            &&& spec_launch_or_ask(true, Wanted::Unset, Start::Last, Wanted::Known(q), default)
                == Launch::Ask
            &&& spec_launch_or_ask(true, Wanted::Unset, Start::Last, Wanted::Unset, default)
                == Launch::Ask
            &&& spec_launch_or_ask(true, Wanted::Unset, named, Wanted::Known(q), default)
                == Launch::Ask
            &&& spec_launch_or_ask(true, Wanted::Known(p), Start::Last, Wanted::Known(q), default)
                == Launch::Ask
            &&& spec_launch_or_ask(false, Wanted::Unset, Start::Last, Wanted::Known(q), default)
                == Launch::Activate(q)
            &&& spec_launch_or_ask(false, Wanted::Unset, Start::Last, Wanted::Unset, default)
                == Launch::Activate(default)
            &&& spec_launch_or_ask(false, Wanted::Unset, named, Wanted::Known(q), default)
                == Launch::Activate(p)
            &&& spec_launch_or_ask(false, Wanted::Known(p), Start::Ask, Wanted::Known(q), default)
                == Launch::Activate(p)
            &&& spec_launch_or_ask(false, Wanted::Unknown, Start::Last, Wanted::Known(q), default)
                == Launch::Refuse
        }),
{
    lemma_pf1_launch_in_values(p, q, default);
}

/// CP-4, in values: each thing that the window can show. A list that fills the window
/// is no other than one that stands under the profile's chip.
pub proof fn lemma_cp4_in_values()
    ensures
        spec_on_wish(Showing::Locked) == OnWish::Waits,
        spec_on_wish(Showing::Profile) == OnWish::Opens,
        spec_on_wish(Showing::List { fills: false }) == OnWish::Stays,
        spec_on_wish(Showing::List { fills: true }) == OnWish::Stays,
        spec_on_wish(Showing::Question) == OnWish::Stays,
{
}

} // verus!
