// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Which parts of a text are drawn as emoji, and in which face: component 50
//! of [verification.md](../../../docs/verification.md), properties EP-1 to
//! EP-8 (D133, Q411).
//!
//! The shell splits a text into grapheme clusters and looks up each
//! character's `Emoji` and `Emoji_Presentation` properties (EX-3), and passes
//! one [`EmojiChar`] per character, and whether the text is a reaction key.
//! [`emoji_runs`] decides, cluster by cluster, whether it is drawn as emoji or
//! as text by Unicode's presentation rule (UTS #51) as D133 states it, with
//! D133's proposed rule for reaction keys (Q411), which face each emoji
//! cluster takes from
//! the `appearance.emoji` setting and two facts of the platform, and merges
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

/// The `appearance.emoji` setting (D133).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum EmojiSetting {
    /// The platform's emoji face, the default.
    System,
    /// The bundled Twemoji face.
    Twemoji,
    /// The bundled OpenMoji face.
    OpenMoji,
}

/// Two facts of the platform the window is drawn on (D133).
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct EmojiPlatform {
    /// Whether the bundled colour faces (Twemoji, OpenMoji) are drawn in
    /// colour here.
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
///   `Twemoji` or `OpenMoji` where `bundled_colour` is false.
/// - EP-6: under `System`, a flag cluster (two regional indicators, or
///   `U+1F3F4` and a tag character) takes `Twemoji` exactly where the
///   platform's face has no flags and `bundled_colour` is true.
/// - EP-7: no precondition, no panic, for any codes and flags.
/// - EP-8: in a reaction key, a cluster whose first character has
///   `Emoji=Yes` and is not ASCII, and whose second is not `U+FE0E`, is emoji
///   (D133's proposed rule, pending Q411); in prose it follows EP-4 alone.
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
    // A stub (D71): the verus-prover writes the body. It gives no runs, which
    // EP-1 refuses for any text but the empty one.
    let _ = text;
    let _ = kind;
    let _ = setting;
    let _ = platform;
    Vec::new()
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
/// zero-width joiner and fire. Two of those neighbours (`U+1F3FA`, `U+1F400`)
/// start a cluster of their own in real text; the cases join them to the one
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
{
}

/// EP-6, in values: flags in text. Germany (two regional indicators) under
/// `System` is `Twemoji` only where the platform's face lacks flags and
/// bundled colour faces are drawn; under `OpenMoji` it is `OpenMoji`. The
/// England flag (`U+1F3F4` and tag characters) is a flag; a lone regional
/// indicator, a lone `U+1F3F4` and the pirate flag (`U+1F3F4 U+200D U+2620
/// U+FE0F`) are not. The first and last regional indicators make a flag, and
/// the characters either side of their range do not, second or first; so do
/// `U+1F3F4` with the first and the last tag character, and not with the
/// characters either side of the tags' range. Two flags side by side are each
/// a flag, and a flag beside another emoji leaves it `System`. A pair joined
/// here into one cluster that real text would split is joined so that the
/// range alone decides, as the core takes the flags as given.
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
}

} // verus!
