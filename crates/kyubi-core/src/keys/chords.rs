// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Chords the operating system reserves: which keystrokes of a keymap the
//! system takes before kyubi sees them, or gives a meaning of its own.
//!
//! Properties KT-20 to KT-22 of component 15 of
//! [verification.md](../../../../docs/verification.md), for the row "A chord
//! the OS reserves" of the table under
//! [Conflict detection](../../../../docs/ui-and-keyboard.md#conflict-detection).
//! The design gives five examples and no list; the table here is a
//! proposal, with the source of each row in verification.md.
//!
//! The keymap's loader converts each keystroke of a binding, as GPUI parsed
//! it, to a [`Chord`], and asks [`first_reserved`] with the operating system
//! kyubi runs on. A binding with a reserved keystroke gets a finding of the
//! kind `Reserved`, whose severity is `finding_severity`'s (KT-12). The
//! operating system is an argument, so the answer for each system can be
//! asked, and tested, on any of them.
use vstd::prelude::*;

verus! {

/// Whether a chord holds exactly these of the four modifiers the table
/// reads. The function key (`fn`) is not read.
pub open spec fn spec_mods(
    chord: Chord,
    control: bool,
    alt: bool,
    shift: bool,
    platform: bool,
) -> bool {
    chord.control == control && chord.alt == alt && chord.shift == shift && chord.platform
        == platform
}

/// KT-20. Reserved on every system: `ctrl-space`, which switches the input
/// method.
pub closed spec fn spec_reserved_everywhere(chord: Chord) -> bool {
    chord.key is Space && spec_mods(chord, true, false, false, false)
}

/// KT-20. The chords Windows reserves: every chord with the Windows key,
/// and those of the table.
pub closed spec fn spec_reserved_windows(chord: Chord) -> bool {
    chord.platform || match chord.key {
        ChordKey::F(n) => n == 4 && spec_mods(chord, false, true, false, false),
        ChordKey::Space => spec_mods(chord, false, true, false, false),
        ChordKey::Tab => spec_mods(chord, false, true, false, false) || spec_mods(
            chord,
            false,
            true,
            true,
            false,
        ) || spec_mods(chord, true, true, false, false),
        ChordKey::Escape => spec_mods(chord, false, true, false, false) || spec_mods(
            chord,
            false,
            true,
            true,
            false,
        ) || spec_mods(chord, true, false, false, false) || spec_mods(
            chord,
            true,
            false,
            true,
            false,
        ),
        ChordKey::Delete => spec_mods(chord, true, true, false, false),
        _ => false,
    }
}

/// KT-20. The chords macOS reserves: those of the table. The platform key
/// is Command there, and most chords with it are an application's own.
pub closed spec fn spec_reserved_macos(chord: Chord) -> bool {
    match chord.key {
        ChordKey::Space => spec_mods(chord, false, false, false, true) || spec_mods(
            chord,
            false,
            true,
            false,
            true,
        ) || spec_mods(chord, true, true, false, false),
        ChordKey::Tab => spec_mods(chord, false, false, false, true) || spec_mods(
            chord,
            false,
            false,
            true,
            true,
        ),
        ChordKey::Escape => spec_mods(chord, false, true, false, true),
        ChordKey::Up | ChordKey::Down => spec_mods(chord, true, false, false, false),
        ChordKey::Char(c) => if c == 'q' {
            spec_mods(chord, true, false, false, true) || spec_mods(chord, false, false, true, true)
                || spec_mods(chord, false, true, true, true)
        } else if c == '3' || c == '4' || c == '5' {
            spec_mods(chord, false, false, true, true)
        } else if c == 'd' {
            spec_mods(chord, false, true, false, true)
        } else {
            false
        },
        _ => false,
    }
}

/// KT-20. The chords a Linux desktop reserves: every chord with the Super
/// key, and those of the table.
pub closed spec fn spec_reserved_linux(chord: Chord) -> bool {
    chord.platform || match chord.key {
        ChordKey::F(n) => (n == 2 && spec_mods(chord, false, true, false, false)) || (n == 4
            && spec_mods(chord, false, true, false, false)) || (1 <= n <= 12 && spec_mods(
            chord,
            true,
            true,
            false,
            false,
        )),
        ChordKey::Space => spec_mods(chord, false, true, false, false),
        ChordKey::Tab => spec_mods(chord, false, true, false, false) || spec_mods(
            chord,
            false,
            true,
            true,
            false,
        ) || spec_mods(chord, true, true, false, false),
        ChordKey::Escape => spec_mods(chord, false, true, false, false) || spec_mods(
            chord,
            false,
            true,
            true,
            false,
        ),
        ChordKey::Delete => spec_mods(chord, true, true, false, false),
        _ => false,
    }
}

/// KT-20, KT-21. Whether an operating system reserves a chord: it is
/// reserved on every system, or it is in that system's table.
pub closed spec fn spec_reserved_chord(os: System, chord: Chord) -> bool {
    spec_reserved_everywhere(chord) || match os {
        System::Windows => spec_reserved_windows(chord),
        System::MacOs => spec_reserved_macos(chord),
        System::Linux => spec_reserved_linux(chord),
    }
}

/// An operating system kyubi runs on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum System {
    /// Windows.
    Windows,
    /// macOS.
    MacOs,
    /// A Linux desktop.
    Linux,
}

