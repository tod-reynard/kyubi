// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Device names: a neutral name from two fixed word lists, and a check of a
//! name the user typed.
//!
//! Component 5 of [verification.md](../../../docs/verification.md),
//! properties DN-1 to DN-21. Kyubi sends no device display name by default
//! (D23). A user who wants to tell their devices apart may take a name from
//! [`generate`] or type one, and either is set only after the spec's warning
//! that device names are public
//! ([privacy-and-security.md](../../../docs/privacy-and-security.md#matrix-leak-controls)).
//!
//! [`generate`] cannot write a host name, a user name, an MXID or the
//! client's name: its only inputs are two indices, and its output is one
//! word of each list with a hyphen between them. The lists are this file's
//! two tables, 256 lowercase ASCII words each, written for kyubi and
//! reviewed by hand. The shell draws the indices from the operating
//! system's random number generator.
//!
//! [`check_typed`] flags a typed name that contains a string the user would
//! not want to publish. The shell collects those strings locally (the
//! MXID's localpart, the server name, the host name, the OS user name) and
//! never sends them. The check compares UTF-8 bytes and ignores the case of
//! ASCII letters only. It returns a verdict and never an altered name.
//!
//! The submodule `typed` decides whether a typed name is sent at all
//! ([`typed_permit`], DN-9 to DN-13): never an empty one, one of white
//! space alone or one of more than 64 bytes, and a flagged one only when
//! the user confirmed that very name. It is asked only with a [`NameAsk`],
//! which the rename dialog ([`NameDialog`], DN-14 to DN-16) hands out once
//! the user went on past the warning.
//!
//! The user may take a device's name away (D545, DN-18 to DN-21). The same
//! dialog asks about it and hands out a [`RemovalAsk`], and [`RemovalStep`]
//! says what is read and what is sent, one step at a time.
use vstd::prelude::*;

mod typed;

pub use typed::{
    AskModel, DialogEvent, DialogModel, DialogStage, FlagModel, NameAsk, NameDialog, NameFlag,
    NameFound, NamePermit, NameRefusal, RemovalAsk, RemovalModel, RemovalOutcome, RemovalPermit,
    RemovalRead, RemovalRequest, RemovalStep, RequestEnd, StageModel, TYPED_NAME_MAX, name_found,
    removal_permit, request_end, typed_permit,
};

