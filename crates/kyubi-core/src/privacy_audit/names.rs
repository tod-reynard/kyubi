// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The words for apps and systems that the privacy audit looks for in a
//! device's name, and what a blank name is (component 126, PD-9).
use super::SOFTWARE_WORDS;
#[cfg(verus_only)]
use super::{
    lemma_pa9_the_words, spec_blank, spec_holds_one, spec_software, spec_software_0,
    spec_software_1, spec_software_2,
};
#[cfg(verus_only)]
use crate::device_name::{
    lemma_dn6_what_flags_a_name, lemma_dn6_what_occurs, spec_flags, spec_fold, spec_occurs_at,
};
use vstd::prelude::*;

verus! {

/// Words 0 to 15: Matrix clients.
fn word_0(i: usize) -> (word: &'static str)
    requires
        0 <= i < 16,
    ensures
        word@ == spec_software_0(i as int),
{
    proof {
        reveal(spec_software_0);
    }
    match i {
        0 => "element",
        1 => "schildi",
        2 => "fluffychat",
        3 => "nheko",
        4 => "neochat",
        5 => "cinny",
        6 => "fractal",
        7 => "quaternion",
        8 => "gomuks",
        9 => "iamb",
        10 => "hydrogen",
        11 => "syphon",
        12 => "beeper",
        13 => "commet",
        14 => "thunderbird",
        _ => "kyubi",
    }
}

/// Words 16 to 31: browsers and what they are built on, and computers.
fn word_1(i: usize) -> (word: &'static str)
    requires
        16 <= i < 32,
    ensures
        word@ == spec_software_1(i as int),
{
    proof {
        reveal(spec_software_1);
    }
    match i {
        16 => "firefox",
        17 => "chrome",
        18 => "chromium",
        19 => "safari",
        20 => "vivaldi",
        21 => "mozilla",
        22 => "webkit",
        23 => "electron",
        24 => "browser",
        25 => "windows",
        26 => "macos",
        27 => "mac os",
        28 => "macbook",
        29 => "macintosh",
        30 => "imac",
        _ => "linux",
    }
}

/// Words 32 to 47: systems, and phones.
fn word_2(i: usize) -> (word: &'static str)
    requires
        32 <= i < 48,
    ensures
        word@ == spec_software_2(i as int),
{
    proof {
        reveal(spec_software_2);
    }
    match i {
        32 => "ubuntu",
        33 => "debian",
        34 => "fedora",
        35 => "nixos",
        36 => "freebsd",
        37 => "whonix",
        38 => "android",
        39 => "grapheneos",
        40 => "lineageos",
        41 => "sailfish",
        42 => "iphone",
        43 => "ipad",
        44 => "ios",
        45 => "samsung",
        46 => "galaxy",
        _ => "pixel",
    }
}

/// The word at a place of the list.
fn word(i: usize) -> (word: &'static str)
    requires
        i < SOFTWARE_WORDS,
    ensures
        word@ == spec_software()[i as int],
{
    if i < 16 {
        word_0(i)
    } else if i < 32 {
        word_1(i)
    } else {
        word_2(i)
    }
}

/// A byte with an ASCII capital letter made small.
fn fold(byte: u8) -> (folded: u8)
    ensures
        folded == spec_fold(byte),
{
    proof {
        lemma_dn6_what_occurs(Seq::empty(), Seq::empty(), 0);
    }
    match byte {
        0x41..=0x5a => byte + 0x20,
        _ => byte,
    }
}

/// Whether the word stands in the name at byte `at`, as DN-6 has it.
fn stands_at(name: &[u8], word: &[u8], at: usize) -> (found: bool)
    requires
        at + word@.len() <= name.len(),
    ensures
        found == spec_occurs_at(name@, word@, at as int),
{
    proof {
        lemma_dn6_what_occurs(name@, word@, at as int);
    }
    let mut k: usize = 0;
    while k < word.len()
        invariant
            k <= word@.len(),
            at + word@.len() <= name.len(),
            forall|t: int|
                0 <= t < k ==> spec_fold(name@[at + t]) == spec_fold(#[trigger] word@[t]),
        decreases word@.len() - k,
    {
        if fold(name[at + k]) != fold(word[k]) {
            proof {
                lemma_dn6_what_occurs(name@, word@, at as int);
            }
            return false;
        }
        k += 1;
    }
    true
}

/// Whether the word stands anywhere in the name.
fn stands_in(name: &[u8], word: &[u8]) -> (found: bool)
    ensures
        found == exists|at: int| #[trigger] spec_occurs_at(name@, word@, at),
{
    proof {
        assert forall|at: int| #[trigger] spec_occurs_at(name@, word@, at) implies 0 <= at && at
            + word@.len() <= name@.len() by {
            lemma_dn6_what_occurs(name@, word@, at);
        }
    }
    if word.len() > name.len() {
        return false;
    }
    let last = name.len() - word.len();
    let mut at: usize = 0;
    loop
        invariant
            at <= last,
            last == name.len() - word@.len(),
            forall|t: int| 0 <= t < at ==> !#[trigger] spec_occurs_at(name@, word@, t),
            forall|t: int| #[trigger]
                spec_occurs_at(name@, word@, t) ==> 0 <= t && t + word@.len() <= name@.len(),
        decreases last - at,
    {
        if stands_at(name, word, at) {
            return true;
        }
        if at == last {
            return false;
        }
        at += 1;
    }
}

/// Whether some word for an app or a system stands in the name.
pub(super) fn holds_software(name: &str) -> (found: bool)
    ensures
        found == spec_holds_one(name@, spec_software()),
{
    let bytes = name.as_bytes();
    let mut i: usize = 0;
    while i < SOFTWARE_WORDS
        invariant
            i <= SOFTWARE_WORDS,
            bytes@ == vstd::utf8::encode_utf8(name@),
            forall|k: int| 0 <= k < i ==> !#[trigger] spec_flags(name@, spec_software(), k),
        decreases SOFTWARE_WORDS - i,
    {
        let word = word(i);
        proof {
            lemma_dn6_what_flags_a_name(name@, spec_software(), i as int);
            lemma_pa9_the_words(i as int);
        }
        if stands_in(bytes, word.as_bytes()) {
            return true;
        }
        i += 1;
    }
    proof {
        assert forall|k: int| !#[trigger] spec_flags(name@, spec_software(), k) by {
            lemma_dn6_what_flags_a_name(name@, spec_software(), k);
        }
    }
    false
}

/// Whether a name holds no character but white space.
pub(super) fn blank(name: &str) -> (all_space: bool)
    ensures
        all_space == spec_blank(name@),
{
    for c in it: name.chars()
        invariant
            it.seq() == name@,
            forall|j: int|
                0 <= j < it.index() ==> vstd::std_specs::char::is_white_space(#[trigger] name@[j]),
    {
        if !c.is_whitespace() {
            return false;
        }
    }
    true
}

} // verus!