/// The key of a chord, as far as the table reads it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChordKey {
    /// `space`.
    Space,
    /// `tab`.
    Tab,
    /// `escape`.
    Escape,
    /// `delete`.
    Delete,
    /// `up`.
    Up,
    /// `down`.
    Down,
    /// A function key, by its number: `f4` is `F(4)`.
    F(u8),
    /// A key GPUI names by one character, by that character as GPUI writes
    /// it: a lower-case letter, a digit or a sign.
    Char(char),
    /// Any other key.
    Other,
}

/// One keystroke of a binding, as GPUI parsed it: its modifiers and its
/// key. `platform` is the Windows key, Command or Super.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Chord {
    /// Control is held.
    pub control: bool,
    /// Alt, or Option, is held.
    pub alt: bool,
    /// Shift is held.
    pub shift: bool,
    /// The platform key is held.
    pub platform: bool,
    /// The function key (`fn`) is held. The table does not read it.
    pub function: bool,
    /// The key.
    pub key: ChordKey,
}

/// Decides whether an operating system reserves a chord.
///
/// - KT-20: the answer is the table's, for the system asked about: a chord
///   is reserved when it is reserved on every system (`ctrl-space`) or is
///   in that system's rows.
/// - KT-21: a row names its modifiers exactly, so a chord with one modifier
///   more is another chord; the function key alone is not read. No chord
///   without control, alt or the platform key is reserved. On Windows and
///   on Linux every chord with the platform key is.
/// - The function has no precondition and never panics.
pub fn reserved_chord(os: System, chord: Chord) -> (reserved: bool)
    ensures
        reserved == spec_reserved_chord(os, chord),
        // KT-21. Never without control, alt or the platform key.
        reserved ==> chord.control || chord.alt || chord.platform,
        // KT-21. The platform key, on Windows and on Linux.
        chord.platform && !(os is MacOs) ==> reserved,
        // KT-20. `ctrl-space`, everywhere.
        chord.key is Space && chord.control && !chord.alt && !chord.shift && !chord.platform
            ==> reserved,
        // KT-21. A key the table names nowhere is reserved only with the
        // platform key.
        chord.key is Other && !chord.platform ==> !reserved,
{
    let mods = (chord.control, chord.alt, chord.shift, chord.platform);
    let everywhere = matches!(chord.key, ChordKey::Space)
        && matches!(
        mods,
        (true, false, false, false)
    );
    everywhere || match os {
        System::Windows => reserved_windows(chord),
        System::MacOs => reserved_macos(chord),
        System::Linux => reserved_linux(chord),
    }
}

