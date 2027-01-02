// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which parts of a text are drawn as emoji, and in which face: component 50
//! of [verification.md](../../../docs/verification.md), properties EP-1 to
//! EP-8 (D133, D212, Q411).
//!
//! The shell splits a text into grapheme clusters and looks up each
//! character's `Emoji` and `Emoji_Presentation` properties (EX-3), and passes
//! one [`EmojiChar`] per character, and whether the text is a reaction key.
//! [`emoji_runs`] decides, cluster by cluster, whether it is drawn as emoji or
//! as text by Unicode's presentation rule (UTS #51) as D133 states it, with
//! D133's rule for reaction keys (Q411, answered 2026-12-21), which face each emoji
//! cluster takes from
//! the `appearance.icons.emoji` setting and two facts of the platform, and merges
//! consecutive clusters of one face into [`Run`]s of characters. The shell
//! gives every run whose face is not [`Face::Text`] that face's family.
//!
//! The contract is stated against `spec_char_faces`, the face of each
//! character, and a second time in literal terms over the characters' codes
//! and flags, property by property. The lemmas at the end state the design's
//! examples in values, that clusters are drawn apart from each other, that
//! the setting never decides whether a cluster is emoji, and that a reaction
//! key only draws more clusters as emoji than prose does.
use vstd::prelude::*;

verus! {

/// One character of the text, as the shell reads it (EX-3). Its `Debug`
/// prints the three flags, never the code: it is a message's.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EmojiChar {
    /// The character's code point (`c as u32`). The core relies on no range:
    /// any value is taken and compared as a number.
    pub code: u32,
    /// Whether the character has `Emoji=Yes`.
    pub emoji: bool,
    /// Whether the character has `Emoji_Presentation=Yes`.
    pub presentation: bool,
    /// Whether a grapheme cluster starts at the character. The text's first
    /// character starts the first cluster whatever this says.
    pub starts_cluster: bool,
}

/// What the text is, which decides whether D133's rule for reaction keys
/// applies to it (EP-8, Q411).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    /// Any text but a reaction key: message text, names, the picker.
    Prose,
    /// The key of a reaction (`m.annotation`), as shown on the reaction.
    ReactionKey,
}

/// The `appearance.icons.emoji` setting (D133, D212).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EmojiSetting {
    /// The platform's emoji face, the default.
    System,
    /// The bundled Twemoji face.
    Twemoji,
    /// The bundled OpenMoji face.
    OpenMoji,
    /// The bundled Noto face (D212).
    Noto,
    /// The bundled Blobmoji face (D212).
    Blobmoji,
}

/// Two facts of the platform the window is drawn on (D133).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EmojiPlatform {
    /// Whether the bundled colour faces (Twemoji, OpenMoji, Noto, Blobmoji)
    /// are drawn in colour here.
    pub bundled_colour: bool,
    /// Whether the platform's emoji face has country flags.
    pub system_flags: bool,
}

/// The face a run is drawn in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Face {
    /// Text: the run keeps the face the text had.
    Text,
    /// The platform's emoji face.
    System,
    /// The bundled Twemoji face.
    Twemoji,
    /// The bundled OpenMoji face.
    OpenMoji,
    /// The bundled Noto face (D212).
    Noto,
    /// The bundled Blobmoji face (D212).
    Blobmoji,
}

/// A run of consecutive characters drawn in one face.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Run {
    /// How many characters of the input the run holds, at least one.
    pub chars: usize,
    /// The face the run is drawn in.
    pub face: Face,
}

/// EP-3. Whether a cluster starts at place `k`: the text's first character
/// starts one whatever its flag says, and every other character starts one
/// exactly when its `starts_cluster` is set.
pub closed spec fn spec_starts(text: Seq<EmojiChar>, k: int) -> bool {
    k == 0 || text[k].starts_cluster
}

/// EP-3. The place of the first character of the cluster that holds place
/// `k`: the nearest start at or before `k`.
pub closed spec fn spec_cluster_start(text: Seq<EmojiChar>, k: int) -> int
    decreases k,
{
    if k <= 0 {
        0
    } else if spec_starts(text, k) {
        k
    } else {
        spec_cluster_start(text, k - 1)
    }
}

/// EP-3. The place of the next start at or after `j`, or the text's length
/// when none is left.
pub closed spec fn spec_next_start(text: Seq<EmojiChar>, j: int) -> int
    decreases text.len() - j,
{
    if j >= text.len() {
        text.len() as int
    } else if spec_starts(text, j) {
        j
    } else {
        spec_next_start(text, j + 1)
    }
}

/// EP-3. The end of the cluster that starts at `s`: the place after its last
/// character.
pub closed spec fn spec_cluster_end(text: Seq<EmojiChar>, s: int) -> int {
    spec_next_start(text, s + 1)
}

/// EP-4. Whether a code point is one of the marks that make an emoji
/// sequence: the keycap `U+20E3`, an emoji modifier `U+1F3FB` to `U+1F3FF`,
/// the zero-width joiner `U+200D` or a tag character `U+E0020` to `U+E007F`.
pub closed spec fn spec_mark(code: u32) -> bool {
    ||| code == 0x20E3
    ||| 0x1F3FB <= code <= 0x1F3FF
    ||| code == 0x200D
    ||| 0xE0020 <= code <= 0xE007F
}

/// EP-4. Whether a mark is among the places `j` to `e - 1`.
pub closed spec fn spec_holds_mark(text: Seq<EmojiChar>, j: int, e: int) -> bool
    decreases e - j,
{
    if j >= e {
        false
    } else {
        spec_mark(text[j].code) || spec_holds_mark(text, j + 1, e)
    }
}

/// EP-4, EP-8. Whether the cluster from `s` to `e - 1` is drawn as emoji
/// (UTS #51 as D133 states it): its first character has `Emoji=Yes`, its
/// second, if it has one, is not `U+FE0E`, and either the first has
/// `Emoji_Presentation=Yes`, or the second is `U+FE0F`, or a mark follows the
/// first character in the cluster, or, in a reaction key, the first character
/// is not ASCII.
pub closed spec fn spec_is_emoji(text: Seq<EmojiChar>, s: int, e: int, kind: TextKind) -> bool {
    &&& text[s].emoji
    &&& !(s + 1 < e && text[s + 1].code == 0xFE0E)
    &&& {
        ||| text[s].presentation
        ||| (s + 1 < e && text[s + 1].code == 0xFE0F)
        ||| spec_holds_mark(text, s + 1, e)
        ||| (kind == TextKind::ReactionKey && text[s].code >= 0x80)
    }
}

/// EP-6. Whether a regional indicator, `U+1F1E6` to `U+1F1FF`.
pub closed spec fn spec_regional(code: u32) -> bool {
    0x1F1E6 <= code <= 0x1F1FF
}

/// EP-6. Whether the cluster from `s` to `e - 1` is a flag: its first two
/// characters are regional indicators, or its first is `U+1F3F4` and its
/// second a tag character.
pub closed spec fn spec_is_flag(text: Seq<EmojiChar>, s: int, e: int) -> bool {
    &&& s + 1 < e
    &&& {
        ||| (spec_regional(text[s].code) && spec_regional(text[s + 1].code))
        ||| (text[s].code == 0x1F3F4 && 0xE0020 <= text[s + 1].code <= 0xE007F)
    }
}

/// EP-5, EP-6. The face of a cluster: `Text` for a text cluster; for an emoji
/// cluster the setting's face, but `System` in place of a bundled face where
/// bundled colour faces are not drawn; and where the setting is `System`, a
/// flag takes `Twemoji` where the platform's face has no flags and bundled
/// colour faces are drawn. A bundled face fallen back to `System` never takes
/// `Twemoji` for a flag, as bundled colour faces are then not drawn.
pub closed spec fn spec_face(
    setting: EmojiSetting,
    platform: EmojiPlatform,
    emoji: bool,
    flag: bool,
) -> Face {
    if !emoji {
        Face::Text
    } else {
        let chosen = match setting {
            EmojiSetting::System => Face::System,
            EmojiSetting::Twemoji => if platform.bundled_colour {
                Face::Twemoji
            } else {
                Face::System
            },
            EmojiSetting::OpenMoji => if platform.bundled_colour {
                Face::OpenMoji
            } else {
                Face::System
            },
            EmojiSetting::Noto => if platform.bundled_colour {
                Face::Noto
            } else {
                Face::System
            },
            EmojiSetting::Blobmoji => if platform.bundled_colour {
                Face::Blobmoji
            } else {
                Face::System
            },
        };
        if chosen == Face::System && flag && !platform.system_flags && platform.bundled_colour {
            Face::Twemoji
        } else {
            chosen
        }
    }
}

/// EP-3 to EP-6, EP-8. The face of the cluster that starts at `s`.
pub closed spec fn spec_cluster_face(
    text: Seq<EmojiChar>,
    s: int,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
) -> Face {
    let e = spec_cluster_end(text, s);
    spec_face(setting, platform, spec_is_emoji(text, s, e, kind), spec_is_flag(text, s, e))
}

/// EP-3 to EP-6, EP-8. The face of each character of the text: the face of
/// the cluster that holds it.
pub closed spec fn spec_char_faces(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
) -> Seq<Face> {
    Seq::new(
        text.len(),
        |k: int| spec_cluster_face(text, spec_cluster_start(text, k), kind, setting, platform),
    )
}

/// EP-1. How many characters the runs hold together.
pub open spec fn spec_total(runs: Seq<Run>) -> nat
    decreases runs.len(),
{
    if runs.len() == 0 {
        0
    } else {
        spec_total(runs.drop_last()) + runs[runs.len() - 1].chars as nat
    }
}

/// EP-1. The runs spelled out character by character: each run's face once
/// for each character it holds, in order.
pub open spec fn spec_expand(runs: Seq<Run>) -> Seq<Face>
    decreases runs.len(),
{
    if runs.len() == 0 {
        Seq::empty()
    } else {
        let last = runs[runs.len() - 1];
        spec_expand(runs.drop_last()) + Seq::new(last.chars as nat, |_k: int| last.face)
    }
}

/// A character for the lemmas' examples: its code, its two properties and
/// whether a cluster starts at it.
pub open spec fn spec_char(
    code: u32,
    emoji: bool,
    presentation: bool,
    starts_cluster: bool,
) -> EmojiChar {
    EmojiChar { code, emoji, presentation, starts_cluster }
}

/// A platform for the lemmas' examples.
pub open spec fn spec_platform(bundled_colour: bool, system_flags: bool) -> EmojiPlatform {
    EmojiPlatform { bundled_colour, system_flags }
}

// What follows up to `emoji_runs` is the proof's own: private specification
// functions, and the exec helpers `emoji_runs` is built from, each proved
// against the specification function it computes.
// EP-4. Whether every character is ASCII without `Emoji_Presentation`, as the
// premise of the contract's clause on ASCII text writes it.
spec fn spec_ascii(text: Seq<EmojiChar>) -> bool {
    forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]).code < 0x80 && !text[k].presentation
}