verus! {

/// DN-2, DN-3. A word of a list is plain: 3 to 9 letters `a` to `z`.
pub closed spec fn spec_word_ok(word: Seq<char>) -> bool {
    &&& 3 <= word.len() <= 9
    &&& forall|k: int| 0 <= k < word.len() ==> 'a' <= #[trigger] word[k] <= 'z'
}

/// Words 0 to 15 of the first list.
#[verifier::opaque]
spec fn spec_first_0(i: int) -> Seq<char> {
    if i == 0 {
        "amber"@
    } else if i == 1 {
        "ample"@
    } else if i == 2 {
        "arid"@
    } else if i == 3 {
        "ashen"@
    } else if i == 4 {
        "azure"@
    } else if i == 5 {
        "balmy"@
    } else if i == 6 {
        "basic"@
    } else if i == 7 {
        "bold"@
    } else if i == 8 {
        "brave"@
    } else if i == 9 {
        "breezy"@
    } else if i == 10 {
        "brief"@
    } else if i == 11 {
        "bright"@
    } else if i == 12 {
        "brisk"@
    } else if i == 13 {
        "broad"@
    } else if i == 14 {
        "bronze"@
    } else {
        "calm"@
    }
}

/// Words 16 to 31 of the first list.
#[verifier::opaque]
spec fn spec_first_1(i: int) -> Seq<char> {
    if i == 16 {
        "candid"@
    } else if i == 17 {
        "chief"@
    } else if i == 18 {
        "civil"@
    } else if i == 19 {
        "clean"@
    } else if i == 20 {
        "clear"@
    } else if i == 21 {
        "close"@
    } else if i == 22 {
        "cool"@
    } else if i == 23 {
        "cosy"@
    } else if i == 24 {
        "crisp"@
    } else if i == 25 {
        "cubic"@
    } else if i == 26 {
        "curly"@
    } else if i == 27 {
        "daily"@
    } else if i == 28 {
        "dapper"@
    } else if i == 29 {
        "deep"@
    } else if i == 30 {
        "deft"@
    } else {
        "dense"@
    }
}

/// Words 32 to 47 of the first list.
#[verifier::opaque]
spec fn spec_first_2(i: int) -> Seq<char> {
    if i == 32 {
        "dewy"@
    } else if i == 33 {
        "direct"@
    } else if i == 34 {
        "dusky"@
    } else if i == 35 {
        "dusty"@
    } else if i == 36 {
        "eager"@
    } else if i == 37 {
        "early"@
    } else if i == 38 {
        "earthy"@
    } else if i == 39 {
        "easy"@
    } else if i == 40 {
        "even"@
    } else if i == 41 {
        "exact"@
    } else if i == 42 {
        "faint"@
    } else if i == 43 {
        "fair"@
    } else if i == 44 {
        "far"@
    } else if i == 45 {
        "fast"@
    } else if i == 46 {
        "fine"@
    } else {
        "firm"@
    }
}

/// Words 48 to 63 of the first list.
#[verifier::opaque]
spec fn spec_first_3(i: int) -> Seq<char> {
    if i == 48 {
        "first"@
    } else if i == 49 {
        "flat"@
    } else if i == 50 {
        "fleet"@
    } else if i == 51 {
        "fluid"@
    } else if i == 52 {
        "fond"@
    } else if i == 53 {
        "formal"@
    } else if i == 54 {
        "frank"@
    } else if i == 55 {
        "free"@
    } else if i == 56 {
        "fresh"@
    } else if i == 57 {
        "frosty"@
    } else if i == 58 {
        "full"@
    } else if i == 59 {
        "gentle"@
    } else if i == 60 {
        "giant"@
    } else if i == 61 {
        "glad"@
    } else if i == 62 {
        "glassy"@
    } else {
        "global"@
    }
}

/// Words 64 to 79 of the first list.
#[verifier::opaque]
spec fn spec_first_4(i: int) -> Seq<char> {
    if i == 64 {
        "golden"@
    } else if i == 65 {
        "good"@
    } else if i == 66 {
        "grand"@
    } else if i == 67 {
        "grassy"@
    } else if i == 68 {
        "great"@
    } else if i == 69 {
        "green"@
    } else if i == 70 {
        "handy"@
    } else if i == 71 {
        "happy"@
    } else if i == 72 {
        "hardy"@
    } else if i == 73 {
        "high"@
    } else if i == 74 {
        "hilly"@
    } else if i == 75 {
        "honest"@
    } else if i == 76 {
        "humble"@
    } else if i == 77 {
        "ideal"@
    } else if i == 78 {
        "inland"@
    } else {
        "inner"@
    }
}

/// Words 80 to 95 of the first list.
#[verifier::opaque]
spec fn spec_first_5(i: int) -> Seq<char> {
    if i == 80 {
        "ivory"@
    } else if i == 81 {
        "jolly"@
    } else if i == 82 {
        "joint"@
    } else if i == 83 {
        "keen"@
    } else if i == 84 {
        "kind"@
    } else if i == 85 {
        "late"@
    } else if i == 86 {
        "leafy"@
    } else if i == 87 {
        "level"@
    } else if i == 88 {
        "light"@
    } else if i == 89 {
        "lilac"@
    } else if i == 90 {
        "linear"@
    } else if i == 91 {
        "lively"@
    } else if i == 92 {
        "local"@
    } else if i == 93 {
        "lofty"@
    } else if i == 94 {
        "long"@
    } else {
        "loyal"@
    }
}

/// Words 96 to 111 of the first list.
#[verifier::opaque]
spec fn spec_first_6(i: int) -> Seq<char> {
    if i == 96 {
        "lucid"@
    } else if i == 97 {
        "lucky"@
    } else if i == 98 {
        "lunar"@
    } else if i == 99 {
        "main"@
    } else if i == 100 {
        "major"@
    } else if i == 101 {
        "marine"@
    } else if i == 102 {
        "mellow"@
    } else if i == 103 {
        "merry"@
    } else if i == 104 {
        "mild"@
    } else if i == 105 {
        "minor"@
    } else if i == 106 {
        "misty"@
    } else if i == 107 {
        "modern"@
    } else if i == 108 {
        "modest"@
    } else if i == 109 {
        "mossy"@
    } else if i == 110 {
        "muted"@
    } else {
        "narrow"@
    }
}

/// Words 112 to 127 of the first list.
#[verifier::opaque]
spec fn spec_first_7(i: int) -> Seq<char> {
    if i == 112 {
        "neat"@
    } else if i == 113 {
        "new"@
    } else if i == 114 {
        "nimble"@
    } else if i == 115 {
        "noble"@
    } else if i == 116 {
        "novel"@
    } else if i == 117 {
        "oaken"@
    } else if i == 118 {
        "oblong"@
    } else if i == 119 {
        "ochre"@
    } else if i == 120 {
        "odd"@
    } else if i == 121 {
        "open"@
    } else if i == 122 {
        "outer"@
    } else if i == 123 {
        "oval"@
    } else if i == 124 {
        "pale"@
    } else if i == 125 {
        "pastel"@
    } else if i == 126 {
        "patient"@
    } else {
        "pearly"@
    }
}

/// Words 128 to 143 of the first list.
#[verifier::opaque]
spec fn spec_first_8(i: int) -> Seq<char> {
    if i == 128 {
        "placid"@
    } else if i == 129 {
        "plain"@
    } else if i == 130 {
        "plucky"@
    } else if i == 131 {
        "polar"@
    } else if i == 132 {
        "polite"@
    } else if i == 133 {
        "prime"@
    } else if i == 134 {
        "proper"@
    } else if i == 135 {
        "proud"@
    } else if i == 136 {
        "pure"@
    } else if i == 137 {
        "quick"@
    } else if i == 138 {
        "quiet"@
    } else if i == 139 {
        "rapid"@
    } else if i == 140 {
        "rare"@
    } else if i == 141 {
        "ready"@
    } else if i == 142 {
        "regal"@
    } else {
        "rich"@
    }
}

/// Words 144 to 159 of the first list.
#[verifier::opaque]
spec fn spec_first_9(i: int) -> Seq<char> {
    if i == 144 {
        "ripe"@
    } else if i == 145 {
        "rocky"@
    } else if i == 146 {
        "rosy"@
    } else if i == 147 {
        "round"@
    } else if i == 148 {
        "royal"@
    } else if i == 149 {
        "rural"@
    } else if i == 150 {
        "rustic"@
    } else if i == 151 {
        "sandy"@
    } else if i == 152 {
        "scenic"@
    } else if i == 153 {
        "sharp"@
    } else if i == 154 {
        "shiny"@
    } else if i == 155 {
        "silent"@
    } else if i == 156 {
        "silky"@
    } else if i == 157 {
        "silver"@
    } else if i == 158 {
        "simple"@
    } else {
        "sleek"@
    }
}

/// Words 160 to 175 of the first list.
#[verifier::opaque]
spec fn spec_first_10(i: int) -> Seq<char> {
    if i == 160 {
        "slow"@
    } else if i == 161 {
        "smart"@
    } else if i == 162 {
        "smooth"@
    } else if i == 163 {
        "snowy"@
    } else if i == 164 {
        "snug"@
    } else if i == 165 {
        "soft"@
    } else if i == 166 {
        "solar"@
    } else if i == 167 {
        "solid"@
    } else if i == 168 {
        "sound"@
    } else if i == 169 {
        "spare"@
    } else if i == 170 {
        "spry"@
    } else if i == 171 {
        "square"@
    } else if i == 172 {
        "stable"@
    } else if i == 173 {
        "starry"@
    } else if i == 174 {
        "steady"@
    } else {
        "steep"@
    }
}

/// Words 176 to 191 of the first list.
#[verifier::opaque]
spec fn spec_first_11(i: int) -> Seq<char> {
    if i == 176 {
        "still"@
    } else if i == 177 {
        "sturdy"@
    } else if i == 178 {
        "subtle"@
    } else if i == 179 {
        "sunny"@
    } else if i == 180 {
        "super"@
    } else if i == 181 {
        "sure"@
    } else if i == 182 {
        "sweet"@
    } else if i == 183 {
        "tame"@
    } else if i == 184 {
        "tawny"@
    } else if i == 185 {
        "tidy"@
    } else if i == 186 {
        "timely"@
    } else if i == 187 {
        "tiny"@
    } else if i == 188 {
        "total"@
    } else if i == 189 {
        "tough"@
    } else if i == 190 {
        "trim"@
    } else {
        "true"@
    }
}

/// Words 192 to 207 of the first list.
#[verifier::opaque]
spec fn spec_first_12(i: int) -> Seq<char> {
    if i == 192 {
        "trusty"@
    } else if i == 193 {
        "twin"@
    } else if i == 194 {
        "upper"@
    } else if i == 195 {
        "urban"@
    } else if i == 196 {
        "usual"@
    } else if i == 197 {
        "valid"@
    } else if i == 198 {
        "vast"@
    } else if i == 199 {
        "velvet"@
    } else if i == 200 {
        "vivid"@
    } else if i == 201 {
        "warm"@
    } else if i == 202 {
        "wavy"@
    } else if i == 203 {
        "whole"@
    } else if i == 204 {
        "wide"@
    } else if i == 205 {
        "wild"@
    } else if i == 206 {
        "windy"@
    } else {
        "wise"@
    }
}

/// Words 208 to 223 of the first list.
#[verifier::opaque]
spec fn spec_first_13(i: int) -> Seq<char> {
    if i == 208 {
        "witty"@
    } else if i == 209 {
        "woody"@
    } else if i == 210 {
        "zesty"@
    } else if i == 211 {
        "able"@
    } else if i == 212 {
        "active"@
    } else if i == 213 {
        "agile"@
    } else if i == 214 {
        "airy"@
    } else if i == 215 {
        "alert"@
    } else if i == 216 {
        "alpine"@
    } else if i == 217 {
        "ancient"@
    } else if i == 218 {
        "aqua"@
    } else if i == 219 {
        "arctic"@
    } else if i == 220 {
        "autumn"@
    } else if i == 221 {
        "awake"@
    } else if i == 222 {
        "blithe"@
    } else {
        "bonny"@
    }
}

/// Words 224 to 239 of the first list.
#[verifier::opaque]
spec fn spec_first_14(i: int) -> Seq<char> {
    if i == 224 {
        "bouncy"@
    } else if i == 225 {
        "bubbly"@
    } else if i == 226 {
        "busy"@
    } else if i == 227 {
        "central"@
    } else if i == 228 {
        "cheery"@
    } else if i == 229 {
        "chilly"@
    } else if i == 230 {
        "classic"@
    } else if i == 231 {
        "coastal"@
    } else if i == 232 {
        "cordial"@
    } else if i == 233 {
        "cosmic"@
    } else if i == 234 {
        "crystal"@
    } else if i == 235 {
        "curious"@
    } else if i == 236 {
        "dainty"@
    } else if i == 237 {
        "dashing"@
    } else if i == 238 {
        "decent"@
    } else {
        "distant"@
    }
}

/// Words 240 to 255 of the first list.
#[verifier::opaque]
spec fn spec_first_15(i: int) -> Seq<char> {
    if i == 240 {
        "double"@
    } else if i == 241 {
        "dreamy"@
    } else if i == 242 {
        "elegant"@
    } else if i == 243 {
        "equal"@
    } else if i == 244 {
        "expert"@
    } else if i == 245 {
        "extra"@
    } else if i == 246 {
        "famous"@
    } else if i == 247 {
        "fancy"@
    } else if i == 248 {
        "festive"@
    } else if i == 249 {
        "floral"@
    } else if i == 250 {
        "fluffy"@
    } else if i == 251 {
        "focal"@
    } else if i == 252 {
        "frugal"@
    } else if i == 253 {
        "fuzzy"@
    } else if i == 254 {
        "gallant"@
    } else {
        "genial"@
    }
}

/// DN-1. The first word list, by position: 256 words, at 0 to 255. A
/// position outside the list reads as one of the list's words.
#[verifier::opaque]
pub closed spec fn spec_first(i: int) -> Seq<char> {
    if i < 16 {
        spec_first_0(i)
    } else if i < 32 {
        spec_first_1(i)
    } else if i < 48 {
        spec_first_2(i)
    } else if i < 64 {
        spec_first_3(i)
    } else if i < 80 {
        spec_first_4(i)
    } else if i < 96 {
        spec_first_5(i)
    } else if i < 112 {
        spec_first_6(i)
    } else if i < 128 {
        spec_first_7(i)
    } else if i < 144 {
        spec_first_8(i)
    } else if i < 160 {
        spec_first_9(i)
    } else if i < 176 {
        spec_first_10(i)
    } else if i < 192 {
        spec_first_11(i)
    } else if i < 208 {
        spec_first_12(i)
    } else if i < 224 {
        spec_first_13(i)
    } else if i < 240 {
        spec_first_14(i)
    } else {
        spec_first_15(i)
    }
}

/// Words 0 to 15 of the second list.
#[verifier::opaque]
spec fn spec_second_0(i: int) -> Seq<char> {
    if i == 0 {
        "acorn"@
    } else if i == 1 {
        "alder"@
    } else if i == 2 {
        "anchor"@
    } else if i == 3 {
        "apple"@
    } else if i == 4 {
        "apricot"@
    } else if i == 5 {
        "arbor"@
    } else if i == 6 {
        "arch"@
    } else if i == 7 {
        "aspen"@
    } else if i == 8 {
        "atlas"@
    } else if i == 9 {
        "badger"@
    } else if i == 10 {
        "bamboo"@
    } else if i == 11 {
        "banner"@
    } else if i == 12 {
        "barley"@
    } else if i == 13 {
        "basin"@
    } else if i == 14 {
        "bay"@
    } else {
        "beacon"@
    }
}

/// Words 16 to 31 of the second list.
#[verifier::opaque]
spec fn spec_second_1(i: int) -> Seq<char> {
    if i == 16 {
        "beech"@
    } else if i == 17 {
        "bell"@
    } else if i == 18 {
        "berry"@
    } else if i == 19 {
        "birch"@
    } else if i == 20 {
        "bison"@
    } else if i == 21 {
        "bloom"@
    } else if i == 22 {
        "boulder"@
    } else if i == 23 {
        "bramble"@
    } else if i == 24 {
        "branch"@
    } else if i == 25 {
        "breeze"@
    } else if i == 26 {
        "bridge"@
    } else if i == 27 {
        "brook"@
    } else if i == 28 {
        "bugle"@
    } else if i == 29 {
        "cabin"@
    } else if i == 30 {
        "canal"@
    } else {
        "candle"@
    }
}

/// Words 32 to 47 of the second list.
#[verifier::opaque]
spec fn spec_second_2(i: int) -> Seq<char> {
    if i == 32 {
        "canyon"@
    } else if i == 33 {
        "cedar"@
    } else if i == 34 {
        "chalk"@
    } else if i == 35 {
        "cherry"@
    } else if i == 36 {
        "cliff"@
    } else if i == 37 {
        "clover"@
    } else if i == 38 {
        "cloud"@
    } else if i == 39 {
        "coast"@
    } else if i == 40 {
        "cobalt"@
    } else if i == 41 {
        "comet"@
    } else if i == 42 {
        "compass"@
    } else if i == 43 {
        "copper"@
    } else if i == 44 {
        "cove"@
    } else if i == 45 {
        "crane"@
    } else if i == 46 {
        "creek"@
    } else {
        "crest"@
    }
}

/// Words 48 to 63 of the second list.
#[verifier::opaque]
spec fn spec_second_3(i: int) -> Seq<char> {
    if i == 48 {
        "cricket"@
    } else if i == 49 {
        "cypress"@
    } else if i == 50 {
        "daisy"@
    } else if i == 51 {
        "dawn"@
    } else if i == 52 {
        "delta"@
    } else if i == 53 {
        "dew"@
    } else if i == 54 {
        "dove"@
    } else if i == 55 {
        "drift"@
    } else if i == 56 {
        "dune"@
    } else if i == 57 {
        "eagle"@
    } else if i == 58 {
        "echo"@
    } else if i == 59 {
        "elm"@
    } else if i == 60 {
        "ember"@
    } else if i == 61 {
        "falcon"@
    } else if i == 62 {
        "fern"@
    } else {
        "ferry"@
    }
}

/// Words 64 to 79 of the second list.
#[verifier::opaque]
spec fn spec_second_4(i: int) -> Seq<char> {
    if i == 64 {
        "field"@
    } else if i == 65 {
        "finch"@
    } else if i == 66 {
        "fjord"@
    } else if i == 67 {
        "flint"@
    } else if i == 68 {
        "forest"@
    } else if i == 69 {
        "fountain"@
    } else if i == 70 {
        "frost"@
    } else if i == 71 {
        "garden"@
    } else if i == 72 {
        "garnet"@
    } else if i == 73 {
        "gate"@
    } else if i == 74 {
        "geyser"@
    } else if i == 75 {
        "glade"@
    } else if i == 76 {
        "glen"@
    } else if i == 77 {
        "granite"@
    } else if i == 78 {
        "grove"@
    } else {
        "gull"@
    }
}

/// Words 80 to 95 of the second list.
#[verifier::opaque]
spec fn spec_second_5(i: int) -> Seq<char> {
    if i == 80 {
        "harbor"@
    } else if i == 81 {
        "hare"@
    } else if i == 82 {
        "harvest"@
    } else if i == 83 {
        "haven"@
    } else if i == 84 {
        "hawk"@
    } else if i == 85 {
        "heath"@
    } else if i == 86 {
        "hedge"@
    } else if i == 87 {
        "heron"@
    } else if i == 88 {
        "hill"@
    } else if i == 89 {
        "hollow"@
    } else if i == 90 {
        "horizon"@
    } else if i == 91 {
        "ibis"@
    } else if i == 92 {
        "inlet"@
    } else if i == 93 {
        "iris"@
    } else if i == 94 {
        "island"@
    } else {
        "ivy"@
    }
}

/// Words 96 to 111 of the second list.
#[verifier::opaque]
spec fn spec_second_6(i: int) -> Seq<char> {
    if i == 96 {
        "jasper"@
    } else if i == 97 {
        "juniper"@
    } else if i == 98 {
        "kelp"@
    } else if i == 99 {
        "kestrel"@
    } else if i == 100 {
        "kettle"@
    } else if i == 101 {
        "key"@
    } else if i == 102 {
        "lagoon"@
    } else if i == 103 {
        "lake"@
    } else if i == 104 {
        "lantern"@
    } else if i == 105 {
        "larch"@
    } else if i == 106 {
        "lark"@
    } else if i == 107 {
        "laurel"@
    } else if i == 108 {
        "leaf"@
    } else if i == 109 {
        "ledge"@
    } else if i == 110 {
        "lichen"@
    } else {
        "lily"@
    }
}

/// Words 112 to 127 of the second list.
#[verifier::opaque]
spec fn spec_second_7(i: int) -> Seq<char> {
    if i == 112 {
        "linden"@
    } else if i == 113 {
        "lotus"@
    } else if i == 114 {
        "lynx"@
    } else if i == 115 {
        "magpie"@
    } else if i == 116 {
        "mallow"@
    } else if i == 117 {
        "mango"@
    } else if i == 118 {
        "marble"@
    } else if i == 119 {
        "marsh"@
    } else if i == 120 {
        "meadow"@
    } else if i == 121 {
        "melon"@
    } else if i == 122 {
        "mesa"@
    } else if i == 123 {
        "mill"@
    } else if i == 124 {
        "mint"@
    } else if i == 125 {
        "moon"@
    } else if i == 126 {
        "moor"@
    } else {
        "moss"@
    }
}

/// Words 128 to 143 of the second list.
#[verifier::opaque]
spec fn spec_second_8(i: int) -> Seq<char> {
    if i == 128 {
        "moth"@
    } else if i == 129 {
        "nectar"@
    } else if i == 130 {
        "nest"@
    } else if i == 131 {
        "nettle"@
    } else if i == 132 {
        "oak"@
    } else if i == 133 {
        "oasis"@
    } else if i == 134 {
        "ocean"@
    } else if i == 135 {
        "onyx"@
    } else if i == 136 {
        "orbit"@
    } else if i == 137 {
        "orchard"@
    } else if i == 138 {
        "orchid"@
    } else if i == 139 {
        "osprey"@
    } else if i == 140 {
        "otter"@
    } else if i == 141 {
        "owl"@
    } else if i == 142 {
        "oyster"@
    } else {
        "palm"@
    }
}

/// Words 144 to 159 of the second list.
#[verifier::opaque]
spec fn spec_second_9(i: int) -> Seq<char> {
    if i == 144 {
        "pansy"@
    } else if i == 145 {
        "path"@
    } else if i == 146 {
        "peak"@
    } else if i == 147 {
        "pear"@
    } else if i == 148 {
        "pebble"@
    } else if i == 149 {
        "pelican"@
    } else if i == 150 {
        "pepper"@
    } else if i == 151 {
        "petal"@
    } else if i == 152 {
        "pier"@
    } else if i == 153 {
        "pine"@
    } else if i == 154 {
        "planet"@
    } else if i == 155 {
        "plateau"@
    } else if i == 156 {
        "plover"@
    } else if i == 157 {
        "pond"@
    } else if i == 158 {
        "poplar"@
    } else {
        "poppy"@
    }
}

/// Words 160 to 175 of the second list.
#[verifier::opaque]
spec fn spec_second_10(i: int) -> Seq<char> {
    if i == 160 {
        "prairie"@
    } else if i == 161 {
        "quail"@
    } else if i == 162 {
        "quartz"@
    } else if i == 163 {
        "quill"@
    } else if i == 164 {
        "rain"@
    } else if i == 165 {
        "raven"@
    } else if i == 166 {
        "reed"@
    } else if i == 167 {
        "reef"@
    } else if i == 168 {
        "ridge"@
    } else if i == 169 {
        "river"@
    } else if i == 170 {
        "robin"@
    } else if i == 171 {
        "rowan"@
    } else if i == 172 {
        "saddle"@
    } else if i == 173 {
        "salmon"@
    } else if i == 174 {
        "sand"@
    } else {
        "sea"@
    }
}

/// Words 176 to 191 of the second list.
#[verifier::opaque]
spec fn spec_second_11(i: int) -> Seq<char> {
    if i == 176 {
        "seal"@
    } else if i == 177 {
        "sedge"@
    } else if i == 178 {
        "shell"@
    } else if i == 179 {
        "shore"@
    } else if i == 180 {
        "sky"@
    } else if i == 181 {
        "slate"@
    } else if i == 182 {
        "snow"@
    } else if i == 183 {
        "sorrel"@
    } else if i == 184 {
        "sparrow"@
    } else if i == 185 {
        "spring"@
    } else if i == 186 {
        "spruce"@
    } else if i == 187 {
        "star"@
    } else if i == 188 {
        "stone"@
    } else if i == 189 {
        "stork"@
    } else if i == 190 {
        "stream"@
    } else {
        "summit"@
    }
}

/// Words 192 to 207 of the second list.
#[verifier::opaque]
spec fn spec_second_12(i: int) -> Seq<char> {
    if i == 192 {
        "sun"@
    } else if i == 193 {
        "swan"@
    } else if i == 194 {
        "thicket"@
    } else if i == 195 {
        "thistle"@
    } else if i == 196 {
        "thrush"@
    } else if i == 197 {
        "thyme"@
    } else if i == 198 {
        "tide"@
    } else if i == 199 {
        "timber"@
    } else if i == 200 {
        "topaz"@
    } else if i == 201 {
        "trail"@
    } else if i == 202 {
        "tulip"@
    } else if i == 203 {
        "tundra"@
    } else if i == 204 {
        "valley"@
    } else if i == 205 {
        "vine"@
    } else if i == 206 {
        "violet"@
    } else {
        "walnut"@
    }
}

/// Words 208 to 223 of the second list.
#[verifier::opaque]
spec fn spec_second_13(i: int) -> Seq<char> {
    if i == 208 {
        "wave"@
    } else if i == 209 {
        "wharf"@
    } else if i == 210 {
        "wheat"@
    } else if i == 211 {
        "willow"@
    } else if i == 212 {
        "wind"@
    } else if i == 213 {
        "wren"@
    } else if i == 214 {
        "yarrow"@
    } else if i == 215 {
        "yew"@
    } else if i == 216 {
        "zephyr"@
    } else if i == 217 {
        "zinnia"@
    } else if i == 218 {
        "almond"@
    } else if i == 219 {
        "anvil"@
    } else if i == 220 {
        "arrow"@
    } else if i == 221 {
        "aster"@
    } else if i == 222 {
        "aurora"@
    } else {
        "barn"@
    }
}

/// Words 224 to 239 of the second list.
#[verifier::opaque]
spec fn spec_second_14(i: int) -> Seq<char> {
    if i == 224 {
        "beetle"@
    } else if i == 225 {
        "bobcat"@
    } else if i == 226 {
        "bonfire"@
    } else if i == 227 {
        "bucket"@
    } else if i == 228 {
        "burrow"@
    } else if i == 229 {
        "buoy"@
    } else if i == 230 {
        "cactus"@
    } else if i == 231 {
        "camel"@
    } else if i == 232 {
        "canoe"@
    } else if i == 233 {
        "carrot"@
    } else if i == 234 {
        "castle"@
    } else if i == 235 {
        "cavern"@
    } else if i == 236 {
        "chestnut"@
    } else if i == 237 {
        "chimney"@
    } else if i == 238 {
        "cinder"@
    } else {
        "citrus"@
    }
}

/// Words 240 to 255 of the second list.
#[verifier::opaque]
spec fn spec_second_15(i: int) -> Seq<char> {
    if i == 240 {
        "clay"@
    } else if i == 241 {
        "cocoa"@
    } else if i == 242 {
        "cobble"@
    } else if i == 243 {
        "condor"@
    } else if i == 244 {
        "cotton"@
    } else if i == 245 {
        "crag"@
    } else if i == 246 {
        "crater"@
    } else if i == 247 {
        "dahlia"@
    } else if i == 248 {
        "dolphin"@
    } else if i == 249 {
        "eddy"@
    } else if i == 250 {
        "feather"@
    } else if i == 251 {
        "fiddle"@
    } else if i == 252 {
        "firefly"@
    } else if i == 253 {
        "gazelle"@
    } else if i == 254 {
        "ginger"@
    } else {
        "glacier"@
    }
}

/// DN-1. The second word list, by position: 256 words, at 0 to 255. A
/// position outside the list reads as one of the list's words.
#[verifier::opaque]
pub closed spec fn spec_second(i: int) -> Seq<char> {
    if i < 16 {
        spec_second_0(i)
    } else if i < 32 {
        spec_second_1(i)
    } else if i < 48 {
        spec_second_2(i)
    } else if i < 64 {
        spec_second_3(i)
    } else if i < 80 {
        spec_second_4(i)
    } else if i < 96 {
        spec_second_5(i)
    } else if i < 112 {
        spec_second_6(i)
    } else if i < 128 {
        spec_second_7(i)
    } else if i < 144 {
        spec_second_8(i)
    } else if i < 160 {
        spec_second_9(i)
    } else if i < 176 {
        spec_second_10(i)
    } else if i < 192 {
        spec_second_11(i)
    } else if i < 208 {
        spec_second_12(i)
    } else if i < 224 {
        spec_second_13(i)
    } else if i < 240 {
        spec_second_14(i)
    } else {
        spec_second_15(i)
    }
}

/// DN-1. The name two indices give: the word of the first list at the
/// first index, a hyphen, and the word of the second list at the second
/// index, each index reduced modulo the list's length, 256.
pub closed spec fn spec_generate(i: int, j: int) -> Seq<char> {
    spec_first(i % 256).push('-') + spec_second(j % 256)
}

/// DN-1. The language of generated names: every word of the first list, a
/// hyphen, and every word of the second list.
pub closed spec fn spec_language(name: Seq<char>) -> bool {
    exists|i: int, j: int|
        #![trigger spec_first(i), spec_second(j)]
        0 <= i < 256 && 0 <= j < 256 && name == spec_first(i).push('-') + spec_second(j)
}

/// DN-2. The alphabet of generated names: `a` to `z` and `-`.
pub closed spec fn spec_name_char(c: char) -> bool {
    ('a' <= c && c <= 'z') || c == '-'
}

/// DN-6. A byte with an ASCII capital letter made small, and every other
/// byte unchanged.
pub closed spec fn spec_fold(byte: u8) -> u8 {
    if 0x41 <= byte <= 0x5a {
        (byte + 0x20) as u8
    } else {
        byte
    }
}

/// DN-6. Whether `word` stands in `name` at byte `at`, ASCII letters
/// compared without their case.
pub closed spec fn spec_occurs_at(name: Seq<u8>, word: Seq<u8>, at: int) -> bool {
    &&& 0 <= at
    &&& at + word.len() <= name.len()
    &&& forall|k: int|
        0 <= k < word.len() ==> spec_fold(name[at + k]) == spec_fold(#[trigger] word[k])
}

/// DN-6. Whether `word` occurs in `name`, ASCII letters compared without
/// their case.
pub closed spec fn spec_contains_folded(name: Seq<u8>, word: Seq<u8>) -> bool {
    exists|at: int| #[trigger] spec_occurs_at(name, word, at)
}

/// DN-6. Whether entry `k` of the avoid list flags a typed name: the entry
/// is not empty and occurs in the name.
pub closed spec fn spec_flags(name: Seq<char>, avoid: Seq<Seq<char>>, k: int) -> bool {
    &&& 0 <= k < avoid.len()
    &&& avoid[k].len() > 0
    &&& spec_contains_folded(vstd::utf8::encode_utf8(name), vstd::utf8::encode_utf8(avoid[k]))
}

/// The texts of a list of strings.
pub closed spec fn spec_texts(list: Seq<String>) -> Seq<Seq<char>> {
    Seq::new(list.len(), |i: int| list[i]@)
}

/// What [`check_typed`] says of a typed name.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Verdict {
    /// No entry of the avoid list occurs in the name.
    Clear,
    /// The entry at this position of the avoid list occurs in the name, and
    /// no earlier one does.
    Flagged(usize),
}

/// The word of the first list at a position from 0 to 15.
fn first_word_0(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_0(i as int),
{
    proof {
        reveal(spec_first_0);
    }
    match i {
        0 => "amber",
        1 => "ample",
        2 => "arid",
        3 => "ashen",
        4 => "azure",
        5 => "balmy",
        6 => "basic",
        7 => "bold",
        8 => "brave",
        9 => "breezy",
        10 => "brief",
        11 => "bright",
        12 => "brisk",
        13 => "broad",
        14 => "bronze",
        _ => "calm",
    }
}

/// The word of the first list at a position from 16 to 31.
fn first_word_1(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_1(i as int),
{
    proof {
        reveal(spec_first_1);
    }
    match i {
        16 => "candid",
        17 => "chief",
        18 => "civil",
        19 => "clean",
        20 => "clear",
        21 => "close",
        22 => "cool",
        23 => "cosy",
        24 => "crisp",
        25 => "cubic",
        26 => "curly",
        27 => "daily",
        28 => "dapper",
        29 => "deep",
        30 => "deft",
        _ => "dense",
    }
}

/// The word of the first list at a position from 32 to 47.
fn first_word_2(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_2(i as int),
{
    proof {
        reveal(spec_first_2);
    }
    match i {
        32 => "dewy",
        33 => "direct",
        34 => "dusky",
        35 => "dusty",
        36 => "eager",
        37 => "early",
        38 => "earthy",
        39 => "easy",
        40 => "even",
        41 => "exact",
        42 => "faint",
        43 => "fair",
        44 => "far",
        45 => "fast",
        46 => "fine",
        _ => "firm",
    }
}

/// The word of the first list at a position from 48 to 63.
fn first_word_3(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_3(i as int),
{
    proof {
        reveal(spec_first_3);
    }
    match i {
        48 => "first",
        49 => "flat",
        50 => "fleet",
        51 => "fluid",
        52 => "fond",
        53 => "formal",
        54 => "frank",
        55 => "free",
        56 => "fresh",
        57 => "frosty",
        58 => "full",
        59 => "gentle",
        60 => "giant",
        61 => "glad",
        62 => "glassy",
        _ => "global",
    }
}

/// The word of the first list at a position from 64 to 79.
fn first_word_4(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_4(i as int),
{
    proof {
        reveal(spec_first_4);
    }
    match i {
        64 => "golden",
        65 => "good",
        66 => "grand",
        67 => "grassy",
        68 => "great",
        69 => "green",
        70 => "handy",
        71 => "happy",
        72 => "hardy",
        73 => "high",
        74 => "hilly",
        75 => "honest",
        76 => "humble",
        77 => "ideal",
        78 => "inland",
        _ => "inner",
    }
}

/// The word of the first list at a position from 80 to 95.
fn first_word_5(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_5(i as int),
{
    proof {
        reveal(spec_first_5);
    }
    match i {
        80 => "ivory",
        81 => "jolly",
        82 => "joint",
        83 => "keen",
        84 => "kind",
        85 => "late",
        86 => "leafy",
        87 => "level",
        88 => "light",
        89 => "lilac",
        90 => "linear",
        91 => "lively",
        92 => "local",
        93 => "lofty",
        94 => "long",
        _ => "loyal",
    }
}

/// The word of the first list at a position from 96 to 111.
fn first_word_6(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_6(i as int),
{
    proof {
        reveal(spec_first_6);
    }
    match i {
        96 => "lucid",
        97 => "lucky",
        98 => "lunar",
        99 => "main",
        100 => "major",
        101 => "marine",
        102 => "mellow",
        103 => "merry",
        104 => "mild",
        105 => "minor",
        106 => "misty",
        107 => "modern",
        108 => "modest",
        109 => "mossy",
        110 => "muted",
        _ => "narrow",
    }
}

/// The word of the first list at a position from 112 to 127.
fn first_word_7(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_7(i as int),
{
    proof {
        reveal(spec_first_7);
    }
    match i {
        112 => "neat",
        113 => "new",
        114 => "nimble",
        115 => "noble",
        116 => "novel",
        117 => "oaken",
        118 => "oblong",
        119 => "ochre",
        120 => "odd",
        121 => "open",
        122 => "outer",
        123 => "oval",
        124 => "pale",
        125 => "pastel",
        126 => "patient",
        _ => "pearly",
    }
}

/// The word of the first list at a position from 128 to 143.
fn first_word_8(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_8(i as int),
{
    proof {
        reveal(spec_first_8);
    }
    match i {
        128 => "placid",
        129 => "plain",
        130 => "plucky",
        131 => "polar",
        132 => "polite",
        133 => "prime",
        134 => "proper",
        135 => "proud",
        136 => "pure",
        137 => "quick",
        138 => "quiet",
        139 => "rapid",
        140 => "rare",
        141 => "ready",
        142 => "regal",
        _ => "rich",
    }
}

/// The word of the first list at a position from 144 to 159.
fn first_word_9(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_9(i as int),
{
    proof {
        reveal(spec_first_9);
    }
    match i {
        144 => "ripe",
        145 => "rocky",
        146 => "rosy",
        147 => "round",
        148 => "royal",
        149 => "rural",
        150 => "rustic",
        151 => "sandy",
        152 => "scenic",
        153 => "sharp",
        154 => "shiny",
        155 => "silent",
        156 => "silky",
        157 => "silver",
        158 => "simple",
        _ => "sleek",
    }
}

/// The word of the first list at a position from 160 to 175.
fn first_word_10(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_10(i as int),
{
    proof {
        reveal(spec_first_10);
    }
    match i {
        160 => "slow",
        161 => "smart",
        162 => "smooth",
        163 => "snowy",
        164 => "snug",
        165 => "soft",
        166 => "solar",
        167 => "solid",
        168 => "sound",
        169 => "spare",
        170 => "spry",
        171 => "square",
        172 => "stable",
        173 => "starry",
        174 => "steady",
        _ => "steep",
    }
}

/// The word of the first list at a position from 176 to 191.
fn first_word_11(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_11(i as int),
{
    proof {
        reveal(spec_first_11);
    }
    match i {
        176 => "still",
        177 => "sturdy",
        178 => "subtle",
        179 => "sunny",
        180 => "super",
        181 => "sure",
        182 => "sweet",
        183 => "tame",
        184 => "tawny",
        185 => "tidy",
        186 => "timely",
        187 => "tiny",
        188 => "total",
        189 => "tough",
        190 => "trim",
        _ => "true",
    }
}

/// The word of the first list at a position from 192 to 207.
fn first_word_12(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_12(i as int),
{
    proof {
        reveal(spec_first_12);
    }
    match i {
        192 => "trusty",
        193 => "twin",
        194 => "upper",
        195 => "urban",
        196 => "usual",
        197 => "valid",
        198 => "vast",
        199 => "velvet",
        200 => "vivid",
        201 => "warm",
        202 => "wavy",
        203 => "whole",
        204 => "wide",
        205 => "wild",
        206 => "windy",
        _ => "wise",
    }
}

/// The word of the first list at a position from 208 to 223.
fn first_word_13(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_13(i as int),
{
    proof {
        reveal(spec_first_13);
    }
    match i {
        208 => "witty",
        209 => "woody",
        210 => "zesty",
        211 => "able",
        212 => "active",
        213 => "agile",
        214 => "airy",
        215 => "alert",
        216 => "alpine",
        217 => "ancient",
        218 => "aqua",
        219 => "arctic",
        220 => "autumn",
        221 => "awake",
        222 => "blithe",
        _ => "bonny",
    }
}

/// The word of the first list at a position from 224 to 239.
fn first_word_14(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_14(i as int),
{
    proof {
        reveal(spec_first_14);
    }
    match i {
        224 => "bouncy",
        225 => "bubbly",
        226 => "busy",
        227 => "central",
        228 => "cheery",
        229 => "chilly",
        230 => "classic",
        231 => "coastal",
        232 => "cordial",
        233 => "cosmic",
        234 => "crystal",
        235 => "curious",
        236 => "dainty",
        237 => "dashing",
        238 => "decent",
        _ => "distant",
    }
}

/// The word of the first list at a position from 240 to 255.
fn first_word_15(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first_15(i as int),
{
    proof {
        reveal(spec_first_15);
    }
    match i {
        240 => "double",
        241 => "dreamy",
        242 => "elegant",
        243 => "equal",
        244 => "expert",
        245 => "extra",
        246 => "famous",
        247 => "fancy",
        248 => "festive",
        249 => "floral",
        250 => "fluffy",
        251 => "focal",
        252 => "frugal",
        253 => "fuzzy",
        254 => "gallant",
        _ => "genial",
    }
}

/// The word of the first list at a position.
fn first_word(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_first(i as int),
{
    proof {
        reveal(spec_first);
    }
    if i < 16 {
        first_word_0(i)
    } else if i < 32 {
        first_word_1(i)
    } else if i < 48 {
        first_word_2(i)
    } else if i < 64 {
        first_word_3(i)
    } else if i < 80 {
        first_word_4(i)
    } else if i < 96 {
        first_word_5(i)
    } else if i < 112 {
        first_word_6(i)
    } else if i < 128 {
        first_word_7(i)
    } else if i < 144 {
        first_word_8(i)
    } else if i < 160 {
        first_word_9(i)
    } else if i < 176 {
        first_word_10(i)
    } else if i < 192 {
        first_word_11(i)
    } else if i < 208 {
        first_word_12(i)
    } else if i < 224 {
        first_word_13(i)
    } else if i < 240 {
        first_word_14(i)
    } else {
        first_word_15(i)
    }
}

/// The word of the second list at a position from 0 to 15.
fn second_word_0(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_0(i as int),
{
    proof {
        reveal(spec_second_0);
    }
    match i {
        0 => "acorn",
        1 => "alder",
        2 => "anchor",
        3 => "apple",
        4 => "apricot",
        5 => "arbor",
        6 => "arch",
        7 => "aspen",
        8 => "atlas",
        9 => "badger",
        10 => "bamboo",
        11 => "banner",
        12 => "barley",
        13 => "basin",
        14 => "bay",
        _ => "beacon",
    }
}

/// The word of the second list at a position from 16 to 31.
fn second_word_1(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_1(i as int),
{
    proof {
        reveal(spec_second_1);
    }
    match i {
        16 => "beech",
        17 => "bell",
        18 => "berry",
        19 => "birch",
        20 => "bison",
        21 => "bloom",
        22 => "boulder",
        23 => "bramble",
        24 => "branch",
        25 => "breeze",
        26 => "bridge",
        27 => "brook",
        28 => "bugle",
        29 => "cabin",
        30 => "canal",
        _ => "candle",
    }
}

/// The word of the second list at a position from 32 to 47.
fn second_word_2(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_2(i as int),
{
    proof {
        reveal(spec_second_2);
    }
    match i {
        32 => "canyon",
        33 => "cedar",
        34 => "chalk",
        35 => "cherry",
        36 => "cliff",
        37 => "clover",
        38 => "cloud",
        39 => "coast",
        40 => "cobalt",
        41 => "comet",
        42 => "compass",
        43 => "copper",
        44 => "cove",
        45 => "crane",
        46 => "creek",
        _ => "crest",
    }
}

/// The word of the second list at a position from 48 to 63.
fn second_word_3(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_3(i as int),
{
    proof {
        reveal(spec_second_3);
    }
    match i {
        48 => "cricket",
        49 => "cypress",
        50 => "daisy",
        51 => "dawn",
        52 => "delta",
        53 => "dew",
        54 => "dove",
        55 => "drift",
        56 => "dune",
        57 => "eagle",
        58 => "echo",
        59 => "elm",
        60 => "ember",
        61 => "falcon",
        62 => "fern",
        _ => "ferry",
    }
}

/// The word of the second list at a position from 64 to 79.
fn second_word_4(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_4(i as int),
{
    proof {
        reveal(spec_second_4);
    }
    match i {
        64 => "field",
        65 => "finch",
        66 => "fjord",
        67 => "flint",
        68 => "forest",
        69 => "fountain",
        70 => "frost",
        71 => "garden",
        72 => "garnet",
        73 => "gate",
        74 => "geyser",
        75 => "glade",
        76 => "glen",
        77 => "granite",
        78 => "grove",
        _ => "gull",
    }
}

/// The word of the second list at a position from 80 to 95.
fn second_word_5(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_5(i as int),
{
    proof {
        reveal(spec_second_5);
    }
    match i {
        80 => "harbor",
        81 => "hare",
        82 => "harvest",
        83 => "haven",
        84 => "hawk",
        85 => "heath",
        86 => "hedge",
        87 => "heron",
        88 => "hill",
        89 => "hollow",
        90 => "horizon",
        91 => "ibis",
        92 => "inlet",
        93 => "iris",
        94 => "island",
        _ => "ivy",
    }
}

/// The word of the second list at a position from 96 to 111.
fn second_word_6(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_6(i as int),
{
    proof {
        reveal(spec_second_6);
    }
    match i {
        96 => "jasper",
        97 => "juniper",
        98 => "kelp",
        99 => "kestrel",
        100 => "kettle",
        101 => "key",
        102 => "lagoon",
        103 => "lake",
        104 => "lantern",
        105 => "larch",
        106 => "lark",
        107 => "laurel",
        108 => "leaf",
        109 => "ledge",
        110 => "lichen",
        _ => "lily",
    }
}

/// The word of the second list at a position from 112 to 127.
fn second_word_7(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_7(i as int),
{
    proof {
        reveal(spec_second_7);
    }
    match i {
        112 => "linden",
        113 => "lotus",
        114 => "lynx",
        115 => "magpie",
        116 => "mallow",
        117 => "mango",
        118 => "marble",
        119 => "marsh",
        120 => "meadow",
        121 => "melon",
        122 => "mesa",
        123 => "mill",
        124 => "mint",
        125 => "moon",
        126 => "moor",
        _ => "moss",
    }
}

/// The word of the second list at a position from 128 to 143.
fn second_word_8(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_8(i as int),
{
    proof {
        reveal(spec_second_8);
    }
    match i {
        128 => "moth",
        129 => "nectar",
        130 => "nest",
        131 => "nettle",
        132 => "oak",
        133 => "oasis",
        134 => "ocean",
        135 => "onyx",
        136 => "orbit",
        137 => "orchard",
        138 => "orchid",
        139 => "osprey",
        140 => "otter",
        141 => "owl",
        142 => "oyster",
        _ => "palm",
    }
}

/// The word of the second list at a position from 144 to 159.
fn second_word_9(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_9(i as int),
{
    proof {
        reveal(spec_second_9);
    }
    match i {
        144 => "pansy",
        145 => "path",
        146 => "peak",
        147 => "pear",
        148 => "pebble",
        149 => "pelican",
        150 => "pepper",
        151 => "petal",
        152 => "pier",
        153 => "pine",
        154 => "planet",
        155 => "plateau",
        156 => "plover",
        157 => "pond",
        158 => "poplar",
        _ => "poppy",
    }
}

/// The word of the second list at a position from 160 to 175.
fn second_word_10(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_10(i as int),
{
    proof {
        reveal(spec_second_10);
    }
    match i {
        160 => "prairie",
        161 => "quail",
        162 => "quartz",
        163 => "quill",
        164 => "rain",
        165 => "raven",
        166 => "reed",
        167 => "reef",
        168 => "ridge",
        169 => "river",
        170 => "robin",
        171 => "rowan",
        172 => "saddle",
        173 => "salmon",
        174 => "sand",
        _ => "sea",
    }
}

/// The word of the second list at a position from 176 to 191.
fn second_word_11(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_11(i as int),
{
    proof {
        reveal(spec_second_11);
    }
    match i {
        176 => "seal",
        177 => "sedge",
        178 => "shell",
        179 => "shore",
        180 => "sky",
        181 => "slate",
        182 => "snow",
        183 => "sorrel",
        184 => "sparrow",
        185 => "spring",
        186 => "spruce",
        187 => "star",
        188 => "stone",
        189 => "stork",
        190 => "stream",
        _ => "summit",
    }
}

/// The word of the second list at a position from 192 to 207.
fn second_word_12(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_12(i as int),
{
    proof {
        reveal(spec_second_12);
    }
    match i {
        192 => "sun",
        193 => "swan",
        194 => "thicket",
        195 => "thistle",
        196 => "thrush",
        197 => "thyme",
        198 => "tide",
        199 => "timber",
        200 => "topaz",
        201 => "trail",
        202 => "tulip",
        203 => "tundra",
        204 => "valley",
        205 => "vine",
        206 => "violet",
        _ => "walnut",
    }
}

/// The word of the second list at a position from 208 to 223.
fn second_word_13(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_13(i as int),
{
    proof {
        reveal(spec_second_13);
    }
    match i {
        208 => "wave",
        209 => "wharf",
        210 => "wheat",
        211 => "willow",
        212 => "wind",
        213 => "wren",
        214 => "yarrow",
        215 => "yew",
        216 => "zephyr",
        217 => "zinnia",
        218 => "almond",
        219 => "anvil",
        220 => "arrow",
        221 => "aster",
        222 => "aurora",
        _ => "barn",
    }
}

/// The word of the second list at a position from 224 to 239.
fn second_word_14(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_14(i as int),
{
    proof {
        reveal(spec_second_14);
    }
    match i {
        224 => "beetle",
        225 => "bobcat",
        226 => "bonfire",
        227 => "bucket",
        228 => "burrow",
        229 => "buoy",
        230 => "cactus",
        231 => "camel",
        232 => "canoe",
        233 => "carrot",
        234 => "castle",
        235 => "cavern",
        236 => "chestnut",
        237 => "chimney",
        238 => "cinder",
        _ => "citrus",
    }
}

/// The word of the second list at a position from 240 to 255.
fn second_word_15(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second_15(i as int),
{
    proof {
        reveal(spec_second_15);
    }
    match i {
        240 => "clay",
        241 => "cocoa",
        242 => "cobble",
        243 => "condor",
        244 => "cotton",
        245 => "crag",
        246 => "crater",
        247 => "dahlia",
        248 => "dolphin",
        249 => "eddy",
        250 => "feather",
        251 => "fiddle",
        252 => "firefly",
        253 => "gazelle",
        254 => "ginger",
        _ => "glacier",
    }
}

/// The word of the second list at a position.
fn second_word(i: u16) -> (word: &'static str)
    ensures
        word@ == spec_second(i as int),
{
    proof {
        reveal(spec_second);
    }
    if i < 16 {
        second_word_0(i)
    } else if i < 32 {
        second_word_1(i)
    } else if i < 48 {
        second_word_2(i)
    } else if i < 64 {
        second_word_3(i)
    } else if i < 80 {
        second_word_4(i)
    } else if i < 96 {
        second_word_5(i)
    } else if i < 112 {
        second_word_6(i)
    } else if i < 128 {
        second_word_7(i)
    } else if i < 144 {
        second_word_8(i)
    } else if i < 160 {
        second_word_9(i)
    } else if i < 176 {
        second_word_10(i)
    } else if i < 192 {
        second_word_11(i)
    } else if i < 208 {
        second_word_12(i)
    } else if i < 224 {
        second_word_13(i)
    } else if i < 240 {
        second_word_14(i)
    } else {
        second_word_15(i)
    }
}

/// Writes the device name of two indices.
///
/// - DN-1: the name is in the language: a word of the first list, a hyphen
///   and a word of the second. An index past a list's end is reduced modulo
///   the list's length.
/// - DN-2: every byte of the name is `a` to `z` or `-`.
/// - DN-3: the name is at most 64 bytes long (at most 19).
/// - DN-5: no precondition, no panic.
///
/// The indices are the only input, so nothing of the machine or the account
/// can reach the name.
pub fn generate(i: u16, j: u16) -> (name: String)
    ensures
        name@ == spec_generate(i as int, j as int),
        // DN-1. In the language.
        spec_language(name@),
        // DN-2. One byte a character, each `a` to `z` or `-`.
        forall|k: int| 0 <= k < name@.len() ==> spec_name_char(#[trigger] name@[k]),
        vstd::utf8::encode_utf8(name@).len() == name@.len(),
        forall|k: int|
            0 <= k < name@.len() ==> #[trigger] vstd::utf8::encode_utf8(name@)[k] == name@[k] as u8,
        // DN-3. At most 64 bytes.
        7 <= name@.len() <= 19,
        vstd::utf8::encode_utf8(name@).len() <= 64,
{
    proof {
        lemma_dn1_generated_names_are_in_the_language(i as int, j as int);
        lemma_dn2_dn3_names_are_plain_and_short(i as int, j as int);
    }
    let mut name = first_word(i % 256).to_owned();
    name.push('-');
    name.push_str(second_word(j % 256));
    name
}

/// A byte with an ASCII capital letter made small.
fn fold_byte(byte: u8) -> (folded: u8)
    ensures
        folded == spec_fold(byte),
{
    match byte {
        0x41..=0x5a => byte + 0x20,
        _ => byte,
    }
}

/// Whether `word` stands in `name` at byte `at`.
fn occurs_at(name: &[u8], word: &[u8], at: usize) -> (found: bool)
    requires
        at + word@.len() <= name@.len() <= usize::MAX,
    ensures
        found == spec_occurs_at(name@, word@, at as int),
{
    let len = word.len();
    let mut k: usize = 0;
    while k < len
        invariant
            len == word@.len(),
            at + len <= name@.len() <= usize::MAX,
            k <= len,
            forall|t: int|
                0 <= t < k ==> spec_fold(name@[at + t]) == spec_fold(#[trigger] word@[t]),
        decreases len - k,
    {
        if fold_byte(name[at + k]) != fold_byte(word[k]) {
            return false;
        }
        k += 1;
    }
    true
}

/// Whether a word that is not empty occurs in `name`.
fn contains_folded(name: &[u8], word: &[u8]) -> (found: bool)
    requires
        word@.len() > 0,
    ensures
        found == spec_contains_folded(name@, word@),
{
    let name_len = name.len();
    let word_len = word.len();
    if word_len > name_len {
        return false;
    }
    let last = name_len - word_len;
    let mut at: usize = 0;
    while at <= last
        invariant
            name_len == name@.len(),
            word_len == word@.len(),
            0 < word_len <= name_len,
            last == name_len - word_len,
            at <= last + 1,
            forall|t: int| 0 <= t < at ==> !spec_occurs_at(name@, word@, t),
        decreases last + 1 - at,
    {
        if occurs_at(name, word, at) {
            return true;
        }
        at += 1;
    }
    false
}

/// Checks a device name the user typed against the strings the user would
/// not want to publish.
///
/// - DN-6: the verdict is `Flagged(k)` exactly when entry `k` of `avoid` is
///   the first one that is not empty and occurs in `name`, ASCII letters
///   compared without their case, and `Clear` when no entry does. An empty
///   entry flags nothing.
/// - DN-7: the answer is a verdict. The function returns no name, so the
///   shell sends the user's text or nothing.
/// - DN-8: no precondition, no panic, for any UTF-8 name and any list.
pub fn check_typed(name: &str, avoid: &[String]) -> (verdict: Verdict)
    ensures
        verdict matches Verdict::Flagged(k) ==> spec_flags(name@, spec_texts(avoid@), k as int)
            && forall|j: int| 0 <= j < k ==> !spec_flags(name@, spec_texts(avoid@), j),
        verdict is Clear ==> forall|k: int| !spec_flags(name@, spec_texts(avoid@), k),
{
    let bytes = name.as_bytes();
    let count = avoid.len();
    let mut k: usize = 0;
    while k < count
        invariant
            count == avoid@.len(),
            k <= count,
            bytes@ == vstd::utf8::encode_utf8(name@),
            forall|j: int| 0 <= j < k ==> !spec_flags(name@, spec_texts(avoid@), j),
        decreases count - k,
    {
        let entry = avoid[k].as_str();
        let word = entry.as_bytes();
        let word_len = word.len();
        proof {
            lemma_text_and_bytes_are_empty_together(avoid@[k as int]@);
        }
        if word_len != 0 && contains_folded(bytes, word) {
            return Verdict::Flagged(k);
        }
        k += 1;
    }
    Verdict::Clear
}

/// A text has no byte exactly when it has no character.
proof fn lemma_text_and_bytes_are_empty_together(text: Seq<char>)
    ensures
        vstd::utf8::encode_utf8(text).len() == 0 <==> text.len() == 0,
{
    if text.len() > 0 {
        assert(vstd::utf8::encode_utf8(text) == vstd::utf8::encode_scalar(text[0] as u32)
            + vstd::utf8::encode_utf8(text.drop_first()));
        assert(vstd::utf8::encode_scalar(text[0] as u32).len() >= 1);
    }
}

/// DN-2, DN-3. Words 0 to 15 of the first list are plain.
proof fn lemma_first_words_are_plain_0(i: int)
    ensures
        spec_word_ok(spec_first_0(i)),
{
    reveal(spec_first_0);
    reveal_strlit("amber");
    reveal_strlit("ample");
    reveal_strlit("arid");
    reveal_strlit("ashen");
    reveal_strlit("azure");
    reveal_strlit("balmy");
    reveal_strlit("basic");
    reveal_strlit("bold");
    reveal_strlit("brave");
    reveal_strlit("breezy");
    reveal_strlit("brief");
    reveal_strlit("bright");
    reveal_strlit("brisk");
    reveal_strlit("broad");
    reveal_strlit("bronze");
    reveal_strlit("calm");
}

/// DN-2, DN-3. Words 16 to 31 of the first list are plain.
proof fn lemma_first_words_are_plain_1(i: int)
    ensures
        spec_word_ok(spec_first_1(i)),
{
    reveal(spec_first_1);
    reveal_strlit("candid");
    reveal_strlit("chief");
    reveal_strlit("civil");
    reveal_strlit("clean");
    reveal_strlit("clear");
    reveal_strlit("close");
    reveal_strlit("cool");
    reveal_strlit("cosy");
    reveal_strlit("crisp");
    reveal_strlit("cubic");
    reveal_strlit("curly");
    reveal_strlit("daily");
    reveal_strlit("dapper");
    reveal_strlit("deep");
    reveal_strlit("deft");
    reveal_strlit("dense");
}

/// DN-2, DN-3. Words 32 to 47 of the first list are plain.
proof fn lemma_first_words_are_plain_2(i: int)
    ensures
        spec_word_ok(spec_first_2(i)),
{
    reveal(spec_first_2);
    reveal_strlit("dewy");
    reveal_strlit("direct");
    reveal_strlit("dusky");
    reveal_strlit("dusty");
    reveal_strlit("eager");
    reveal_strlit("early");
    reveal_strlit("earthy");
    reveal_strlit("easy");
    reveal_strlit("even");
    reveal_strlit("exact");
    reveal_strlit("faint");
    reveal_strlit("fair");
    reveal_strlit("far");
    reveal_strlit("fast");
    reveal_strlit("fine");
    reveal_strlit("firm");
}

/// DN-2, DN-3. Words 48 to 63 of the first list are plain.
proof fn lemma_first_words_are_plain_3(i: int)
    ensures
        spec_word_ok(spec_first_3(i)),
{
    reveal(spec_first_3);
    reveal_strlit("first");
    reveal_strlit("flat");
    reveal_strlit("fleet");
    reveal_strlit("fluid");
    reveal_strlit("fond");
    reveal_strlit("formal");
    reveal_strlit("frank");
    reveal_strlit("free");
    reveal_strlit("fresh");
    reveal_strlit("frosty");
    reveal_strlit("full");
    reveal_strlit("gentle");
    reveal_strlit("giant");
    reveal_strlit("glad");
    reveal_strlit("glassy");
    reveal_strlit("global");
}

/// DN-2, DN-3. Words 64 to 79 of the first list are plain.
proof fn lemma_first_words_are_plain_4(i: int)
    ensures
        spec_word_ok(spec_first_4(i)),
{
    reveal(spec_first_4);
    reveal_strlit("golden");
    reveal_strlit("good");
    reveal_strlit("grand");
    reveal_strlit("grassy");
    reveal_strlit("great");
    reveal_strlit("green");
    reveal_strlit("handy");
    reveal_strlit("happy");
    reveal_strlit("hardy");
    reveal_strlit("high");
    reveal_strlit("hilly");
    reveal_strlit("honest");
    reveal_strlit("humble");
    reveal_strlit("ideal");
    reveal_strlit("inland");
    reveal_strlit("inner");
}

/// DN-2, DN-3. Words 80 to 95 of the first list are plain.
proof fn lemma_first_words_are_plain_5(i: int)
    ensures
        spec_word_ok(spec_first_5(i)),
{
    reveal(spec_first_5);
    reveal_strlit("ivory");
    reveal_strlit("jolly");
    reveal_strlit("joint");
    reveal_strlit("keen");
    reveal_strlit("kind");
    reveal_strlit("late");
    reveal_strlit("leafy");
    reveal_strlit("level");
    reveal_strlit("light");
    reveal_strlit("lilac");
    reveal_strlit("linear");
    reveal_strlit("lively");
    reveal_strlit("local");
    reveal_strlit("lofty");
    reveal_strlit("long");
    reveal_strlit("loyal");
}

/// DN-2, DN-3. Words 96 to 111 of the first list are plain.
proof fn lemma_first_words_are_plain_6(i: int)
    ensures
        spec_word_ok(spec_first_6(i)),
{
    reveal(spec_first_6);
    reveal_strlit("lucid");
    reveal_strlit("lucky");
    reveal_strlit("lunar");
    reveal_strlit("main");
    reveal_strlit("major");
    reveal_strlit("marine");
    reveal_strlit("mellow");
    reveal_strlit("merry");
    reveal_strlit("mild");
    reveal_strlit("minor");
    reveal_strlit("misty");
    reveal_strlit("modern");
    reveal_strlit("modest");
    reveal_strlit("mossy");
    reveal_strlit("muted");
    reveal_strlit("narrow");
}

/// DN-2, DN-3. Words 112 to 127 of the first list are plain.
proof fn lemma_first_words_are_plain_7(i: int)
    ensures
        spec_word_ok(spec_first_7(i)),
{
    reveal(spec_first_7);
    reveal_strlit("neat");
    reveal_strlit("new");
    reveal_strlit("nimble");
    reveal_strlit("noble");
    reveal_strlit("novel");
    reveal_strlit("oaken");
    reveal_strlit("oblong");
    reveal_strlit("ochre");
    reveal_strlit("odd");
    reveal_strlit("open");
    reveal_strlit("outer");
    reveal_strlit("oval");
    reveal_strlit("pale");
    reveal_strlit("pastel");
    reveal_strlit("patient");
    reveal_strlit("pearly");
}

/// DN-2, DN-3. Words 128 to 143 of the first list are plain.
proof fn lemma_first_words_are_plain_8(i: int)
    ensures
        spec_word_ok(spec_first_8(i)),
{
    reveal(spec_first_8);
    reveal_strlit("placid");
    reveal_strlit("plain");
    reveal_strlit("plucky");
    reveal_strlit("polar");
    reveal_strlit("polite");
    reveal_strlit("prime");
    reveal_strlit("proper");
    reveal_strlit("proud");
    reveal_strlit("pure");
    reveal_strlit("quick");
    reveal_strlit("quiet");
    reveal_strlit("rapid");
    reveal_strlit("rare");
    reveal_strlit("ready");
    reveal_strlit("regal");
    reveal_strlit("rich");
}

/// DN-2, DN-3. Words 144 to 159 of the first list are plain.
proof fn lemma_first_words_are_plain_9(i: int)
    ensures
        spec_word_ok(spec_first_9(i)),
{
    reveal(spec_first_9);
    reveal_strlit("ripe");
    reveal_strlit("rocky");
    reveal_strlit("rosy");
    reveal_strlit("round");
    reveal_strlit("royal");
    reveal_strlit("rural");
    reveal_strlit("rustic");
    reveal_strlit("sandy");
    reveal_strlit("scenic");
    reveal_strlit("sharp");
    reveal_strlit("shiny");
    reveal_strlit("silent");
    reveal_strlit("silky");
    reveal_strlit("silver");
    reveal_strlit("simple");
    reveal_strlit("sleek");
}

/// DN-2, DN-3. Words 160 to 175 of the first list are plain.
proof fn lemma_first_words_are_plain_10(i: int)
    ensures
        spec_word_ok(spec_first_10(i)),
{
    reveal(spec_first_10);
    reveal_strlit("slow");
    reveal_strlit("smart");
    reveal_strlit("smooth");
    reveal_strlit("snowy");
    reveal_strlit("snug");
    reveal_strlit("soft");
    reveal_strlit("solar");
    reveal_strlit("solid");
    reveal_strlit("sound");
    reveal_strlit("spare");
    reveal_strlit("spry");
    reveal_strlit("square");
    reveal_strlit("stable");
    reveal_strlit("starry");
    reveal_strlit("steady");
    reveal_strlit("steep");
}

/// DN-2, DN-3. Words 176 to 191 of the first list are plain.
proof fn lemma_first_words_are_plain_11(i: int)
    ensures
        spec_word_ok(spec_first_11(i)),
{
    reveal(spec_first_11);
    reveal_strlit("still");
    reveal_strlit("sturdy");
    reveal_strlit("subtle");
    reveal_strlit("sunny");
    reveal_strlit("super");
    reveal_strlit("sure");
    reveal_strlit("sweet");
    reveal_strlit("tame");
    reveal_strlit("tawny");
    reveal_strlit("tidy");
    reveal_strlit("timely");
    reveal_strlit("tiny");
    reveal_strlit("total");
    reveal_strlit("tough");
    reveal_strlit("trim");
    reveal_strlit("true");
}

/// DN-2, DN-3. Words 192 to 207 of the first list are plain.
proof fn lemma_first_words_are_plain_12(i: int)
    ensures
        spec_word_ok(spec_first_12(i)),
{
    reveal(spec_first_12);
    reveal_strlit("trusty");
    reveal_strlit("twin");
    reveal_strlit("upper");
    reveal_strlit("urban");
    reveal_strlit("usual");
    reveal_strlit("valid");
    reveal_strlit("vast");
    reveal_strlit("velvet");
    reveal_strlit("vivid");
    reveal_strlit("warm");
    reveal_strlit("wavy");
    reveal_strlit("whole");
    reveal_strlit("wide");
    reveal_strlit("wild");
    reveal_strlit("windy");
    reveal_strlit("wise");
}

/// DN-2, DN-3. Words 208 to 223 of the first list are plain.
proof fn lemma_first_words_are_plain_13(i: int)
    ensures
        spec_word_ok(spec_first_13(i)),
{
    reveal(spec_first_13);
    reveal_strlit("witty");
    reveal_strlit("woody");
    reveal_strlit("zesty");
    reveal_strlit("able");
    reveal_strlit("active");
    reveal_strlit("agile");
    reveal_strlit("airy");
    reveal_strlit("alert");
    reveal_strlit("alpine");
    reveal_strlit("ancient");
    reveal_strlit("aqua");
    reveal_strlit("arctic");
    reveal_strlit("autumn");
    reveal_strlit("awake");
    reveal_strlit("blithe");
    reveal_strlit("bonny");
}

/// DN-2, DN-3. Words 224 to 239 of the first list are plain.
proof fn lemma_first_words_are_plain_14(i: int)
    ensures
        spec_word_ok(spec_first_14(i)),
{
    reveal(spec_first_14);
    reveal_strlit("bouncy");
    reveal_strlit("bubbly");
    reveal_strlit("busy");
    reveal_strlit("central");
    reveal_strlit("cheery");
    reveal_strlit("chilly");
    reveal_strlit("classic");
    reveal_strlit("coastal");
    reveal_strlit("cordial");
    reveal_strlit("cosmic");
    reveal_strlit("crystal");
    reveal_strlit("curious");
    reveal_strlit("dainty");
    reveal_strlit("dashing");
    reveal_strlit("decent");
    reveal_strlit("distant");
}

/// DN-2, DN-3. Words 240 to 255 of the first list are plain.
proof fn lemma_first_words_are_plain_15(i: int)
    ensures
        spec_word_ok(spec_first_15(i)),
{
    reveal(spec_first_15);
    reveal_strlit("double");
    reveal_strlit("dreamy");
    reveal_strlit("elegant");
    reveal_strlit("equal");
    reveal_strlit("expert");
    reveal_strlit("extra");
    reveal_strlit("famous");
    reveal_strlit("fancy");
    reveal_strlit("festive");
    reveal_strlit("floral");
    reveal_strlit("fluffy");
    reveal_strlit("focal");
    reveal_strlit("frugal");
    reveal_strlit("fuzzy");
    reveal_strlit("gallant");
    reveal_strlit("genial");
}

/// DN-2, DN-3. Every word of the first list is plain: 3 to 9 letters `a` to
/// `z`.
proof fn lemma_first_words_are_plain(i: int)
    ensures
        spec_word_ok(spec_first(i)),
{
    reveal(spec_first);
    if i < 16 {
        lemma_first_words_are_plain_0(i);
    } else if i < 32 {
        lemma_first_words_are_plain_1(i);
    } else if i < 48 {
        lemma_first_words_are_plain_2(i);
    } else if i < 64 {
        lemma_first_words_are_plain_3(i);
    } else if i < 80 {
        lemma_first_words_are_plain_4(i);
    } else if i < 96 {
        lemma_first_words_are_plain_5(i);
    } else if i < 112 {
        lemma_first_words_are_plain_6(i);
    } else if i < 128 {
        lemma_first_words_are_plain_7(i);
    } else if i < 144 {
        lemma_first_words_are_plain_8(i);
    } else if i < 160 {
        lemma_first_words_are_plain_9(i);
    } else if i < 176 {
        lemma_first_words_are_plain_10(i);
    } else if i < 192 {
        lemma_first_words_are_plain_11(i);
    } else if i < 208 {
        lemma_first_words_are_plain_12(i);
    } else if i < 224 {
        lemma_first_words_are_plain_13(i);
    } else if i < 240 {
        lemma_first_words_are_plain_14(i);
    } else {
        lemma_first_words_are_plain_15(i);
    }
}

/// DN-2, DN-3. Words 0 to 15 of the second list are plain.
proof fn lemma_second_words_are_plain_0(i: int)
    ensures
        spec_word_ok(spec_second_0(i)),
{
    reveal(spec_second_0);
    reveal_strlit("acorn");
    reveal_strlit("alder");
    reveal_strlit("anchor");
    reveal_strlit("apple");
    reveal_strlit("apricot");
    reveal_strlit("arbor");
    reveal_strlit("arch");
    reveal_strlit("aspen");
    reveal_strlit("atlas");
    reveal_strlit("badger");
    reveal_strlit("bamboo");
    reveal_strlit("banner");
    reveal_strlit("barley");
    reveal_strlit("basin");
    reveal_strlit("bay");
    reveal_strlit("beacon");
}

/// DN-2, DN-3. Words 16 to 31 of the second list are plain.
proof fn lemma_second_words_are_plain_1(i: int)
    ensures
        spec_word_ok(spec_second_1(i)),
{
    reveal(spec_second_1);
    reveal_strlit("beech");
    reveal_strlit("bell");
    reveal_strlit("berry");
    reveal_strlit("birch");
    reveal_strlit("bison");
    reveal_strlit("bloom");
    reveal_strlit("boulder");
    reveal_strlit("bramble");
    reveal_strlit("branch");
    reveal_strlit("breeze");
    reveal_strlit("bridge");
    reveal_strlit("brook");
    reveal_strlit("bugle");
    reveal_strlit("cabin");
    reveal_strlit("canal");
    reveal_strlit("candle");
}

/// DN-2, DN-3. Words 32 to 47 of the second list are plain.
proof fn lemma_second_words_are_plain_2(i: int)
    ensures
        spec_word_ok(spec_second_2(i)),
{
    reveal(spec_second_2);
    reveal_strlit("canyon");
    reveal_strlit("cedar");
    reveal_strlit("chalk");
    reveal_strlit("cherry");
    reveal_strlit("cliff");
    reveal_strlit("clover");
    reveal_strlit("cloud");
    reveal_strlit("coast");
    reveal_strlit("cobalt");
    reveal_strlit("comet");
    reveal_strlit("compass");
    reveal_strlit("copper");
    reveal_strlit("cove");
    reveal_strlit("crane");
    reveal_strlit("creek");
    reveal_strlit("crest");
}

/// DN-2, DN-3. Words 48 to 63 of the second list are plain.
proof fn lemma_second_words_are_plain_3(i: int)
    ensures
        spec_word_ok(spec_second_3(i)),
{
    reveal(spec_second_3);
    reveal_strlit("cricket");
    reveal_strlit("cypress");
    reveal_strlit("daisy");
    reveal_strlit("dawn");
    reveal_strlit("delta");
    reveal_strlit("dew");
    reveal_strlit("dove");
    reveal_strlit("drift");
    reveal_strlit("dune");
    reveal_strlit("eagle");
    reveal_strlit("echo");
    reveal_strlit("elm");
    reveal_strlit("ember");
    reveal_strlit("falcon");
    reveal_strlit("fern");
    reveal_strlit("ferry");
}

/// DN-2, DN-3. Words 64 to 79 of the second list are plain.
proof fn lemma_second_words_are_plain_4(i: int)
    ensures
        spec_word_ok(spec_second_4(i)),
{
    reveal(spec_second_4);
    reveal_strlit("field");
    reveal_strlit("finch");
    reveal_strlit("fjord");
    reveal_strlit("flint");
    reveal_strlit("forest");
    reveal_strlit("fountain");
    reveal_strlit("frost");
    reveal_strlit("garden");
    reveal_strlit("garnet");
    reveal_strlit("gate");
    reveal_strlit("geyser");
    reveal_strlit("glade");
    reveal_strlit("glen");
    reveal_strlit("granite");
    reveal_strlit("grove");
    reveal_strlit("gull");
}

/// DN-2, DN-3. Words 80 to 95 of the second list are plain.
proof fn lemma_second_words_are_plain_5(i: int)
    ensures
        spec_word_ok(spec_second_5(i)),
{
    reveal(spec_second_5);
    reveal_strlit("harbor");
    reveal_strlit("hare");
    reveal_strlit("harvest");
    reveal_strlit("haven");
    reveal_strlit("hawk");
    reveal_strlit("heath");
    reveal_strlit("hedge");
    reveal_strlit("heron");
    reveal_strlit("hill");
    reveal_strlit("hollow");
    reveal_strlit("horizon");
    reveal_strlit("ibis");
    reveal_strlit("inlet");
    reveal_strlit("iris");
    reveal_strlit("island");
    reveal_strlit("ivy");
}

/// DN-2, DN-3. Words 96 to 111 of the second list are plain.
proof fn lemma_second_words_are_plain_6(i: int)
    ensures
        spec_word_ok(spec_second_6(i)),
{
    reveal(spec_second_6);
    reveal_strlit("jasper");
    reveal_strlit("juniper");
    reveal_strlit("kelp");
    reveal_strlit("kestrel");
    reveal_strlit("kettle");
    reveal_strlit("key");
    reveal_strlit("lagoon");
    reveal_strlit("lake");
    reveal_strlit("lantern");
    reveal_strlit("larch");
    reveal_strlit("lark");
    reveal_strlit("laurel");
    reveal_strlit("leaf");
    reveal_strlit("ledge");
    reveal_strlit("lichen");
    reveal_strlit("lily");
}

/// DN-2, DN-3. Words 112 to 127 of the second list are plain.
proof fn lemma_second_words_are_plain_7(i: int)
    ensures
        spec_word_ok(spec_second_7(i)),
{
    reveal(spec_second_7);
    reveal_strlit("linden");
    reveal_strlit("lotus");
    reveal_strlit("lynx");
    reveal_strlit("magpie");
    reveal_strlit("mallow");
    reveal_strlit("mango");
    reveal_strlit("marble");
    reveal_strlit("marsh");
    reveal_strlit("meadow");
    reveal_strlit("melon");
    reveal_strlit("mesa");
    reveal_strlit("mill");
    reveal_strlit("mint");
    reveal_strlit("moon");
    reveal_strlit("moor");
    reveal_strlit("moss");
}

/// DN-2, DN-3. Words 128 to 143 of the second list are plain.
proof fn lemma_second_words_are_plain_8(i: int)
    ensures
        spec_word_ok(spec_second_8(i)),
{
    reveal(spec_second_8);
    reveal_strlit("moth");
    reveal_strlit("nectar");
    reveal_strlit("nest");
    reveal_strlit("nettle");
    reveal_strlit("oak");
    reveal_strlit("oasis");
    reveal_strlit("ocean");
    reveal_strlit("onyx");
    reveal_strlit("orbit");
    reveal_strlit("orchard");
    reveal_strlit("orchid");
    reveal_strlit("osprey");
    reveal_strlit("otter");
    reveal_strlit("owl");
    reveal_strlit("oyster");
    reveal_strlit("palm");
}

/// DN-2, DN-3. Words 144 to 159 of the second list are plain.
proof fn lemma_second_words_are_plain_9(i: int)
    ensures
        spec_word_ok(spec_second_9(i)),
{
    reveal(spec_second_9);
    reveal_strlit("pansy");
    reveal_strlit("path");
    reveal_strlit("peak");
    reveal_strlit("pear");
    reveal_strlit("pebble");
    reveal_strlit("pelican");
    reveal_strlit("pepper");
    reveal_strlit("petal");
    reveal_strlit("pier");
    reveal_strlit("pine");
    reveal_strlit("planet");
    reveal_strlit("plateau");
    reveal_strlit("plover");
    reveal_strlit("pond");
    reveal_strlit("poplar");
    reveal_strlit("poppy");
}

/// DN-2, DN-3. Words 160 to 175 of the second list are plain.
proof fn lemma_second_words_are_plain_10(i: int)
    ensures
        spec_word_ok(spec_second_10(i)),
{
    reveal(spec_second_10);
    reveal_strlit("prairie");
    reveal_strlit("quail");
    reveal_strlit("quartz");
    reveal_strlit("quill");
    reveal_strlit("rain");
    reveal_strlit("raven");
    reveal_strlit("reed");
    reveal_strlit("reef");
    reveal_strlit("ridge");
    reveal_strlit("river");
    reveal_strlit("robin");
    reveal_strlit("rowan");
    reveal_strlit("saddle");
    reveal_strlit("salmon");
    reveal_strlit("sand");
    reveal_strlit("sea");
}

/// DN-2, DN-3. Words 176 to 191 of the second list are plain.
proof fn lemma_second_words_are_plain_11(i: int)
    ensures
        spec_word_ok(spec_second_11(i)),
{
    reveal(spec_second_11);
    reveal_strlit("seal");
    reveal_strlit("sedge");
    reveal_strlit("shell");
    reveal_strlit("shore");
    reveal_strlit("sky");
    reveal_strlit("slate");
    reveal_strlit("snow");
    reveal_strlit("sorrel");
    reveal_strlit("sparrow");
    reveal_strlit("spring");
    reveal_strlit("spruce");
    reveal_strlit("star");
    reveal_strlit("stone");
    reveal_strlit("stork");
    reveal_strlit("stream");
    reveal_strlit("summit");
}

/// DN-2, DN-3. Words 192 to 207 of the second list are plain.
proof fn lemma_second_words_are_plain_12(i: int)
    ensures
        spec_word_ok(spec_second_12(i)),
{
    reveal(spec_second_12);
    reveal_strlit("sun");
    reveal_strlit("swan");
    reveal_strlit("thicket");
    reveal_strlit("thistle");
    reveal_strlit("thrush");
    reveal_strlit("thyme");
    reveal_strlit("tide");
    reveal_strlit("timber");
    reveal_strlit("topaz");
    reveal_strlit("trail");
    reveal_strlit("tulip");
    reveal_strlit("tundra");
    reveal_strlit("valley");
    reveal_strlit("vine");
    reveal_strlit("violet");
    reveal_strlit("walnut");
}

/// DN-2, DN-3. Words 208 to 223 of the second list are plain.
proof fn lemma_second_words_are_plain_13(i: int)
    ensures
        spec_word_ok(spec_second_13(i)),
{
    reveal(spec_second_13);
    reveal_strlit("wave");
    reveal_strlit("wharf");
    reveal_strlit("wheat");
    reveal_strlit("willow");
    reveal_strlit("wind");
    reveal_strlit("wren");
    reveal_strlit("yarrow");
    reveal_strlit("yew");
    reveal_strlit("zephyr");
    reveal_strlit("zinnia");
    reveal_strlit("almond");
    reveal_strlit("anvil");
    reveal_strlit("arrow");
    reveal_strlit("aster");
    reveal_strlit("aurora");
    reveal_strlit("barn");
}

/// DN-2, DN-3. Words 224 to 239 of the second list are plain.
proof fn lemma_second_words_are_plain_14(i: int)
    ensures
        spec_word_ok(spec_second_14(i)),
{
    reveal(spec_second_14);
    reveal_strlit("beetle");
    reveal_strlit("bobcat");
    reveal_strlit("bonfire");
    reveal_strlit("bucket");
    reveal_strlit("burrow");
    reveal_strlit("buoy");
    reveal_strlit("cactus");
    reveal_strlit("camel");
    reveal_strlit("canoe");
    reveal_strlit("carrot");
    reveal_strlit("castle");
    reveal_strlit("cavern");
    reveal_strlit("chestnut");
    reveal_strlit("chimney");
    reveal_strlit("cinder");
    reveal_strlit("citrus");
}

/// DN-2, DN-3. Words 240 to 255 of the second list are plain.
proof fn lemma_second_words_are_plain_15(i: int)
    ensures
        spec_word_ok(spec_second_15(i)),
{
    reveal(spec_second_15);
    reveal_strlit("clay");
    reveal_strlit("cocoa");
    reveal_strlit("cobble");
    reveal_strlit("condor");
    reveal_strlit("cotton");
    reveal_strlit("crag");
    reveal_strlit("crater");
    reveal_strlit("dahlia");
    reveal_strlit("dolphin");
    reveal_strlit("eddy");
    reveal_strlit("feather");
    reveal_strlit("fiddle");
    reveal_strlit("firefly");
    reveal_strlit("gazelle");
    reveal_strlit("ginger");
    reveal_strlit("glacier");
}

/// DN-2, DN-3. Every word of the second list is plain: 3 to 9 letters `a` to
/// `z`.
proof fn lemma_second_words_are_plain(i: int)
    ensures
        spec_word_ok(spec_second(i)),
{
    reveal(spec_second);
    if i < 16 {
        lemma_second_words_are_plain_0(i);
    } else if i < 32 {
        lemma_second_words_are_plain_1(i);
    } else if i < 48 {
        lemma_second_words_are_plain_2(i);
    } else if i < 64 {
        lemma_second_words_are_plain_3(i);
    } else if i < 80 {
        lemma_second_words_are_plain_4(i);
    } else if i < 96 {
        lemma_second_words_are_plain_5(i);
    } else if i < 112 {
        lemma_second_words_are_plain_6(i);
    } else if i < 128 {
        lemma_second_words_are_plain_7(i);
    } else if i < 144 {
        lemma_second_words_are_plain_8(i);
    } else if i < 160 {
        lemma_second_words_are_plain_9(i);
    } else if i < 176 {
        lemma_second_words_are_plain_10(i);
    } else if i < 192 {
        lemma_second_words_are_plain_11(i);
    } else if i < 208 {
        lemma_second_words_are_plain_12(i);
    } else if i < 224 {
        lemma_second_words_are_plain_13(i);
    } else if i < 240 {
        lemma_second_words_are_plain_14(i);
    } else {
        lemma_second_words_are_plain_15(i);
    }
}

/// DN-1. Language: for all indices the generated name is in the language,
/// with each index reduced modulo the list's length.
pub proof fn lemma_dn1_generated_names_are_in_the_language(i: int, j: int)
    requires
        0 <= i,
        0 <= j,
    ensures
        spec_language(spec_generate(i, j)),
        spec_generate(i, j) == spec_generate(i % 256, j % 256),
        spec_generate(i, j) == spec_first(i % 256).push('-') + spec_second(j % 256),
{
    assert(spec_generate(i, j) == spec_first(i % 256).push('-') + spec_second(j % 256));
}

/// DN-2, DN-3. Alphabet and length: every character of a generated name is
/// `a` to `z` or `-`, the name has 7 to 19 characters, and its UTF-8 bytes
/// are its characters, one byte each, so it is at most 64 bytes long.
pub proof fn lemma_dn2_dn3_names_are_plain_and_short(i: int, j: int)
    requires
        0 <= i,
        0 <= j,
    ensures
        forall|k: int|
            0 <= k < spec_generate(i, j).len() ==> spec_name_char(
                #[trigger] spec_generate(i, j)[k],
            ),
        7 <= spec_generate(i, j).len() <= 19,
        vstd::utf8::encode_utf8(spec_generate(i, j)).len() == spec_generate(i, j).len(),
        forall|k: int|
            0 <= k < spec_generate(i, j).len() ==> #[trigger] vstd::utf8::encode_utf8(
                spec_generate(i, j),
            )[k] == spec_generate(i, j)[k] as u8,
        vstd::utf8::encode_utf8(spec_generate(i, j)).len() <= 64,
{
    lemma_first_words_are_plain(i % 256);
    lemma_second_words_are_plain(j % 256);
    let name = spec_generate(i, j);
    let first = spec_first(i % 256);
    let second = spec_second(j % 256);
    assert(name == first.push('-') + second);
    assert forall|k: int| 0 <= k < name.len() implies spec_name_char(#[trigger] name[k]) by {
        if k < first.len() {
            assert(name[k] == first[k]);
        } else if k == first.len() {
            assert(name[k] == '-');
        } else {
            assert(name[k] == second[k - first.len() - 1]);
        }
    }
    assert(vstd::utf8::is_ascii_chars(name)) by {
        assert forall|k: int| 0 <= k < name.len() implies '\0' <= #[trigger] name[k]
            <= '\u{7f}' by {
            assert(spec_name_char(name[k]));
        }
    }
    vstd::utf8::is_ascii_chars_encode_utf8(name);
}

/// DN-4. Coverage: every name of the language is generated by some pair of
/// indices.
pub proof fn lemma_dn4_every_name_is_generated(name: Seq<char>)
    requires
        spec_language(name),
    ensures
        exists|i: u16, j: u16| name == #[trigger] spec_generate(i as int, j as int),
{
    let (i, j) = choose|i: int, j: int|
        #![trigger spec_first(i), spec_second(j)]
        0 <= i < 256 && 0 <= j < 256 && name == spec_first(i).push('-') + spec_second(j);
    assert(name == spec_generate(i as u16 as int, j as u16 as int));
}

/// DN-6. What flags a name: an entry flags a name exactly when it is an
/// entry of the list, is not empty, and stands somewhere in the name's
/// UTF-8 bytes.
pub proof fn lemma_dn6_what_flags_a_name(name: Seq<char>, avoid: Seq<Seq<char>>, k: int)
    ensures
        spec_flags(name, avoid, k) <==> 0 <= k < avoid.len() && avoid[k].len() > 0 && exists|
            at: int,
        | #[trigger]
            spec_occurs_at(vstd::utf8::encode_utf8(name), vstd::utf8::encode_utf8(avoid[k]), at),
        !(0 <= k < avoid.len()) ==> !spec_flags(name, avoid, k),
        0 <= k < avoid.len() && avoid[k].len() == 0 ==> !spec_flags(name, avoid, k),
{
}

/// DN-6. What standing in a name means: the word fits at the position and
/// every byte equals the name's byte there once ASCII capital letters are
/// made small. Folding changes the bytes of `A` to `Z` and no other.
pub proof fn lemma_dn6_what_occurs(name: Seq<u8>, word: Seq<u8>, at: int)
    ensures
        spec_occurs_at(name, word, at) <==> 0 <= at && at + word.len() <= name.len() && forall|
            t: int,
        |
            0 <= t < word.len() ==> spec_fold(name[at + t]) == spec_fold(#[trigger] word[t]),
        forall|byte: u8| #[trigger]
            spec_fold(byte) == (if 0x41 <= byte <= 0x5a {
                (byte + 0x20) as u8
            } else {
                byte
            }),
{
}

/// DN-6. What standing in a name means, said of pieces and not of bytes:
/// write the ASCII capital letters of both texts small, and the entry
/// stands in the name exactly when some piece of the name is the entry.
/// Both sides are made small, the piece is as long as the entry and in one
/// part, and no byte but `A` to `Z` changes.
pub proof fn lemma_dn6_an_entry_is_a_piece_of_the_name(name: Seq<u8>, word: Seq<u8>)
    ensures
        ({
            let small = |byte: u8|
                if b'A' <= byte && byte <= b'Z' {
                    (byte + 32) as u8
                } else {
                    byte
                };
            spec_contains_folded(name, word) <==> exists|from: int|
                0 <= from <= name.len() - word.len() && (#[trigger] name.subrange(
                    from,
                    from + word.len(),
                )).map_values(small) == word.map_values(small)
        }),
{
    let small = |byte: u8|
        if b'A' <= byte && byte <= b'Z' {
            (byte + 32) as u8
        } else {
            byte
        };
    assert forall|from: int| 0 <= from <= name.len() - word.len() implies (spec_occurs_at(
        name,
        word,
        from,
    ) <==> (#[trigger] name.subrange(from, from + word.len())).map_values(small) == word.map_values(
        small,
    )) by {
        let piece = name.subrange(from, from + word.len());
        if spec_occurs_at(name, word, from) {
            assert(piece.map_values(small) =~= word.map_values(small));
        }
        if piece.map_values(small) == word.map_values(small) {
            assert forall|k: int| 0 <= k < word.len() implies spec_fold(name[from + k])
                == spec_fold(#[trigger] word[k]) by {
                assert(piece.map_values(small)[k] == word.map_values(small)[k]);
            }
        }
    }
    if spec_contains_folded(name, word) {
        let from = choose|from: int| #[trigger] spec_occurs_at(name, word, from);
        assert(name.subrange(from, from + word.len()).map_values(small) == word.map_values(small));
    }
}

/// DN-6 in values, for the list `sam`, an empty entry and `Hs.ex`. `SAMs-PC`
/// and `my-saM` hold the first entry, at the name's start and at its end,
/// with the capitals in the name; `s-am` holds it in two parts and `sa` is
/// shorter, so neither is flagged. `at hS.EX` holds the third, with capitals
/// on both sides, and `hs-ex` does not. The empty entry flags no name, and
/// no position outside the list does. At the ends of the alphabet: `A` is
/// `a` and `Z` is `z`, while `@` is not the byte 32 above it, nor is `[`;
/// and `É` is not `é`, whose two bytes in UTF-8 are no ASCII letters.
pub proof fn lemma_dn6_names_in_values(name: Seq<char>)
    ensures
        ({
            let avoid = seq![
                seq!['s', 'a', 'm'],
                Seq::<char>::empty(),
                seq!['H', 's', '.', 'e', 'x'],
            ];
            &&& spec_flags(seq!['S', 'A', 'M', 's', '-', 'P', 'C'], avoid, 0)
            &&& spec_flags(seq!['m', 'y', '-', 's', 'a', 'M'], avoid, 0)
            &&& !spec_flags(seq!['s', '-', 'a', 'm'], avoid, 0)
            &&& !spec_flags(seq!['s', 'a'], avoid, 0)
            &&& spec_flags(seq!['a', 't', ' ', 'h', 'S', '.', 'E', 'X'], avoid, 2)
            &&& !spec_flags(seq!['h', 's', '-', 'e', 'x'], avoid, 2)
            &&& !spec_flags(name, avoid, 1)
            &&& !spec_flags(name, avoid, -1)
            &&& !spec_flags(name, avoid, 3)
        }),
        spec_contains_folded(seq![0x41u8], seq![0x61u8]),
        spec_contains_folded(seq![0x61u8], seq![0x41u8]),
        spec_contains_folded(seq![0x5au8], seq![0x7au8]),
        !spec_contains_folded(seq![0x40u8], seq![0x60u8]),
        !spec_contains_folded(seq![0x5bu8], seq![0x7bu8]),
        !spec_contains_folded(seq![0xc3u8, 0x89u8], seq![0xc3u8, 0xa9u8]),
{
    let sam = seq!['s', 'a', 'm'];
    let host = seq!['H', 's', '.', 'e', 'x'];
    let start = seq!['S', 'A', 'M', 's', '-', 'P', 'C'];
    let end = seq!['m', 'y', '-', 's', 'a', 'M'];
    let split = seq!['s', '-', 'a', 'm'];
    let short = seq!['s', 'a'];
    let at_host = seq!['a', 't', ' ', 'h', 'S', '.', 'E', 'X'];
    let no_host = seq!['h', 's', '-', 'e', 'x'];
    vstd::utf8::is_ascii_chars_encode_utf8(sam);
    let sam_bytes = vstd::utf8::encode_utf8(sam);
    vstd::utf8::is_ascii_chars_encode_utf8(host);
    let host_bytes = vstd::utf8::encode_utf8(host);
    vstd::utf8::is_ascii_chars_encode_utf8(start);
    let start_bytes = vstd::utf8::encode_utf8(start);
    vstd::utf8::is_ascii_chars_encode_utf8(end);
    let end_bytes = vstd::utf8::encode_utf8(end);
    vstd::utf8::is_ascii_chars_encode_utf8(split);
    let split_bytes = vstd::utf8::encode_utf8(split);
    vstd::utf8::is_ascii_chars_encode_utf8(short);
    vstd::utf8::is_ascii_chars_encode_utf8(at_host);
    let at_host_bytes = vstd::utf8::encode_utf8(at_host);
    vstd::utf8::is_ascii_chars_encode_utf8(no_host);
    let no_host_bytes = vstd::utf8::encode_utf8(no_host);
    assert(spec_occurs_at(start_bytes, sam_bytes, 0));
    assert(spec_occurs_at(end_bytes, sam_bytes, 3));
    assert(spec_occurs_at(at_host_bytes, host_bytes, 3));
    assert forall|at: int| !#[trigger] spec_occurs_at(split_bytes, sam_bytes, at) by {
        // The hyphen stands at place 1: against `a` from 0, against `s` from 1.
        if at == 0 {
            assert(spec_fold(split_bytes[at + 1]) != spec_fold(sam_bytes[1]));
        } else if at == 1 {
            assert(spec_fold(split_bytes[at]) != spec_fold(sam_bytes[0]));
        }
    }
    lemma_one_byte_apart(no_host_bytes, host_bytes, 2);
    lemma_one_byte_apart(seq![0x40u8], seq![0x60u8], 0);
    lemma_one_byte_apart(seq![0x5bu8], seq![0x7bu8], 0);
    lemma_one_byte_apart(seq![0xc3u8, 0x89u8], seq![0xc3u8, 0xa9u8], 1);
    assert(spec_occurs_at(seq![0x41u8], seq![0x61u8], 0));
    assert(spec_occurs_at(seq![0x61u8], seq![0x41u8], 0));
    assert(spec_occurs_at(seq![0x5au8], seq![0x7au8], 0));
}

/// A word as long as the name does not occur in it when the two differ at
/// one place, their capital letters made small.
proof fn lemma_one_byte_apart(name: Seq<u8>, word: Seq<u8>, place: int)
    requires
        name.len() == word.len(),
        0 <= place < word.len(),
        spec_fold(name[place]) != spec_fold(word[place]),
    ensures
        !spec_contains_folded(name, word),
{
    if spec_contains_folded(name, word) {
        let at = choose|at: int| #[trigger] spec_occurs_at(name, word, at);
        assert(spec_fold(name[at + place]) == spec_fold(word[place]));
    }
}

} // verus!