/// The rows of Windows (KT-20).
#[expect(
    clippy::unnested_or_patterns,
    reason = "one pattern a row of the table, with its four modifiers as `spec_mods` reads them"
)]
fn reserved_windows(chord: Chord) -> (reserved: bool)
    ensures
        reserved == spec_reserved_windows(chord),
{
    let mods = (chord.control, chord.alt, chord.shift, chord.platform);
    chord.platform || match chord.key {
        ChordKey::F(n) => n == 4 && matches!(mods, (false, true, false, false)),
        ChordKey::Space => matches!(mods, (false, true, false, false)),
        ChordKey::Tab => matches!(
            mods,
            (false, true, false, false) | (false, true, true, false) | (true, true, false, false)
        ),
        ChordKey::Escape => matches!(
            mods,
            (false, true, false, false) | (false, true, true, false) | (true, false, false, false)
                | (true, false, true, false)
        ),
        ChordKey::Delete => matches!(mods, (true, true, false, false)),
        _ => false,
    }
}

/// The rows of macOS (KT-20).
#[expect(
    clippy::unnested_or_patterns,
    reason = "one pattern a row of the table, with its four modifiers as `spec_mods` reads them"
)]
fn reserved_macos(chord: Chord) -> (reserved: bool)
    ensures
        reserved == spec_reserved_macos(chord),
{
    let mods = (chord.control, chord.alt, chord.shift, chord.platform);
    match chord.key {
        ChordKey::Space => matches!(
            mods,
            (false, false, false, true) | (false, true, false, true) | (true, true, false, false)
        ),
        ChordKey::Tab => matches!(mods, (false, false, false, true) | (false, false, true, true)),
        ChordKey::Escape => matches!(mods, (false, true, false, true)),
        ChordKey::Up | ChordKey::Down => matches!(mods, (true, false, false, false)),
        ChordKey::Char(c) => if c == 'q' {
            matches!(mods, (true, false, false, true) | (false, false, true, true) | (false, true, true, true))
        } else if c == '3' || c == '4' || c == '5' {
            matches!(mods, (false, false, true, true))
        } else if c == 'd' {
            matches!(mods, (false, true, false, true))
        } else {
            false
        },
        _ => false,
    }
}

/// The rows of a Linux desktop (KT-20).
#[expect(
    clippy::unnested_or_patterns,
    reason = "one pattern a row of the table, with its four modifiers as `spec_mods` reads them"
)]
fn reserved_linux(chord: Chord) -> (reserved: bool)
    ensures
        reserved == spec_reserved_linux(chord),
{
    let mods = (chord.control, chord.alt, chord.shift, chord.platform);
    chord.platform || match chord.key {
        ChordKey::F(n) => ((n == 2 || n == 4) && matches!(mods, (false, true, false, false))) || (
        matches!(n, 1..=12) && matches!(mods, (true, true, false, false))),
        ChordKey::Space => matches!(mods, (false, true, false, false)),
        ChordKey::Tab => matches!(
            mods,
            (false, true, false, false) | (false, true, true, false) | (true, true, false, false)
        ),
        ChordKey::Escape => matches!(mods, (false, true, false, false) | (false, true, true, false)),
        ChordKey::Delete => matches!(mods, (true, true, false, false)),
        _ => false,
    }
}