// EP-8. Whether every character is ASCII or lacks `Emoji`, as the premise of
// the third clause of `lemma_ep8_a_key_only_adds_emoji` writes it.
spec fn spec_no_key_emoji(text: Seq<EmojiChar>) -> bool {
    forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]).code < 0x80 || !text[k].emoji
}

// The face of a text that is a single cluster.
spec fn spec_one_face(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
) -> Face {
    spec_face(
        setting,
        platform,
        spec_is_emoji(text, 0, text.len() as int, kind),
        spec_is_flag(text, 0, text.len() as int),
    )
}

// The loop of `emoji_runs` once its runs reach place `i`: `i` is the text's
// end or a cluster start, and the runs spell out the faces of the places
// before `i` and keep EP-1, EP-2, EP-3's clause on run starts and the clause
// on ASCII text.
#[verifier::opaque]
spec fn spec_runs_ok(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    runs: Seq<Run>,
    i: int,
) -> bool {
    &&& 0 <= i <= text.len()
    &&& i < text.len() ==> spec_starts(text, i)
    &&& spec_expand(runs) == spec_char_faces(text, kind, setting, platform).take(i)
    &&& spec_total(runs) == i
    &&& (runs.len() == 0 <==> i == 0)
    &&& forall|r: int| 0 <= r < runs.len() ==> (#[trigger] runs[r]).chars >= 1
    &&& forall|r: int, q: int|
        #![trigger runs[r], runs[q]]
        0 <= r && q == r + 1 && q < runs.len() ==> runs[r].face != runs[q].face
    &&& forall|r: int|
        #![trigger spec_total(runs.take(r))]
        0 < r < runs.len() ==> {
            &&& 0 < spec_total(runs.take(r)) < i
            &&& text[spec_total(runs.take(r)) as int].starts_cluster
        }
    &&& spec_ascii(text) ==> forall|r: int|
        0 <= r < runs.len() ==> (#[trigger] runs[r]).face == Face::Text
}

// Whether `code` lies from `low` to `high`, both included.
fn in_range(code: u32, low: u32, high: u32) -> (r: bool)
    ensures
        r == (low <= code <= high),
{
    if code < low {
        false
    } else {
        code <= high
    }
}

// EP-4. `spec_mark`.
fn is_mark(code: u32) -> (r: bool)
    ensures
        r == spec_mark(code),
{
    let modifier = in_range(code, 0x1F3FB, 0x1F3FF);
    let tag = in_range(code, 0xE0020, 0xE007F);
    code == 0x20E3 || modifier || code == 0x200D || tag
}

// EP-4. `spec_holds_mark` over the places `from` to `end - 1`.
fn holds_mark(text: &[EmojiChar], from: usize, end: usize) -> (r: bool)
    requires
        from <= end <= text@.len(),
    ensures
        r == spec_holds_mark(text@, from as int, end as int),
{
    let mut j = from;
    while j < end
        invariant
            from <= j <= end <= text@.len(),
            spec_holds_mark(text@, from as int, end as int) == spec_holds_mark(
                text@,
                j as int,
                end as int,
            ),
        decreases end - j,
    {
        if is_mark(text[j].code) {
            return true;
        }
        j += 1;
    }
    false
}

// EP-3. The end of the cluster that starts at `s`: `spec_cluster_end`.
fn cluster_end(text: &[EmojiChar], s: usize) -> (e: usize)
    requires
        s < text@.len(),
    ensures
        e == spec_cluster_end(text@, s as int),
        s < e <= text@.len(),
{
    let mut j = s + 1;
    while j < text.len() && !text[j].starts_cluster
        invariant
            s < j <= text@.len(),
            spec_next_start(text@, j as int) == spec_next_start(text@, s as int + 1),
        decreases text@.len() - j,
    {
        j += 1;
    }
    j
}

// EP-4, EP-8. `spec_is_emoji` for the cluster from `s` to `e - 1`.
fn cluster_is_emoji(text: &[EmojiChar], s: usize, e: usize, kind: TextKind) -> (r: bool)
    requires
        s < e <= text@.len(),
    ensures
        r == spec_is_emoji(text@, s as int, e as int, kind),
{
    let first = text[s];
    let second_text = s + 1 < e && text[s + 1].code == 0xFE0E;
    let second_emoji = s + 1 < e && text[s + 1].code == 0xFE0F;
    let mark = holds_mark(text, s + 1, e);
    let key = matches!(kind, TextKind::ReactionKey) && first.code >= 0x80;
    first.emoji && !second_text && (first.presentation || second_emoji || mark || key)
}

// EP-6. `spec_is_flag` for the cluster from `s` to `e - 1`.
fn cluster_is_flag(text: &[EmojiChar], s: usize, e: usize) -> (r: bool)
    requires
        s < e <= text@.len(),
    ensures
        r == spec_is_flag(text@, s as int, e as int),
{
    if s + 1 < e {
        let first = text[s].code;
        let second = text[s + 1].code;
        let first_regional = in_range(first, 0x1F1E6, 0x1F1FF);
        let second_regional = in_range(second, 0x1F1E6, 0x1F1FF);
        let second_tag = in_range(second, 0xE0020, 0xE007F);
        (first_regional && second_regional) || (first == 0x1F3F4 && second_tag)
    } else {
        false
    }
}

// EP-5, EP-6. `spec_face`.
fn face_of(setting: EmojiSetting, platform: EmojiPlatform, emoji: bool, flag: bool) -> (face: Face)
    ensures
        face == spec_face(setting, platform, emoji, flag),
{
    if emoji {
        match setting {
            EmojiSetting::System => {
                if flag && !platform.system_flags && platform.bundled_colour {
                    Face::Twemoji
                } else {
                    Face::System
                }
            },
            EmojiSetting::Twemoji => {
                if platform.bundled_colour {
                    Face::Twemoji
                } else {
                    Face::System
                }
            },
            EmojiSetting::OpenMoji => {
                if platform.bundled_colour {
                    Face::OpenMoji
                } else {
                    Face::System
                }
            },
            EmojiSetting::Noto => {
                if platform.bundled_colour {
                    Face::Noto
                } else {
                    Face::System
                }
            },
            EmojiSetting::Blobmoji => {
                if platform.bundled_colour {
                    Face::Blobmoji
                } else {
                    Face::System
                }
            },
        }
    } else {
        Face::Text
    }
}

// Whether two faces are the same.
fn same_face(a: Face, b: Face) -> (r: bool)
    ensures
        r == (a == b),
{
    match a {
        Face::Text => matches!(b, Face::Text),
        Face::System => matches!(b, Face::System),
        Face::Twemoji => matches!(b, Face::Twemoji),
        Face::OpenMoji => matches!(b, Face::OpenMoji),
        Face::Noto => matches!(b, Face::Noto),
        Face::Blobmoji => matches!(b, Face::Blobmoji),
    }
}

/// Splits a text into the runs it is drawn in (D133).
///
/// - EP-1: every run holds at least one character, and the runs hold the
///   text's characters, each once and in order; an empty text has no runs.
/// - EP-2: two runs next to each other have different faces.
/// - EP-3: a cluster starts at the first character and at every character
///   whose `starts_cluster` is set; every character of a cluster has the
///   cluster's face, so no run ends inside a cluster.
/// - EP-4: a cluster is emoji exactly when its first character has
///   `Emoji=Yes`, its second is not `U+FE0E`, and the first has
///   `Emoji_Presentation=Yes`, or the second is `U+FE0F`, or a keycap, an
///   emoji modifier, a zero-width joiner or a tag character follows the first
///   in the cluster, or EP-8 makes it emoji; every other cluster is `Text`.
/// - EP-5: an emoji cluster takes the setting's face, and `System` in place of
///   `Twemoji`, `OpenMoji`, `Noto` or `Blobmoji` where `bundled_colour` is
///   false.
/// - EP-6: under `System`, a flag cluster (two regional indicators, or
///   `U+1F3F4` and a tag character) takes `Twemoji` exactly where the
///   platform's face has no flags and `bundled_colour` is true.
/// - EP-7: no precondition, no panic, for any codes and flags.
/// - EP-8: in a reaction key, a cluster whose first character has
///   `Emoji=Yes` and is not ASCII, and whose second is not `U+FE0E`, is emoji
///   (D133's rule, the owner's answer to Q411); in prose it follows EP-4 alone.
pub fn emoji_runs(
    text: &Vec<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
) -> (runs: Vec<Run>)
    ensures
        spec_expand(runs@) == spec_char_faces(text@, kind, setting, platform),
        // What follows is said of the answer itself, in literal terms over the
        // characters' codes and flags, and without `spec_char_faces`.
        // EP-1. No run is empty, and the runs hold the text.
        forall|i: int| 0 <= i < runs@.len() ==> (#[trigger] runs@[i]).chars >= 1,
        spec_total(runs@) == text@.len(),
        runs@.len() == 0 <==> text@.len() == 0,
        // EP-2. Runs are longest.
        forall|i: int|
            0 <= i && i + 1 < runs@.len() ==> (#[trigger] runs@[i]).face != runs@[i + 1].face,
        // EP-3. A run starts only where a cluster starts.
        forall|i: int|
            #![trigger spec_total(runs@.take(i))]
            0 < i < runs@.len() ==> {
                &&& 0 < spec_total(runs@.take(i)) < text@.len()
                &&& text@[spec_total(runs@.take(i)) as int].starts_cluster
            },
        // EP-3. A character that starts no cluster has the face of the one
        // before it.
        forall|m: int|
            0 < m < text@.len() && !(#[trigger] text@[m]).starts_cluster ==> spec_expand(runs@)[m]
                == spec_expand(runs@)[m - 1],
        // EP-4, EP-8. An emoji cluster's first character has Emoji=Yes, its
        // second is not U+FE0E, and the first has Emoji_Presentation=Yes, or
        // the second is U+FE0F, or a mark follows the first in the cluster,
        // or the text is a reaction key and the first is not ASCII.
        forall|k: int|
            0 <= k < text@.len() && (k == 0 || (#[trigger] text@[k]).starts_cluster) && spec_expand(
                runs@,
            )[k] != Face::Text ==> {
                &&& text@[k].emoji
                &&& !(k + 1 < text@.len() && !text@[k + 1].starts_cluster && text@[k + 1].code
                    == 0xFE0E)
                &&& {
                    ||| text@[k].presentation
                    ||| (k + 1 < text@.len() && !text@[k + 1].starts_cluster && text@[k + 1].code
                        == 0xFE0F)
                    ||| exists|j: int|
                        #![trigger text@[j]]
                        k < j < text@.len() && (forall|m: int|
                            k < m <= j ==> !(#[trigger] text@[m]).starts_cluster) && (text@[j].code
                            == 0x20E3 || (0x1F3FB <= text@[j].code <= 0x1F3FF) || text@[j].code
                            == 0x200D || (0xE0020 <= text@[j].code <= 0xE007F))
                    ||| (kind == TextKind::ReactionKey && text@[k].code >= 0x80)
                }
            },
        // EP-4. Emoji_Presentation=Yes, with no U+FE0E second, is emoji.
        forall|k: int|
            0 <= k < text@.len() && (k == 0 || (#[trigger] text@[k]).starts_cluster)
                && text@[k].emoji && text@[k].presentation && !(k + 1 < text@.len() && !text@[k
                + 1].starts_cluster && text@[k + 1].code == 0xFE0E) ==> spec_expand(runs@)[k]
                != Face::Text,
        // EP-4. Emoji=Yes with U+FE0F second is emoji.
        forall|k: int|
            0 <= k < text@.len() && (k == 0 || (#[trigger] text@[k]).starts_cluster)
                && text@[k].emoji && k + 1 < text@.len() && !text@[k + 1].starts_cluster && text@[k
                + 1].code == 0xFE0F ==> spec_expand(runs@)[k] != Face::Text,
        // EP-4. Emoji=Yes, no U+FE0E second, and a keycap, a modifier, a
        // zero-width joiner or a tag character later in the cluster is emoji.
        forall|k: int, j: int|
            #![trigger text@[k], text@[j]]
            {
                &&& 0 <= k
                &&& k < j < text@.len()
                &&& (k == 0 || text@[k].starts_cluster)
                &&& (forall|m: int| k < m <= j ==> !(#[trigger] text@[m]).starts_cluster)
                &&& text@[k].emoji
                &&& text@[k + 1].code != 0xFE0E
                &&& {
                    ||| text@[j].code == 0x20E3
                    ||| 0x1F3FB <= text@[j].code <= 0x1F3FF
                    ||| text@[j].code == 0x200D
                    ||| 0xE0020 <= text@[j].code <= 0xE007F
                }
            } ==> spec_expand(runs@)[k] != Face::Text,
        // EP-8. In a reaction key, Emoji=Yes above ASCII, with no U+FE0E
        // second, is emoji, in every cluster of the key.
        forall|k: int|
            {
                &&& 0 <= k < text@.len()
                &&& (k == 0 || (#[trigger] text@[k]).starts_cluster)
                &&& kind == TextKind::ReactionKey
                &&& text@[k].emoji
                &&& text@[k].code >= 0x80
                &&& !(k + 1 < text@.len() && !text@[k + 1].starts_cluster && text@[k + 1].code
                    == 0xFE0E)
            } ==> spec_expand(runs@)[k] != Face::Text,
        // EP-4, EP-8. A text of ASCII characters without Emoji_Presentation is
        // text, a reaction key too: every marker and selector lies above
        // ASCII, and the rule for keys leaves ASCII out.
        (forall|k: int|
            0 <= k < text@.len() ==> (#[trigger] text@[k]).code < 0x80 && !text@[k].presentation)
            ==> {
            &&& runs@.len() <= 1
            &&& forall|i: int| 0 <= i < runs@.len() ==> (#[trigger] runs@[i]).face == Face::Text
        },
        // EP-5. The face of an emoji character: System where bundled faces
        // are not drawn, otherwise the setting's face; under System, System or
        // Twemoji, and System alone where the platform's face has flags.
        forall|k: int|
            0 <= k < text@.len() && (#[trigger] spec_expand(runs@)[k]) != Face::Text ==> {
                &&& !platform.bundled_colour ==> spec_expand(runs@)[k] == Face::System
                &&& platform.bundled_colour && setting == EmojiSetting::Twemoji ==> spec_expand(
                    runs@,
                )[k] == Face::Twemoji
                &&& platform.bundled_colour && setting == EmojiSetting::OpenMoji ==> spec_expand(
                    runs@,
                )[k] == Face::OpenMoji
                &&& platform.bundled_colour && setting == EmojiSetting::Noto ==> spec_expand(
                    runs@,
                )[k] == Face::Noto
                &&& platform.bundled_colour && setting == EmojiSetting::Blobmoji ==> spec_expand(
                    runs@,
                )[k] == Face::Blobmoji
                &&& setting == EmojiSetting::System ==> (spec_expand(runs@)[k] == Face::System
                    || spec_expand(runs@)[k] == Face::Twemoji)
                &&& setting == EmojiSetting::System && platform.system_flags ==> spec_expand(
                    runs@,
                )[k] == Face::System
            },
        // EP-6. Under System, with bundled faces drawn and no flags in the
        // platform's face, an emoji cluster is Twemoji exactly when it is a
        // flag: two regional indicators, or U+1F3F4 and a tag character.
        forall|k: int|
            {
                &&& 0 <= k < text@.len()
                &&& (k == 0 || (#[trigger] text@[k]).starts_cluster)
                &&& setting == EmojiSetting::System
                &&& platform.bundled_colour
                &&& !platform.system_flags
                &&& spec_expand(runs@)[k] != Face::Text
            } ==> (spec_expand(runs@)[k] == Face::Twemoji <==> {
                &&& k + 1 < text@.len()
                &&& !text@[k + 1].starts_cluster
                &&& {
                    ||| (0x1F1E6 <= text@[k].code <= 0x1F1FF && 0x1F1E6 <= text@[k + 1].code
                        <= 0x1F1FF)
                    ||| (text@[k].code == 0x1F3F4 && 0xE0020 <= text@[k + 1].code <= 0xE007F)
                }
            }),
{
    // One pass over the clusters: each cluster's face is computed from its
    // characters, and added to the last run when that run has the same face,
    // or as a new run otherwise.
    let chars = text.as_slice();
    let n = chars.len();
    let mut runs: Vec<Run> = Vec::new();
    let mut i: usize = 0;
    proof {
        lemma_runs_begin(text@, kind, setting, platform);
    }
    while i < n
        invariant
            n == text@.len(),
            chars@ == text@,
            i <= n,
            spec_runs_ok(text@, kind, setting, platform, runs@, i as int),
        decreases n - i,
    {
        let e = cluster_end(chars, i);
        let emoji = cluster_is_emoji(chars, i, e, kind);
        let flag = cluster_is_flag(chars, i, e);
        let face = face_of(setting, platform, emoji, flag);
        let len = runs.len();
        if len > 0 && same_face(runs[len - 1].face, face) {
            let last = runs[len - 1];
            proof {
                lemma_runs_last(text@, kind, setting, platform, runs@, i as int);
            }
            let grown = Run { chars: last.chars + (e - i), face };
            proof {
                lemma_runs_grow(text@, kind, setting, platform, runs@, i as int, grown);
            }
            runs.set(len - 1, grown);
        } else {
            let fresh = Run { chars: e - i, face };
            proof {
                lemma_runs_push(text@, kind, setting, platform, runs@, i as int, fresh);
            }
            runs.push(fresh);
        }
        i = e;
    }
    proof {
        lemma_runs_end(text@, kind, setting, platform, runs@);
        lemma_faces_follow(text@, kind, setting, platform, spec_expand(runs@));
        lemma_faces_emoji_rule(text@, kind, setting, platform, spec_expand(runs@));
        lemma_faces_made_emoji(text@, kind, setting, platform, spec_expand(runs@));
        lemma_faces_ep5(text@, kind, setting, platform, spec_expand(runs@));
        lemma_faces_flags(text@, kind, setting, platform, spec_expand(runs@));
    }
    runs
}

// The proof's lemmas follow, up to the property lemmas.
// EP-3. The cluster that holds place `k` starts at or before it, at a start.
proof fn lemma_cluster_start_bounds(text: Seq<EmojiChar>, k: int)
    requires
        0 <= k,
    ensures
        0 <= spec_cluster_start(text, k) <= k,
        spec_starts(text, spec_cluster_start(text, k)),
    decreases k,
{
    if k > 0 && !spec_starts(text, k) {
        lemma_cluster_start_bounds(text, k - 1);
    }
}

// EP-3. The next start at or after `j` lies from `j` to the text's end, no
// place before it is a start, and it is a start unless it is the end.
proof fn lemma_next_start(text: Seq<EmojiChar>, j: int)
    requires
        0 <= j <= text.len(),
    ensures
        j <= spec_next_start(text, j) <= text.len(),
        forall|m: int| j <= m < spec_next_start(text, j) ==> !(#[trigger] spec_starts(text, m)),
        spec_next_start(text, j) < text.len() ==> spec_starts(text, spec_next_start(text, j)),
    decreases text.len() - j,
{
    if j < text.len() && !spec_starts(text, j) {
        lemma_next_start(text, j + 1);
    }
}

// EP-3. A place of the cluster that starts at `s` has its cluster start there.
proof fn lemma_cluster_start_in(text: Seq<EmojiChar>, s: int, k: int)
    requires
        0 <= s <= k < text.len(),
        spec_starts(text, s),
        k < spec_next_start(text, s + 1),
    ensures
        spec_cluster_start(text, k) == s,
    decreases k - s,
{
    if k > s {
        lemma_next_start(text, s + 1);
        assert(!spec_starts(text, k));
        lemma_cluster_start_in(text, s, k - 1);
    }
}

// EP-4. A mark at a place from `j` to `e - 1` makes `spec_holds_mark` true.
proof fn lemma_mark_found(text: Seq<EmojiChar>, j: int, e: int, m: int)
    requires
        j <= m < e,
        spec_mark(text[m].code),
    ensures
        spec_holds_mark(text, j, e),
    decreases m - j,
{
    if j < m {
        lemma_mark_found(text, j + 1, e, m);
    }
}

// EP-4. Where `spec_holds_mark` is true, a place from `j` to `e - 1` holds a
// mark.
proof fn lemma_mark_witness(text: Seq<EmojiChar>, j: int, e: int) -> (m: int)
    requires
        spec_holds_mark(text, j, e),
    ensures
        j <= m < e,
        spec_mark(text[m].code),
    decreases e - j,
{
    if spec_mark(text[j].code) {
        j
    } else {
        lemma_mark_witness(text, j + 1, e)
    }
}

// EP-3. `spec_holds_mark` reads only the places it is given: over the places
// of another text that hold the same characters, it answers the same.
proof fn lemma_holds_mark_shift(
    x: Seq<EmojiChar>,
    y: Seq<EmojiChar>,
    j: int,
    e: int,
    j2: int,
    e2: int,
)
    requires
        e2 - j2 == e - j,
        forall|m: int| j <= m < e ==> #[trigger] x[m] == y[m - j + j2],
    ensures
        spec_holds_mark(x, j, e) == spec_holds_mark(y, j2, e2),
    decreases e - j,
{
    if j < e {
        assert(x[j] == y[j2]);
        lemma_holds_mark_shift(x, y, j + 1, e, j2 + 1, e2);
    }
}

// EP-3. Whether a cluster is emoji, and whether it is a flag, depends on its
// own characters alone.
proof fn lemma_cluster_shift(
    x: Seq<EmojiChar>,
    y: Seq<EmojiChar>,
    s: int,
    e: int,
    s2: int,
    e2: int,
    kind: TextKind,
)
    requires
        0 <= s < e,
        e2 - s2 == e - s,
        forall|m: int| s <= m < e ==> #[trigger] x[m] == y[m - s + s2],
    ensures
        spec_is_emoji(x, s, e, kind) == spec_is_emoji(y, s2, e2, kind),
        spec_is_flag(x, s, e) == spec_is_flag(y, s2, e2),
{
    assert(x[s] == y[s2]);
    if s + 1 < e {
        assert(x[s + 1] == y[s2 + 1]);
    }
    lemma_holds_mark_shift(x, y, s + 1, e, s2 + 1, e2);
}

// EP-3. In `a + b`, cut where a cluster starts, a place of `a` has the cluster
// start it has in `a`, and a place of `b` the one it has in `b`, moved by the
// length of `a`.
proof fn lemma_concat_cluster_start(a: Seq<EmojiChar>, b: Seq<EmojiChar>, k: int)
    requires
        b.len() == 0 || b[0].starts_cluster,
        0 <= k < a.len() + b.len(),
    ensures
        k < a.len() ==> spec_cluster_start(a + b, k) == spec_cluster_start(a, k),
        k >= a.len() ==> spec_cluster_start(a + b, k) == spec_cluster_start(b, k - a.len())
            + a.len(),
    decreases k,
{
    let t = a + b;
    if k < a.len() {
        assert(t[k] == a[k]);
        if k > 0 && !spec_starts(a, k) {
            lemma_concat_cluster_start(a, b, k - 1);
        }
    } else {
        assert(t[k] == b[k - a.len()]);
        if k > a.len() && !spec_starts(b, k - a.len()) {
            lemma_concat_cluster_start(a, b, k - 1);
            assert(spec_cluster_start(b, k - 1 - a.len()) == spec_cluster_start(
                b,
                k - a.len() - 1,
            ));
        }
    }
}

// EP-3. The same for the next start: before the cut it is the one in `a`, and
// from the cut on the one in `b`, moved by the length of `a`.
proof fn lemma_concat_next_start(a: Seq<EmojiChar>, b: Seq<EmojiChar>, j: int)
    requires
        b.len() == 0 || b[0].starts_cluster,
        0 <= j <= a.len() + b.len(),
    ensures
        j <= a.len() ==> spec_next_start(a + b, j) == spec_next_start(a, j),
        j >= a.len() ==> spec_next_start(a + b, j) == spec_next_start(b, j - a.len()) + a.len(),
    decreases a.len() + b.len() - j,
{
    let t = a + b;
    if j < a.len() {
        assert(t[j] == a[j]);
        if !spec_starts(a, j) {
            lemma_concat_next_start(a, b, j + 1);
        }
    } else if j < t.len() {
        assert(t[j] == b[j - a.len()]);
        if !spec_starts(b, j - a.len()) {
            lemma_concat_next_start(a, b, j + 1);
            assert(spec_next_start(b, j + 1 - a.len()) == spec_next_start(b, j - a.len() + 1));
        }
    }
}

// EP-3. A text that is one cluster has that cluster's face at every place.
proof fn lemma_one_cluster(
    t: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
)
    requires
        t.len() >= 1,
        forall|m: int| 1 <= m < t.len() ==> !(#[trigger] t[m]).starts_cluster,
    ensures
        spec_char_faces(t, kind, setting, platform) =~= Seq::new(
            t.len(),
            |_k: int| spec_one_face(t, kind, setting, platform),
        ),
{
    lemma_next_start(t, 1);
    let e = spec_next_start(t, 1);
    if e < t.len() {
        assert(spec_starts(t, e));
        assert(!t[e].starts_cluster);
    }
    assert(spec_cluster_end(t, 0) == t.len());
    assert forall|k: int| 0 <= k < t.len() implies #[trigger] spec_cluster_start(t, k) == 0 by {
        lemma_cluster_start_in(t, 0, k);
    }
}

// EP-3. A text of two clusters is drawn as its two clusters, each in its face.
proof fn lemma_two_clusters(
    a: Seq<EmojiChar>,
    b: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
)
    requires
        a.len() >= 1,
        forall|m: int| 1 <= m < a.len() ==> !(#[trigger] a[m]).starts_cluster,
        b.len() >= 1,
        b[0].starts_cluster,
        forall|m: int| 1 <= m < b.len() ==> !(#[trigger] b[m]).starts_cluster,
    ensures
        spec_char_faces(a + b, kind, setting, platform) =~= Seq::new(
            a.len(),
            |_k: int| spec_one_face(a, kind, setting, platform),
        ) + Seq::new(b.len(), |_k: int| spec_one_face(b, kind, setting, platform)),
{
    lemma_ep3_clusters_are_drawn_apart(a, b, kind, setting, platform);
    lemma_one_cluster(a, kind, setting, platform);
    lemma_one_cluster(b, kind, setting, platform);
}

// EP-3, EP-4, EP-6. What the contract's literal clauses read of a cluster
// that starts at `k`: its start, whether it has a second character, and where
// its marks lie.
proof fn lemma_start_facts(text: Seq<EmojiChar>)
    ensures
        forall|k: int|
            #![trigger spec_cluster_start(text, k)]
            0 <= k < text.len() && (k == 0 || text[k].starts_cluster) ==> {
                &&& spec_cluster_start(text, k) == k
                &&& k < spec_cluster_end(text, k) <= text.len()
                &&& (k + 1 < spec_cluster_end(text, k)) == (k + 1 < text.len() && !text[k
                    + 1].starts_cluster)
                &&& (spec_holds_mark(text, k + 1, spec_cluster_end(text, k)) ==> exists|j: int|
                    #![trigger text[j]]
                    k < j < text.len() && (forall|m: int|
                        k < m <= j ==> !(#[trigger] text[m]).starts_cluster) && (text[j].code
                        == 0x20E3 || (0x1F3FB <= text[j].code <= 0x1F3FF) || text[j].code == 0x200D
                        || (0xE0020 <= text[j].code <= 0xE007F)))
            },
{
    assert forall|k: int|
        #![trigger spec_cluster_start(text, k)]
        0 <= k < text.len() && (k == 0 || text[k].starts_cluster) implies {
        &&& spec_cluster_start(text, k) == k
        &&& k < spec_cluster_end(text, k) <= text.len()
        &&& (k + 1 < spec_cluster_end(text, k)) == (k + 1 < text.len() && !text[k
            + 1].starts_cluster)
        &&& (spec_holds_mark(text, k + 1, spec_cluster_end(text, k)) ==> exists|j: int|
            #![trigger text[j]]
            k < j < text.len() && (forall|m: int|
                k < m <= j ==> !(#[trigger] text[m]).starts_cluster) && (text[j].code == 0x20E3 || (
            0x1F3FB <= text[j].code <= 0x1F3FF) || text[j].code == 0x200D || (0xE0020
                <= text[j].code <= 0xE007F)))
    } by {
        let e = spec_cluster_end(text, k);
        lemma_next_start(text, k + 1);
        if k + 1 < text.len() && !text[k + 1].starts_cluster {
            lemma_next_start(text, k + 2);
        }
        if spec_holds_mark(text, k + 1, e) {
            let j = lemma_mark_witness(text, k + 1, e);
            assert forall|m: int| k < m <= j implies !(#[trigger] text[m]).starts_cluster by {
                assert(!spec_starts(text, m));
            }
        }
    }
}

// EP-4. A mark after a cluster's first character, with no start between
// them, lies in the cluster, which then has a second character.
proof fn lemma_mark_in_cluster(text: Seq<EmojiChar>, k: int, j: int)
    requires
        0 <= k < j < text.len(),
        forall|m: int| k < m <= j ==> !(#[trigger] text[m]).starts_cluster,
        spec_mark(text[j].code),
    ensures
        k + 1 < spec_cluster_end(text, k),
        spec_holds_mark(text, k + 1, spec_cluster_end(text, k)),
{
    let e = spec_cluster_end(text, k);
    lemma_next_start(text, k + 1);
    if e <= j {
        assert(spec_starts(text, e));
        assert(!text[e].starts_cluster);
        assert(false);
    }
    lemma_mark_found(text, k + 1, e, j);
}

// EP-4. A text of ASCII characters without `Emoji_Presentation` has every
// character `Text`, in prose and in a reaction key.
proof fn lemma_ascii_faces(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
)
    ensures
        spec_ascii(text) ==> forall|k: int|
            0 <= k < text.len() ==> #[trigger] spec_char_faces(text, kind, setting, platform)[k]
                == Face::Text,
{
    if spec_ascii(text) {
        assert forall|k: int| 0 <= k < text.len() implies #[trigger] spec_char_faces(
            text,
            kind,
            setting,
            platform,
        )[k] == Face::Text by {
            lemma_cluster_start_bounds(text, k);
            let s = spec_cluster_start(text, k);
            lemma_next_start(text, s + 1);
            let e = spec_next_start(text, s + 1);
            assert(text[s].code < 0x80 && !text[s].presentation);
            if s + 1 < e {
                assert(text[s + 1].code < 0x80);
            }
            if spec_holds_mark(text, s + 1, e) {
                let j = lemma_mark_witness(text, s + 1, e);
                assert(text[j].code < 0x80);
            }
        }
    }
}

// EP-1, EP-2, EP-3. Pushing a run spells its face out after the runs before
// it, adds its characters to the total, and leaves the runs before it as they
// were.
proof fn lemma_push_run(runs: Seq<Run>, fresh: Run)
    ensures
        spec_expand(runs.push(fresh)) =~= spec_expand(runs) + Seq::new(
            fresh.chars as nat,
            |_k: int| fresh.face,
        ),
        spec_total(runs.push(fresh)) == spec_total(runs) + fresh.chars,
        runs.push(fresh).take(runs.len() as int) == runs,
        forall|r: int| 0 <= r < runs.len() ==> #[trigger] runs.push(fresh).take(r) == runs.take(r),
{
    assert(runs.push(fresh).drop_last() =~= runs);
    assert(runs.push(fresh).take(runs.len() as int) =~= runs);
    assert forall|r: int| 0 <= r < runs.len() implies #[trigger] runs.push(fresh).take(r)
        == runs.take(r) by {
        assert(runs.push(fresh).take(r) =~= runs.take(r));
    }
}

// EP-1, EP-2, EP-3. Growing the last run by `d` characters of its face spells
// `d` more of that face out, adds `d` to the total, and leaves the runs before
// it as they were.
proof fn lemma_grow_run(runs: Seq<Run>, grown: Run, d: nat)
    requires
        runs.len() > 0,
        grown.chars == runs[runs.len() - 1].chars + d,
        grown.face == runs[runs.len() - 1].face,
    ensures
        spec_expand(runs.update(runs.len() - 1, grown)) =~= spec_expand(runs) + Seq::new(
            d,
            |_k: int| grown.face,
        ),
        spec_total(runs.update(runs.len() - 1, grown)) == spec_total(runs) + d,
        forall|r: int|
            0 <= r < runs.len() ==> #[trigger] runs.update(runs.len() - 1, grown).take(r)
                == runs.take(r),
{
    let longer = runs.update(runs.len() - 1, grown);
    assert(longer.drop_last() =~= runs.drop_last());
    assert forall|r: int| 0 <= r < runs.len() implies #[trigger] longer.take(r) == runs.take(r) by {
        assert(longer.take(r) =~= runs.take(r));
    }
}

// EP-1 to EP-3, EP-4's clause on ASCII text. The loop of `emoji_runs` at its
// end: the runs spell out every place's face and keep the contract's
// clauses on runs.
proof fn lemma_runs_end(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    runs: Seq<Run>,
)
    requires
        spec_runs_ok(text, kind, setting, platform, runs, text.len() as int),
    ensures
        spec_expand(runs) == spec_char_faces(text, kind, setting, platform),
        forall|i: int| 0 <= i < runs.len() ==> (#[trigger] runs[i]).chars >= 1,
        spec_total(runs) == text.len(),
        runs.len() == 0 <==> text.len() == 0,
        forall|i: int, q: int|
            #![trigger runs[i], runs[q]]
            0 <= i && q == i + 1 && q < runs.len() ==> runs[i].face != runs[q].face,
        forall|i: int|
            #![trigger spec_total(runs.take(i))]
            0 < i < runs.len() ==> {
                &&& 0 < spec_total(runs.take(i)) < text.len()
                &&& text[spec_total(runs.take(i)) as int].starts_cluster
            },
        (forall|k: int|
            0 <= k < text.len() ==> (#[trigger] text[k]).code < 0x80 && !text[k].presentation) ==> {
            &&& runs.len() <= 1
            &&& forall|i: int| 0 <= i < runs.len() ==> (#[trigger] runs[i]).face == Face::Text
        },
{
    reveal(spec_runs_ok);
    let faces = spec_char_faces(text, kind, setting, platform);
    assert(faces.take(text.len() as int) =~= faces);
    if spec_ascii(text) && runs.len() >= 2 {
        assert(runs[0].face == Face::Text);
        assert(runs[1].face == Face::Text);
        assert(runs[0].face != runs[1].face);
    }
}

// The loop's start: no runs, at place 0.
proof fn lemma_runs_begin(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
)
    ensures
        spec_runs_ok(text, kind, setting, platform, Seq::<Run>::empty(), 0),
{
    reveal(spec_runs_ok);
    assert(spec_char_faces(text, kind, setting, platform).take(0) =~= Seq::<Face>::empty());
    assert(spec_expand(Seq::<Run>::empty()) =~= Seq::<Face>::empty());
}

// The last run holds no more characters than the runs hold together, `i`.
proof fn lemma_runs_last(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    runs: Seq<Run>,
    i: int,
)
    requires
        spec_runs_ok(text, kind, setting, platform, runs, i),
        runs.len() > 0,
    ensures
        runs[runs.len() - 1].chars <= i,
{
    reveal(spec_runs_ok);
}

// EP-3. The faces up to the end of the cluster that starts at `i` are those
// before `i` and then the cluster's face once for each of its places.
proof fn lemma_cluster_faces(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    i: int,
)
    requires
        0 <= i < text.len(),
        spec_starts(text, i),
    ensures
        i < spec_cluster_end(text, i) <= text.len(),
        spec_cluster_end(text, i) < text.len() ==> spec_starts(text, spec_cluster_end(text, i)),
        spec_cluster_start(text, i) == i,
        spec_char_faces(text, kind, setting, platform).take(spec_cluster_end(text, i))
            =~= spec_char_faces(text, kind, setting, platform).take(i) + Seq::new(
            (spec_cluster_end(text, i) - i) as nat,
            |_k: int| spec_cluster_face(text, i, kind, setting, platform),
        ),
{
    let faces = spec_char_faces(text, kind, setting, platform);
    let e = spec_cluster_end(text, i);
    lemma_next_start(text, i + 1);
    assert forall|k: int| i <= k < e implies #[trigger] faces[k] == spec_cluster_face(
        text,
        i,
        kind,
        setting,
        platform,
    ) by {
        lemma_cluster_start_in(text, i, k);
    }
    lemma_cluster_start_in(text, i, i);
}

// The loop's step that adds a run for the cluster that starts at `i`.
proof fn lemma_runs_push(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    runs: Seq<Run>,
    i: int,
    fresh: Run,
)
    requires
        spec_runs_ok(text, kind, setting, platform, runs, i),
        i < text.len(),
        fresh.chars == spec_cluster_end(text, i) - i,
        fresh.face == spec_cluster_face(text, i, kind, setting, platform),
        runs.len() == 0 || runs[runs.len() - 1].face != fresh.face,
    ensures
        spec_runs_ok(text, kind, setting, platform, runs.push(fresh), spec_cluster_end(text, i)),
{
    reveal(spec_runs_ok);
    let faces = spec_char_faces(text, kind, setting, platform);
    let e = spec_cluster_end(text, i);
    let longer = runs.push(fresh);
    lemma_cluster_faces(text, kind, setting, platform, i);
    lemma_push_run(runs, fresh);
    lemma_ascii_faces(text, kind, setting, platform);
    assert(spec_expand(longer) =~= faces.take(e));
    if spec_ascii(text) {
        assert(faces[i] == Face::Text);
    }
    assert forall|r: int| #![trigger spec_total(longer.take(r))] 0 < r < longer.len() implies {
        &&& 0 < spec_total(longer.take(r)) < e
        &&& text[spec_total(longer.take(r)) as int].starts_cluster
    } by {
        if r < runs.len() {
            assert(spec_total(longer.take(r)) == spec_total(runs.take(r)));
        } else {
            assert(spec_total(longer.take(r)) == spec_total(runs));
        }
    }
}

// The loop's step that grows the last run by the cluster that starts at `i`,
// of the same face.
proof fn lemma_runs_grow(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    runs: Seq<Run>,
    i: int,
    grown: Run,
)
    requires
        spec_runs_ok(text, kind, setting, platform, runs, i),
        i < text.len(),
        runs.len() > 0,
        grown.chars == runs[runs.len() - 1].chars + (spec_cluster_end(text, i) - i),
        grown.face == runs[runs.len() - 1].face,
        grown.face == spec_cluster_face(text, i, kind, setting, platform),
    ensures
        spec_runs_ok(
            text,
            kind,
            setting,
            platform,
            runs.update(runs.len() - 1, grown),
            spec_cluster_end(text, i),
        ),
{
    reveal(spec_runs_ok);
    let faces = spec_char_faces(text, kind, setting, platform);
    let e = spec_cluster_end(text, i);
    let longer = runs.update(runs.len() - 1, grown);
    lemma_cluster_faces(text, kind, setting, platform, i);
    lemma_grow_run(runs, grown, (e - i) as nat);
    lemma_ascii_faces(text, kind, setting, platform);
    assert(spec_expand(longer) =~= faces.take(e));
    if spec_ascii(text) {
        assert(faces[i] == Face::Text);
    }
    assert forall|r: int| 0 <= r < longer.len() implies #[trigger] longer[r].face == runs[r].face
        && longer[r].chars >= runs[r].chars by {}
    assert forall|r: int| #![trigger spec_total(longer.take(r))] 0 < r < longer.len() implies {
        &&& 0 < spec_total(longer.take(r)) < e
        &&& text[spec_total(longer.take(r)) as int].starts_cluster
    } by {
        assert(spec_total(longer.take(r)) == spec_total(runs.take(r)));
    }
}

// EP-3. A character that starts no cluster has the face of the one before it.
pub(crate) proof fn lemma_faces_follow(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    faces: Seq<Face>,
)
    requires
        faces == spec_char_faces(text, kind, setting, platform),
    ensures
        forall|m: int|
            0 < m < text.len() && !(#[trigger] text[m]).starts_cluster ==> faces[m] == faces[m - 1],
{
    assert forall|m: int|
        0 < m < text.len() && !(#[trigger] text[m]).starts_cluster implies faces[m] == faces[m
        - 1] by {
        assert(!spec_starts(text, m));
        assert(spec_cluster_start(text, m) == spec_cluster_start(text, m - 1));
    }
}

// EP-4, EP-8. An emoji cluster meets the rule, in literal terms.
pub(crate) proof fn lemma_faces_emoji_rule(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    faces: Seq<Face>,
)
    requires
        faces == spec_char_faces(text, kind, setting, platform),
    ensures
        forall|k: int|
            #![trigger faces[k]]
            0 <= k < text.len() && (k == 0 || text[k].starts_cluster) && faces[k] != Face::Text
                ==> {
                &&& text[k].emoji
                &&& !(k + 1 < text.len() && !text[k + 1].starts_cluster && text[k + 1].code
                    == 0xFE0E)
                &&& {
                    ||| text[k].presentation
                    ||| (k + 1 < text.len() && !text[k + 1].starts_cluster && text[k + 1].code
                        == 0xFE0F)
                    ||| exists|j: int|
                        #![trigger text[j]]
                        k < j < text.len() && (forall|m: int|
                            k < m <= j ==> !(#[trigger] text[m]).starts_cluster) && (text[j].code
                            == 0x20E3 || (0x1F3FB <= text[j].code <= 0x1F3FF) || text[j].code
                            == 0x200D || (0xE0020 <= text[j].code <= 0xE007F))
                    ||| (kind == TextKind::ReactionKey && text[k].code >= 0x80)
                }
            },
{
    lemma_start_facts(text);
}

// EP-4, EP-8. `Emoji_Presentation`, `U+FE0F` second, a mark in the cluster or
// the rule for reaction keys each make a cluster emoji, in literal terms.
pub(crate) proof fn lemma_faces_made_emoji(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    faces: Seq<Face>,
)
    requires
        faces == spec_char_faces(text, kind, setting, platform),
    ensures
        forall|k: int|
            #![trigger faces[k]]
            0 <= k < text.len() && (k == 0 || text[k].starts_cluster) && text[k].emoji
                && text[k].presentation && !(k + 1 < text.len() && !text[k + 1].starts_cluster
                && text[k + 1].code == 0xFE0E) ==> faces[k] != Face::Text,
        forall|k: int|
            #![trigger faces[k]]
            0 <= k < text.len() && (k == 0 || text[k].starts_cluster) && text[k].emoji && k + 1
                < text.len() && !text[k + 1].starts_cluster && text[k + 1].code == 0xFE0F
                ==> faces[k] != Face::Text,
        forall|k: int, j: int|
            #![trigger faces[k], text[j]]
            {
                &&& 0 <= k
                &&& k < j < text.len()
                &&& (k == 0 || text[k].starts_cluster)
                &&& (forall|m: int| k < m <= j ==> !(#[trigger] text[m]).starts_cluster)
                &&& text[k].emoji
                &&& text[k + 1].code != 0xFE0E
                &&& {
                    ||| text[j].code == 0x20E3
                    ||| 0x1F3FB <= text[j].code <= 0x1F3FF
                    ||| text[j].code == 0x200D
                    ||| 0xE0020 <= text[j].code <= 0xE007F
                }
            } ==> faces[k] != Face::Text,
        forall|k: int|
            #![trigger faces[k]]
            {
                &&& 0 <= k < text.len()
                &&& (k == 0 || text[k].starts_cluster)
                &&& kind == TextKind::ReactionKey
                &&& text[k].emoji
                &&& text[k].code >= 0x80
                &&& !(k + 1 < text.len() && !text[k + 1].starts_cluster && text[k + 1].code
                    == 0xFE0E)
            } ==> faces[k] != Face::Text,
{
    lemma_start_facts(text);
    assert forall|k: int, j: int|
        #![trigger faces[k], text[j]]
        {
            &&& 0 <= k
            &&& k < j < text.len()
            &&& (k == 0 || text[k].starts_cluster)
            &&& (forall|m: int| k < m <= j ==> !(#[trigger] text[m]).starts_cluster)
            &&& text[k].emoji
            &&& text[k + 1].code != 0xFE0E
            &&& {
                ||| text[j].code == 0x20E3
                ||| 0x1F3FB <= text[j].code <= 0x1F3FF
                ||| text[j].code == 0x200D
                ||| 0xE0020 <= text[j].code <= 0xE007F
            }
        } implies faces[k] != Face::Text by {
        lemma_mark_in_cluster(text, k, j);
    }
}

// EP-5. The face of an emoji character, in literal terms.
proof fn lemma_faces_ep5(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    faces: Seq<Face>,
)
    requires
        faces == spec_char_faces(text, kind, setting, platform),
    ensures
        forall|k: int|
            0 <= k < text.len() && (#[trigger] faces[k]) != Face::Text ==> {
                &&& !platform.bundled_colour ==> faces[k] == Face::System
                &&& platform.bundled_colour && setting == EmojiSetting::Twemoji ==> faces[k]
                    == Face::Twemoji
                &&& platform.bundled_colour && setting == EmojiSetting::OpenMoji ==> faces[k]
                    == Face::OpenMoji
                &&& platform.bundled_colour && setting == EmojiSetting::Noto ==> faces[k]
                    == Face::Noto
                &&& platform.bundled_colour && setting == EmojiSetting::Blobmoji ==> faces[k]
                    == Face::Blobmoji
                &&& setting == EmojiSetting::System ==> (faces[k] == Face::System || faces[k]
                    == Face::Twemoji)
                &&& setting == EmojiSetting::System && platform.system_flags ==> faces[k]
                    == Face::System
            },
{
}

// EP-6. Flags under `System`, in literal terms.
proof fn lemma_faces_flags(
    text: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
    faces: Seq<Face>,
)
    requires
        faces == spec_char_faces(text, kind, setting, platform),
    ensures
        forall|k: int|
            #![trigger faces[k]]
            {
                &&& 0 <= k < text.len()
                &&& (k == 0 || text[k].starts_cluster)
                &&& setting == EmojiSetting::System
                &&& platform.bundled_colour
                &&& !platform.system_flags
                &&& faces[k] != Face::Text
            } ==> (faces[k] == Face::Twemoji <==> {
                &&& k + 1 < text.len()
                &&& !text[k + 1].starts_cluster
                &&& {
                    ||| (0x1F1E6 <= text[k].code <= 0x1F1FF && 0x1F1E6 <= text[k + 1].code
                        <= 0x1F1FF)
                    ||| (text[k].code == 0x1F3F4 && 0xE0020 <= text[k + 1].code <= 0xE007F)
                }
            }),
{
    lemma_start_facts(text);
}

/// EP-4, in values: the design's cases under `System`, on a platform whose face
/// has flags, so that every emoji cluster is `System`. A heart alone is text;
/// with `U+FE0F` it is emoji and with `U+FE0E` text. A grinning face is emoji,
/// also with `U+FE0F`, and text with `U+FE0E`; a `U+FE0E` that starts a cluster
/// of its own does not reach back. A digit alone is text, with `U+FE0F` and the
/// keycap emoji, with the keycap alone emoji, and with `U+FE0E` and the keycap
/// text. A pointing finger is emoji with a modifier, the first and the last one
/// too, and text with the characters either side of the modifiers' range; a
/// heart is emoji with the first tag character or the cancel tag alone, text
/// with the characters either side of the tags' range, and emoji with a
/// zero-width joiner and fire. All four of those neighbours (`U+1F3FA`,
/// `U+1F400`, `U+E001F`, `U+E0080`) start a cluster of their own in real text; the cases join them to the one
/// before, as the core takes the flags as given, so that the range alone
/// decides. `a` with `U+FE0F` is text; a heart with a combining mark and then
/// `U+FE0F` is text, as the selector is not second. A keycap in the next
/// cluster leaves a heart text. A text whose first character says it starts no
/// cluster starts one there. A character with `Emoji_Presentation` but without
/// `Emoji` is text.
pub proof fn lemma_ep4_presentation_in_values()
    ensures
        spec_char_faces(
            Seq::<EmojiChar>::empty(),
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == Seq::<Face>::empty(),
        // A heart, U+2764, alone.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text],
        // U+2764 U+FE0F.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0xFE0F, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        // U+2764 U+FE0E.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0xFE0E, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        // A grinning face, U+1F600.
        spec_char_faces(
            seq![spec_char(0x1F600, true, true, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System],
        // U+1F600 U+FE0E: the selector wins over Emoji_Presentation.
        spec_char_faces(
            seq![spec_char(0x1F600, true, true, true), spec_char(0xFE0E, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        // U+1F600 U+FE0F.
        spec_char_faces(
            seq![spec_char(0x1F600, true, true, true), spec_char(0xFE0F, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        // U+1F600, then U+FE0E starting a cluster of its own.
        spec_char_faces(
            seq![spec_char(0x1F600, true, true, true), spec_char(0xFE0E, false, false, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::Text],
        // 1 alone.
        spec_char_faces(
            seq![spec_char(0x31, true, false, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text],
        // U+0031 U+FE0F U+20E3.
        spec_char_faces(
            seq![
                spec_char(0x31, true, false, true),
                spec_char(0xFE0F, false, false, false),
                spec_char(0x20E3, false, false, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System, Face::System],
        // U+0031 U+20E3: the keycap alone.
        spec_char_faces(
            seq![spec_char(0x31, true, false, true), spec_char(0x20E3, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        // U+0031 U+FE0E U+20E3.
        spec_char_faces(
            seq![
                spec_char(0x31, true, false, true),
                spec_char(0xFE0E, false, false, false),
                spec_char(0x20E3, false, false, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text, Face::Text],
        // A pointing finger with a modifier, U+261D U+1F3FD.
        spec_char_faces(
            seq![spec_char(0x261D, true, false, true), spec_char(0x1F3FD, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        // The last modifier, and the cancel tag alone after a heart.
        spec_char_faces(
            seq![spec_char(0x261D, true, false, true), spec_char(0x1F3FF, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0xE007F, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        // U+2764 U+200D U+1F525, a heart on fire without U+FE0F.
        spec_char_faces(
            seq![
                spec_char(0x2764, true, false, true),
                spec_char(0x200D, false, false, false),
                spec_char(0x1F525, true, true, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System, Face::System],
        // The ends of the marks' ranges and their outside neighbours: the first
        // modifier and the first tag character are marks, U+1F3FA, U+1F400,
        // U+E001F and U+E0080 are not.
        spec_char_faces(
            seq![spec_char(0x261D, true, false, true), spec_char(0x1F3FB, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x261D, true, false, true), spec_char(0x1F3FA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        spec_char_faces(
            seq![spec_char(0x261D, true, false, true), spec_char(0x1F400, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0xE0020, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0xE001F, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0xE0080, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        // a U+FE0F.
        spec_char_faces(
            seq![spec_char(0x61, false, false, true), spec_char(0xFE0F, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        // U+2764 U+0301 U+FE0F: the selector is third.
        spec_char_faces(
            seq![
                spec_char(0x2764, true, false, true),
                spec_char(0x301, false, false, false),
                spec_char(0xFE0F, false, false, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text, Face::Text],
        // U+2764, then U+0031 U+20E3 as a cluster of their own.
        spec_char_faces(
            seq![
                spec_char(0x2764, true, false, true),
                spec_char(0x31, true, false, true),
                spec_char(0x20E3, false, false, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::System, Face::System],
        // U+2764 U+FE0F, the first character's flag unset.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, false), spec_char(0xFE0F, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        // Emoji_Presentation without Emoji.
        spec_char_faces(
            seq![spec_char(0x61, false, true, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text],
        // a U+1F600 b, and a text heart before an emoji heart.
        spec_char_faces(
            seq![
                spec_char(0x61, false, false, true),
                spec_char(0x1F600, true, true, true),
                spec_char(0x62, false, false, true),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::System, Face::Text],
        spec_char_faces(
            seq![
                spec_char(0x2764, true, false, true),
                spec_char(0x2764, true, false, true),
                spec_char(0xFE0F, false, false, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::System, Face::System],
{
    reveal_with_fuel(spec_holds_mark, 4);
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true), spec_char(0xFE0F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true), spec_char(0xFE0E, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F600, true, true, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F600, true, true, true), spec_char(0xFE0E, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F600, true, true, true), spec_char(0xFE0F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_two_clusters(
        seq![spec_char(0x1F600, true, true, true)],
        seq![spec_char(0xFE0E, false, false, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    assert(seq![spec_char(0x1F600, true, true, true), spec_char(0xFE0E, false, false, true)]
        =~= seq![spec_char(0x1F600, true, true, true)] + seq![
        spec_char(0xFE0E, false, false, true),
    ]);
    lemma_one_cluster(
        seq![spec_char(0x31, true, false, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![
            spec_char(0x31, true, false, true),
            spec_char(0xFE0F, false, false, false),
            spec_char(0x20E3, false, false, false),
        ],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x31, true, false, true), spec_char(0x20E3, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![
            spec_char(0x31, true, false, true),
            spec_char(0xFE0E, false, false, false),
            spec_char(0x20E3, false, false, false),
        ],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x261D, true, false, true), spec_char(0x1F3FD, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x261D, true, false, true), spec_char(0x1F3FF, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true), spec_char(0xE007F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![
            spec_char(0x2764, true, false, true),
            spec_char(0x200D, false, false, false),
            spec_char(0x1F525, true, true, false),
        ],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x261D, true, false, true), spec_char(0x1F3FB, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x261D, true, false, true), spec_char(0x1F3FA, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x261D, true, false, true), spec_char(0x1F400, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true), spec_char(0xE0020, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true), spec_char(0xE001F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true), spec_char(0xE0080, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x61, false, false, true), spec_char(0xFE0F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![
            spec_char(0x2764, true, false, true),
            spec_char(0x301, false, false, false),
            spec_char(0xFE0F, false, false, false),
        ],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_two_clusters(
        seq![spec_char(0x2764, true, false, true)],
        seq![spec_char(0x31, true, false, true), spec_char(0x20E3, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    assert(seq![
        spec_char(0x2764, true, false, true),
        spec_char(0x31, true, false, true),
        spec_char(0x20E3, false, false, false),
    ] =~= seq![spec_char(0x2764, true, false, true)] + seq![
        spec_char(0x31, true, false, true),
        spec_char(0x20E3, false, false, false),
    ]);
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, false), spec_char(0xFE0F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x61, false, true, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_two_clusters(
        seq![spec_char(0x1F600, true, true, true)],
        seq![spec_char(0x62, false, false, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x61, false, false, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_ep3_clusters_are_drawn_apart(
        seq![spec_char(0x61, false, false, true)],
        seq![spec_char(0x1F600, true, true, true)] + seq![spec_char(0x62, false, false, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    assert(seq![
        spec_char(0x61, false, false, true),
        spec_char(0x1F600, true, true, true),
        spec_char(0x62, false, false, true),
    ] =~= seq![spec_char(0x61, false, false, true)] + (seq![spec_char(0x1F600, true, true, true)]
        + seq![spec_char(0x62, false, false, true)]));
    lemma_two_clusters(
        seq![spec_char(0x2764, true, false, true)],
        seq![spec_char(0x2764, true, false, true), spec_char(0xFE0F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    assert(seq![
        spec_char(0x2764, true, false, true),
        spec_char(0x2764, true, false, true),
        spec_char(0xFE0F, false, false, false),
    ] =~= seq![spec_char(0x2764, true, false, true)] + seq![
        spec_char(0x2764, true, false, true),
        spec_char(0xFE0F, false, false, false),
    ]);
}

/// EP-5, EP-6, in values: the face of a cluster for every setting and
/// platform. A text cluster is `Text` whatever they are. An emoji cluster
/// that is no flag takes the setting's face, or `System` where bundled
/// colour faces are not drawn. A flag differs only where the setting is
/// `System`, the platform's face has no flags and bundled colour faces are
/// drawn: there it is `Twemoji`. A platform with neither keeps its own face
/// for flags (D133).
pub proof fn lemma_ep5_faces_in_values()
    ensures
        forall|setting: EmojiSetting, platform: EmojiPlatform, flag: bool|
            (#[trigger] spec_face(setting, platform, false, flag)) == Face::Text,
        // No flag.
        spec_face(EmojiSetting::System, spec_platform(true, true), true, false) == Face::System,
        spec_face(EmojiSetting::System, spec_platform(true, false), true, false) == Face::System,
        spec_face(EmojiSetting::System, spec_platform(false, true), true, false) == Face::System,
        spec_face(EmojiSetting::System, spec_platform(false, false), true, false) == Face::System,
        spec_face(EmojiSetting::Twemoji, spec_platform(true, true), true, false) == Face::Twemoji,
        spec_face(EmojiSetting::Twemoji, spec_platform(true, false), true, false) == Face::Twemoji,
        spec_face(EmojiSetting::Twemoji, spec_platform(false, true), true, false) == Face::System,
        spec_face(EmojiSetting::Twemoji, spec_platform(false, false), true, false) == Face::System,
        spec_face(EmojiSetting::OpenMoji, spec_platform(true, true), true, false) == Face::OpenMoji,
        spec_face(EmojiSetting::OpenMoji, spec_platform(true, false), true, false)
            == Face::OpenMoji,
        spec_face(EmojiSetting::OpenMoji, spec_platform(false, true), true, false) == Face::System,
        spec_face(EmojiSetting::OpenMoji, spec_platform(false, false), true, false) == Face::System,
        spec_face(EmojiSetting::Noto, spec_platform(true, true), true, false) == Face::Noto,
        spec_face(EmojiSetting::Noto, spec_platform(true, false), true, false) == Face::Noto,
        spec_face(EmojiSetting::Noto, spec_platform(false, true), true, false) == Face::System,
        spec_face(EmojiSetting::Noto, spec_platform(false, false), true, false) == Face::System,
        spec_face(EmojiSetting::Blobmoji, spec_platform(true, true), true, false) == Face::Blobmoji,
        spec_face(EmojiSetting::Blobmoji, spec_platform(true, false), true, false)
            == Face::Blobmoji,
        spec_face(EmojiSetting::Blobmoji, spec_platform(false, true), true, false) == Face::System,
        spec_face(EmojiSetting::Blobmoji, spec_platform(false, false), true, false) == Face::System,
        // A flag.
        spec_face(EmojiSetting::System, spec_platform(true, true), true, true) == Face::System,
        spec_face(EmojiSetting::System, spec_platform(true, false), true, true) == Face::Twemoji,
        spec_face(EmojiSetting::System, spec_platform(false, true), true, true) == Face::System,
        spec_face(EmojiSetting::System, spec_platform(false, false), true, true) == Face::System,
        spec_face(EmojiSetting::Twemoji, spec_platform(true, true), true, true) == Face::Twemoji,
        spec_face(EmojiSetting::Twemoji, spec_platform(true, false), true, true) == Face::Twemoji,
        spec_face(EmojiSetting::Twemoji, spec_platform(false, true), true, true) == Face::System,
        spec_face(EmojiSetting::Twemoji, spec_platform(false, false), true, true) == Face::System,
        spec_face(EmojiSetting::OpenMoji, spec_platform(true, true), true, true) == Face::OpenMoji,
        spec_face(EmojiSetting::OpenMoji, spec_platform(true, false), true, true) == Face::OpenMoji,
        spec_face(EmojiSetting::OpenMoji, spec_platform(false, true), true, true) == Face::System,
        spec_face(EmojiSetting::OpenMoji, spec_platform(false, false), true, true) == Face::System,
        spec_face(EmojiSetting::Noto, spec_platform(true, true), true, true) == Face::Noto,
        spec_face(EmojiSetting::Noto, spec_platform(true, false), true, true) == Face::Noto,
        spec_face(EmojiSetting::Noto, spec_platform(false, true), true, true) == Face::System,
        spec_face(EmojiSetting::Noto, spec_platform(false, false), true, true) == Face::System,
        spec_face(EmojiSetting::Blobmoji, spec_platform(true, true), true, true) == Face::Blobmoji,
        spec_face(EmojiSetting::Blobmoji, spec_platform(true, false), true, true) == Face::Blobmoji,
        spec_face(EmojiSetting::Blobmoji, spec_platform(false, true), true, true) == Face::System,
        spec_face(EmojiSetting::Blobmoji, spec_platform(false, false), true, true) == Face::System,
{
}

/// EP-6, in values: flags in text. Germany (two regional indicators) under
/// `System` is `Twemoji` only where the platform's face lacks flags and
/// bundled colour faces are drawn; under `OpenMoji`, `Noto` and `Blobmoji` it
/// is in that setting's face, on the same platform, and under `Twemoji`,
/// `Noto` and `Blobmoji` it is `System` where bundled colour faces are not
/// drawn. The England flag (`U+1F3F4` and tag characters) is a flag; a lone
/// regional indicator, a lone `U+1F3F4` and the pirate flag (`U+1F3F4 U+200D
/// U+2620 U+FE0F`) are not. The first and last regional indicators make a
/// flag, and the characters either side of their range do not, second or
/// first; so do `U+1F3F4` with the first and the last tag character, and not
/// with the characters either side of the tags' range. Two flags side by side
/// are each a flag, and a flag beside another emoji leaves it `System`. A pair
/// joined here into one cluster that real text would split is joined so that
/// the range alone decides, as the core takes the flags as given.
pub proof fn lemma_ep6_flags_in_values()
    ensures
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::Twemoji, Face::Twemoji],
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(false, false),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::OpenMoji,
            spec_platform(true, false),
        ) == seq![Face::OpenMoji, Face::OpenMoji],
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::Twemoji,
            spec_platform(false, false),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::Noto,
            spec_platform(true, false),
        ) == seq![Face::Noto, Face::Noto],
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::Noto,
            spec_platform(false, false),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::Blobmoji,
            spec_platform(true, false),
        ) == seq![Face::Blobmoji, Face::Blobmoji],
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
            TextKind::Prose,
            EmojiSetting::Blobmoji,
            spec_platform(false, false),
        ) == seq![Face::System, Face::System],
        // England: U+1F3F4 U+E0067 U+E0062 U+E0065 U+E006E U+E0067 U+E007F.
        spec_char_faces(
            seq![
                spec_char(0x1F3F4, true, true, true),
                spec_char(0xE0067, false, false, false),
                spec_char(0xE0062, false, false, false),
                spec_char(0xE0065, false, false, false),
                spec_char(0xE006E, false, false, false),
                spec_char(0xE0067, false, false, false),
                spec_char(0xE007F, false, false, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![
            Face::Twemoji,
            Face::Twemoji,
            Face::Twemoji,
            Face::Twemoji,
            Face::Twemoji,
            Face::Twemoji,
            Face::Twemoji,
        ],
        // A lone regional indicator.
        spec_char_faces(
            seq![spec_char(0x1F1E9, true, true, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System],
        // A lone U+1F3F4.
        spec_char_faces(
            seq![spec_char(0x1F3F4, true, true, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System],
        // The pirate flag.
        spec_char_faces(
            seq![
                spec_char(0x1F3F4, true, true, true),
                spec_char(0x200D, false, false, false),
                spec_char(0x2620, true, false, false),
                spec_char(0xFE0F, false, false, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System, Face::System, Face::System, Face::System],
        // The ends of the regional indicators' range, and their outside
        // neighbours, second and first. U+1F1E5 and U+1F200 lie outside it;
        // first, they are given Emoji and Emoji_Presentation, so that the
        // range alone decides.
        spec_char_faces(
            seq![spec_char(0x1F1E6, true, true, true), spec_char(0x1F1FF, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::Twemoji, Face::Twemoji],
        spec_char_faces(
            seq![spec_char(0x1F1E6, true, true, true), spec_char(0x1F1E5, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x1F1FF, true, true, true), spec_char(0x1F200, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x1F1E5, true, true, true), spec_char(0x1F1E6, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x1F200, true, true, true), spec_char(0x1F1FF, true, true, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System, Face::System],
        // U+1F3F4 and the ends of the tags' range, and their outside
        // neighbours.
        spec_char_faces(
            seq![spec_char(0x1F3F4, true, true, true), spec_char(0xE0020, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::Twemoji, Face::Twemoji],
        spec_char_faces(
            seq![spec_char(0x1F3F4, true, true, true), spec_char(0xE007F, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::Twemoji, Face::Twemoji],
        spec_char_faces(
            seq![spec_char(0x1F3F4, true, true, true), spec_char(0xE001F, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x1F3F4, true, true, true), spec_char(0xE0080, false, false, false)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::System, Face::System],
        // Germany and France, then Germany beside U+1F600.
        spec_char_faces(
            seq![
                spec_char(0x1F1E9, true, true, true),
                spec_char(0x1F1EA, true, true, false),
                spec_char(0x1F1EB, true, true, true),
                spec_char(0x1F1F7, true, true, false),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::Twemoji, Face::Twemoji, Face::Twemoji, Face::Twemoji],
        spec_char_faces(
            seq![
                spec_char(0x1F1E9, true, true, true),
                spec_char(0x1F1EA, true, true, false),
                spec_char(0x1F600, true, true, true),
            ],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, false),
        ) == seq![Face::Twemoji, Face::Twemoji, Face::System],
{
    reveal_with_fuel(spec_holds_mark, 4);
    lemma_one_cluster(
        seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(false, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
        TextKind::Prose,
        EmojiSetting::OpenMoji,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
        TextKind::Prose,
        EmojiSetting::Twemoji,
        spec_platform(false, false),
    );
    lemma_one_cluster(
        seq![
            spec_char(0x1F3F4, true, true, true),
            spec_char(0xE0067, false, false, false),
            spec_char(0xE0062, false, false, false),
            spec_char(0xE0065, false, false, false),
            spec_char(0xE006E, false, false, false),
            spec_char(0xE0067, false, false, false),
            spec_char(0xE007F, false, false, false),
        ],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1E9, true, true, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F3F4, true, true, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![
            spec_char(0x1F3F4, true, true, true),
            spec_char(0x200D, false, false, false),
            spec_char(0x2620, true, false, false),
            spec_char(0xFE0F, false, false, false),
        ],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1E6, true, true, true), spec_char(0x1F1FF, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1E6, true, true, true), spec_char(0x1F1E5, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1FF, true, true, true), spec_char(0x1F200, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F1E5, true, true, true), spec_char(0x1F1E6, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F200, true, true, true), spec_char(0x1F1FF, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F3F4, true, true, true), spec_char(0xE0020, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F3F4, true, true, true), spec_char(0xE007F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F3F4, true, true, true), spec_char(0xE001F, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F3F4, true, true, true), spec_char(0xE0080, false, false, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    lemma_two_clusters(
        seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
        seq![spec_char(0x1F1EB, true, true, true), spec_char(0x1F1F7, true, true, false)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    assert(seq![
        spec_char(0x1F1E9, true, true, true),
        spec_char(0x1F1EA, true, true, false),
        spec_char(0x1F1EB, true, true, true),
        spec_char(0x1F1F7, true, true, false),
    ] =~= seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)] + seq![
        spec_char(0x1F1EB, true, true, true),
        spec_char(0x1F1F7, true, true, false),
    ]);
    lemma_two_clusters(
        seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)],
        seq![spec_char(0x1F600, true, true, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, false),
    );
    assert(seq![
        spec_char(0x1F1E9, true, true, true),
        spec_char(0x1F1EA, true, true, false),
        spec_char(0x1F600, true, true, true),
    ] =~= seq![spec_char(0x1F1E9, true, true, true), spec_char(0x1F1EA, true, true, false)] + seq![
        spec_char(0x1F600, true, true, true),
    ]);
}

/// EP-3, as a relation: a text cut where a cluster starts is drawn as its two
/// parts drawn one after the other. What a cluster is drawn as depends on its
/// own characters alone, never on its neighbours.
pub proof fn lemma_ep3_clusters_are_drawn_apart(
    a: Seq<EmojiChar>,
    b: Seq<EmojiChar>,
    kind: TextKind,
    setting: EmojiSetting,
    platform: EmojiPlatform,
)
    requires
        b.len() == 0 || b[0].starts_cluster,
    ensures
        spec_char_faces(a + b, kind, setting, platform) == spec_char_faces(
            a,
            kind,
            setting,
            platform,
        ) + spec_char_faces(b, kind, setting, platform),
{
    let t = a + b;
    let fa = spec_char_faces(a, kind, setting, platform);
    let fb = spec_char_faces(b, kind, setting, platform);
    let ft = spec_char_faces(t, kind, setting, platform);
    assert forall|k: int| 0 <= k < t.len() implies #[trigger] ft[k] == (fa + fb)[k] by {
        lemma_concat_cluster_start(a, b, k);
        if k < a.len() {
            let s = spec_cluster_start(a, k);
            lemma_cluster_start_bounds(a, k);
            lemma_next_start(a, s + 1);
            let e = spec_next_start(a, s + 1);
            lemma_concat_next_start(a, b, s + 1);
            lemma_cluster_shift(a, t, s, e, s, e, kind);
        } else {
            let k2 = k - a.len();
            let s = spec_cluster_start(b, k2);
            lemma_cluster_start_bounds(b, k2);
            lemma_next_start(b, s + 1);
            let e = spec_next_start(b, s + 1);
            let s2 = s + a.len();
            lemma_concat_next_start(a, b, s2 + 1);
            assert(spec_next_start(b, s2 + 1 - a.len()) == e);
            lemma_cluster_shift(b, t, s, e, s2, e + a.len(), kind);
        }
    }
    assert(ft =~= fa + fb);
}

/// EP-4, as a relation: whether a character is drawn as text does not depend
/// on the setting or the platform; they choose only among the emoji faces.
pub proof fn lemma_ep4_text_whatever_the_face(
    text: Seq<EmojiChar>,
    kind: TextKind,
    one: EmojiSetting,
    here: EmojiPlatform,
    other: EmojiSetting,
    there: EmojiPlatform,
)
    ensures
        spec_char_faces(text, kind, one, here).len() == text.len(),
        forall|k: int|
            0 <= k < text.len() ==> ((#[trigger] spec_char_faces(text, kind, one, here)[k])
                == Face::Text <==> spec_char_faces(text, kind, other, there)[k] == Face::Text),
{
}

/// EP-8, in values: reaction keys, under `System` on a platform whose face has
/// flags unless a case says otherwise. A bare heart is emoji as a key and text
/// as prose; so are two bare hearts, each a cluster of the key. A digit alone
/// is text as a key, and a keycap emoji. A heart with `U+FE0E` is text as a
/// key, and a grinning face with it too; a `U+FE0E` that starts a cluster of
/// its own does not reach back. The copyright sign, the first character
/// above ASCII with `Emoji=Yes`, is emoji as a key; `é`, which lacks `Emoji`,
/// is text. A character given `Emoji` at `U+0080` is emoji and at `U+007F`
/// text, so that the ASCII bound alone decides. `a` before a heart leaves the
/// heart emoji, and a combining mark after it does too. A bare heart as a key
/// takes the setting's face, and `System` where bundled colour faces are not
/// drawn.
pub proof fn lemma_ep8_reaction_keys_in_values()
    ensures
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System],
        // The same heart as prose.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text],
        // Two bare hearts, as a key and as prose.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0x2764, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0x2764, true, false, true)],
            TextKind::Prose,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        // 1, and U+0031 U+20E3, as keys.
        spec_char_faces(
            seq![spec_char(0x31, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text],
        spec_char_faces(
            seq![spec_char(0x31, true, false, true), spec_char(0x20E3, false, false, false)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        // U+2764 U+FE0E and U+1F600 U+FE0E as keys.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0xFE0E, false, false, false)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        spec_char_faces(
            seq![spec_char(0x1F600, true, true, true), spec_char(0xFE0E, false, false, false)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::Text],
        // U+2764, then U+FE0E starting a cluster of its own, as a key.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0xFE0E, false, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::Text],
        // The copyright sign, U+00A9, and e with an acute, U+00E9, as keys.
        spec_char_faces(
            seq![spec_char(0xA9, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System],
        spec_char_faces(
            seq![spec_char(0xE9, false, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text],
        // The ASCII bound: U+0080 and U+007F, each given Emoji, as keys.
        spec_char_faces(
            seq![spec_char(0x80, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System],
        spec_char_faces(
            seq![spec_char(0x7F, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text],
        // a U+2764, and U+2764 U+0301, as keys.
        spec_char_faces(
            seq![spec_char(0x61, false, false, true), spec_char(0x2764, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::Text, Face::System],
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true), spec_char(0x301, false, false, false)],
            TextKind::ReactionKey,
            EmojiSetting::System,
            spec_platform(true, true),
        ) == seq![Face::System, Face::System],
        // A heart as a key under Twemoji, and under OpenMoji where bundled colour
        // faces are not drawn.
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::Twemoji,
            spec_platform(true, false),
        ) == seq![Face::Twemoji],
        spec_char_faces(
            seq![spec_char(0x2764, true, false, true)],
            TextKind::ReactionKey,
            EmojiSetting::OpenMoji,
            spec_platform(false, false),
        ) == seq![Face::System],
{
    reveal_with_fuel(spec_holds_mark, 4);
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_two_clusters(
        seq![spec_char(0x2764, true, false, true)],
        seq![spec_char(0x2764, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    assert(seq![spec_char(0x2764, true, false, true), spec_char(0x2764, true, false, true)]
        =~= seq![spec_char(0x2764, true, false, true)] + seq![
        spec_char(0x2764, true, false, true),
    ]);
    lemma_two_clusters(
        seq![spec_char(0x2764, true, false, true)],
        seq![spec_char(0x2764, true, false, true)],
        TextKind::Prose,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    assert(seq![spec_char(0x2764, true, false, true), spec_char(0x2764, true, false, true)]
        =~= seq![spec_char(0x2764, true, false, true)] + seq![
        spec_char(0x2764, true, false, true),
    ]);
    lemma_one_cluster(
        seq![spec_char(0x31, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x31, true, false, true), spec_char(0x20E3, false, false, false)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true), spec_char(0xFE0E, false, false, false)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x1F600, true, true, true), spec_char(0xFE0E, false, false, false)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_two_clusters(
        seq![spec_char(0x2764, true, false, true)],
        seq![spec_char(0xFE0E, false, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    assert(seq![spec_char(0x2764, true, false, true), spec_char(0xFE0E, false, false, true)]
        =~= seq![spec_char(0x2764, true, false, true)] + seq![
        spec_char(0xFE0E, false, false, true),
    ]);
    lemma_one_cluster(
        seq![spec_char(0xA9, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0xE9, false, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x80, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x7F, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_two_clusters(
        seq![spec_char(0x61, false, false, true)],
        seq![spec_char(0x2764, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    assert(seq![spec_char(0x61, false, false, true), spec_char(0x2764, true, false, true)] =~= seq![
        spec_char(0x61, false, false, true),
    ] + seq![spec_char(0x2764, true, false, true)]);
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true), spec_char(0x301, false, false, false)],
        TextKind::ReactionKey,
        EmojiSetting::System,
        spec_platform(true, true),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::Twemoji,
        spec_platform(true, false),
    );
    lemma_one_cluster(
        seq![spec_char(0x2764, true, false, true)],
        TextKind::ReactionKey,
        EmojiSetting::OpenMoji,
        spec_platform(false, false),
    );
}

/// EP-8, as a relation: a reaction key draws as emoji every cluster that prose
/// draws as emoji, in the same face, and differs from prose only where a
/// character above ASCII has `Emoji=Yes`.
pub proof fn lemma_ep8_a_key_only_adds_emoji(
    text: Seq<EmojiChar>,
    setting: EmojiSetting,
    platform: EmojiPlatform,
)
    ensures
        spec_char_faces(text, TextKind::ReactionKey, setting, platform).len() == text.len(),
        forall|k: int|
            #![trigger spec_char_faces(text, TextKind::Prose, setting, platform)[k]]
            0 <= k < text.len() && spec_char_faces(text, TextKind::Prose, setting, platform)[k]
                != Face::Text ==> spec_char_faces(text, TextKind::ReactionKey, setting, platform)[k]
                == spec_char_faces(text, TextKind::Prose, setting, platform)[k],
        (forall|k: int| 0 <= k < text.len() ==> (#[trigger] text[k]).code < 0x80 || !text[k].emoji)
            ==> spec_char_faces(text, TextKind::ReactionKey, setting, platform) == spec_char_faces(
            text,
            TextKind::Prose,
            setting,
            platform,
        ),
{
    let key = spec_char_faces(text, TextKind::ReactionKey, setting, platform);
    let prose = spec_char_faces(text, TextKind::Prose, setting, platform);
    if spec_no_key_emoji(text) {
        assert forall|k: int| 0 <= k < text.len() implies #[trigger] key[k] == prose[k] by {
            lemma_cluster_start_bounds(text, k);
            let s = spec_cluster_start(text, k);
            assert(text[s].code < 0x80 || !text[s].emoji);
        }
        assert(key =~= prose);
    }
}

} // verus!