/// Finds the first keystroke of a binding that the operating system
/// reserves.
///
/// - KT-22: the answer is the place of the first reserved keystroke of
///   `strokes`, and `None` exactly when none of them is reserved. A binding
///   of no keystrokes has none.
/// - The function has no precondition and never panics.
pub fn first_reserved(os: System, strokes: &[Chord]) -> (at: Option<usize>)
    ensures
        at matches Some(i) ==> i < strokes@.len() && spec_reserved_chord(os, strokes@[i as int])
            && forall|j: int|
            #![trigger strokes@[j]]
            0 <= j < i ==> !spec_reserved_chord(os, strokes@[j]),
        at is None <==> forall|j: int|
            #![trigger strokes@[j]]
            0 <= j < strokes@.len() ==> !spec_reserved_chord(os, strokes@[j]),
{
    let mut at: usize = 0;
    while at < strokes.len()
        invariant
            at <= strokes@.len(),
            forall|j: int|
                #![trigger strokes@[j]]
                0 <= j < at ==> !spec_reserved_chord(os, strokes@[j]),
        decreases strokes.len() - at,
    {
        if reserved_chord(os, strokes[at]) {
            return Some(at);
        }
        at += 1;
    }
    None
}

/// A chord of a key and four modifiers, without the function key.
pub open spec fn spec_chord(
    control: bool,
    alt: bool,
    shift: bool,
    platform: bool,
    key: ChordKey,
) -> Chord {
    Chord { control, alt, shift, platform, function: false, key }
}

/// KT-20. The design's five examples: `alt-f4` and `alt-space` on Windows,
/// `cmd-space` and `cmd-tab` on macOS, and `ctrl-space` on each system.
pub proof fn lemma_kt20_the_designs_examples()
    ensures
        spec_reserved_chord(System::Windows, spec_chord(false, true, false, false, ChordKey::F(4))),
        spec_reserved_chord(
            System::Windows,
            spec_chord(false, true, false, false, ChordKey::Space),
        ),
        spec_reserved_chord(System::MacOs, spec_chord(false, false, false, true, ChordKey::Space)),
        spec_reserved_chord(System::MacOs, spec_chord(false, false, false, true, ChordKey::Tab)),
        spec_reserved_chord(
            System::Windows,
            spec_chord(true, false, false, false, ChordKey::Space),
        ),
        spec_reserved_chord(System::MacOs, spec_chord(true, false, false, false, ChordKey::Space)),
        spec_reserved_chord(System::Linux, spec_chord(true, false, false, false, ChordKey::Space)),
{
}

/// KT-20. The table by key, for a chord without the platform key on Windows
/// and on Linux, where every chord with it is reserved, and for every chord
/// on macOS. Each line gives, for one key, the modifiers that are reserved
/// on each system; a key with no line is reserved on none.
pub proof fn lemma_kt20_the_table_by_key(chord: Chord)
    ensures
// `space`.

        chord.key is Space && !chord.platform ==> (spec_reserved_chord(System::Windows, chord)
            <==> (spec_mods(chord, true, false, false, false) || spec_mods(
            chord,
            false,
            true,
            false,
            false,
        ))) && (spec_reserved_chord(System::Linux, chord) <==> (spec_mods(
            chord,
            true,
            false,
            false,
            false,
        ) || spec_mods(chord, false, true, false, false))),
        chord.key is Space ==> (spec_reserved_chord(System::MacOs, chord) <==> (spec_mods(
            chord,
            true,
            false,
            false,
            false,
        ) || spec_mods(chord, false, false, false, true) || spec_mods(
            chord,
            false,
            true,
            false,
            true,
        ) || spec_mods(chord, true, true, false, false))),
        // `tab`.
        chord.key is Tab && !chord.platform ==> (spec_reserved_chord(System::Windows, chord)
            <==> chord.alt && !(chord.control && chord.shift)) && (spec_reserved_chord(
            System::Linux,
            chord,
        ) <==> chord.alt && !(chord.control && chord.shift)),
        chord.key is Tab ==> (spec_reserved_chord(System::MacOs, chord) <==> chord.platform
            && !chord.control && !chord.alt),
        // `escape`.
        chord.key is Escape && !chord.platform ==> (spec_reserved_chord(System::Windows, chord)
            <==> (chord.control != chord.alt)) && (spec_reserved_chord(System::Linux, chord)
            <==> chord.alt && !chord.control),
        chord.key is Escape ==> (spec_reserved_chord(System::MacOs, chord) <==> spec_mods(
            chord,
            false,
            true,
            false,
            true,
        )),
        // `delete`.
        chord.key is Delete && !chord.platform ==> (spec_reserved_chord(System::Windows, chord)
            <==> spec_mods(chord, true, true, false, false)) && (spec_reserved_chord(
            System::Linux,
            chord,
        ) <==> spec_mods(chord, true, true, false, false)),
        chord.key is Delete ==> !spec_reserved_chord(System::MacOs, chord),
        // The arrows.
        chord.key is Up || chord.key is Down ==> (spec_reserved_chord(System::MacOs, chord)
            <==> spec_mods(chord, true, false, false, false)) && (!chord.platform
            ==> !spec_reserved_chord(System::Windows, chord) && !spec_reserved_chord(
            System::Linux,
            chord,
        )),
        // The function keys.
        chord.key matches ChordKey::F(n) ==> !spec_reserved_chord(System::MacOs, chord) && (
        !chord.platform ==> (spec_reserved_chord(System::Windows, chord) <==> n == 4 && spec_mods(
            chord,
            false,
            true,
            false,
            false,
        )) && (spec_reserved_chord(System::Linux, chord) <==> ((n == 2 || n == 4) && spec_mods(
            chord,
            false,
            true,
            false,
            false,
        )) || (1 <= n <= 12 && spec_mods(chord, true, true, false, false)))),
        // The keys of one character.
        chord.key matches ChordKey::Char(c) ==> (!chord.platform ==> !spec_reserved_chord(
            System::Windows,
            chord,
        ) && !spec_reserved_chord(System::Linux, chord)) && (spec_reserved_chord(
            System::MacOs,
            chord,
        ) ==> (c == 'q' || c == '3' || c == '4' || c == '5' || c == 'd') && chord.platform && (
        chord.control || chord.alt || chord.shift)),
        // Every other key.
        chord.key is Other ==> !spec_reserved_chord(System::MacOs, chord) && (!chord.platform
            ==> !spec_reserved_chord(System::Windows, chord) && !spec_reserved_chord(
            System::Linux,
            chord,
        )),
{
}

/// KT-20. The rows of macOS for the keys of one character, and rows that
/// are not there: `cmd-q` alone, `cmd-3`, and `shift-cmd-6`.
pub proof fn lemma_kt20_macos_in_values()
    ensures
        spec_reserved_chord(
            System::MacOs,
            spec_chord(true, false, false, true, ChordKey::Char('q')),
        ),
        spec_reserved_chord(
            System::MacOs,
            spec_chord(false, false, true, true, ChordKey::Char('q')),
        ),
        spec_reserved_chord(
            System::MacOs,
            spec_chord(false, true, true, true, ChordKey::Char('q')),
        ),
        spec_reserved_chord(
            System::MacOs,
            spec_chord(false, false, true, true, ChordKey::Char('3')),
        ),
        spec_reserved_chord(
            System::MacOs,
            spec_chord(false, false, true, true, ChordKey::Char('4')),
        ),
        spec_reserved_chord(
            System::MacOs,
            spec_chord(false, false, true, true, ChordKey::Char('5')),
        ),
        spec_reserved_chord(
            System::MacOs,
            spec_chord(false, true, false, true, ChordKey::Char('d')),
        ),
        spec_reserved_chord(System::MacOs, spec_chord(true, false, false, false, ChordKey::Up)),
        spec_reserved_chord(System::MacOs, spec_chord(true, false, false, false, ChordKey::Down)),
        spec_reserved_chord(System::MacOs, spec_chord(false, true, false, true, ChordKey::Escape)),
        spec_reserved_chord(System::MacOs, spec_chord(false, true, false, true, ChordKey::Space)),
        spec_reserved_chord(System::MacOs, spec_chord(true, true, false, false, ChordKey::Space)),
        spec_reserved_chord(System::MacOs, spec_chord(false, false, true, true, ChordKey::Tab)),
        !spec_reserved_chord(
            System::MacOs,
            spec_chord(false, false, false, true, ChordKey::Char('q')),
        ),
        !spec_reserved_chord(
            System::MacOs,
            spec_chord(false, false, false, true, ChordKey::Char('3')),
        ),
        !spec_reserved_chord(
            System::MacOs,
            spec_chord(false, false, true, true, ChordKey::Char('6')),
        ),
        !spec_reserved_chord(
            System::MacOs,
            spec_chord(false, false, false, true, ChordKey::Char('k')),
        ),
        !spec_reserved_chord(System::MacOs, spec_chord(false, true, false, false, ChordKey::F(4))),
        !spec_reserved_chord(System::MacOs, spec_chord(false, true, false, false, ChordKey::Space)),
{
}

/// KT-21. The rules of the table. A chord without control, alt and the
/// platform key is reserved nowhere. On Windows and on Linux every chord
/// with the platform key is reserved. The function key changes no answer.
/// What is reserved on every system is reserved on each. And chords kyubi
/// binds by default are reserved nowhere: `alt-x`, `alt-up`, `ctrl-w`,
/// `ctrl-shift-h`, `ctrl-,`, `ctrl-d`, `escape`, `tab` and `shift-tab`.
pub proof fn lemma_kt21_the_rules_of_the_table(os: System, chord: Chord)
    ensures
        !chord.control && !chord.alt && !chord.platform ==> !spec_reserved_chord(os, chord),
        chord.platform && !(os is MacOs) ==> spec_reserved_chord(os, chord),
        spec_reserved_chord(os, chord) == spec_reserved_chord(
            os,
            Chord { function: !chord.function, ..chord },
        ),
        spec_reserved_everywhere(chord) ==> spec_reserved_chord(os, chord),
        !spec_reserved_chord(os, spec_chord(false, true, false, false, ChordKey::Char('x'))),
        !spec_reserved_chord(os, spec_chord(false, true, false, false, ChordKey::Up)),
        !spec_reserved_chord(os, spec_chord(true, false, false, false, ChordKey::Char('w'))),
        !spec_reserved_chord(os, spec_chord(true, false, true, false, ChordKey::Char('h'))),
        !spec_reserved_chord(os, spec_chord(true, false, false, false, ChordKey::Char(','))),
        !spec_reserved_chord(os, spec_chord(true, false, false, false, ChordKey::Char('d'))),
        !spec_reserved_chord(os, spec_chord(false, false, false, false, ChordKey::Escape)),
        !spec_reserved_chord(os, spec_chord(false, false, false, false, ChordKey::Tab)),
        !spec_reserved_chord(os, spec_chord(false, false, true, false, ChordKey::Tab)),
{
}

/// KT-22. The first reserved keystroke, in values, on Windows: `ctrl-w`
/// then `alt-f4` has its second keystroke reserved, and `ctrl-w` then
/// `ctrl-shift-h` has none.
pub proof fn lemma_kt22_the_first_reserved_keystroke_in_values(strokes: Seq<Chord>)
    requires
        strokes.len() == 2,
        strokes[0] == spec_chord(true, false, false, false, ChordKey::Char('w')),
    ensures
        !spec_reserved_chord(System::Windows, strokes[0]),
        strokes[1] == spec_chord(false, true, false, false, ChordKey::F(4)) ==> spec_reserved_chord(
            System::Windows,
            strokes[1],
        ) && !spec_reserved_chord(System::MacOs, strokes[1]),
        strokes[1] == spec_chord(true, false, true, false, ChordKey::Char('h'))
            ==> !spec_reserved_chord(System::Windows, strokes[1]),
{
}

} // verus!
