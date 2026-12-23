// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Key badges: which key an element on screen shows while a modifier is
//! held, and when such badges are on screen at all (D861).
//!
//! Component 154 of [verification.md](../../../../docs/verification.md),
//! properties KB-1 to KB-9. The shell converts the first keystroke of each
//! binding of an element to a [`Chord`], and asks [`key_badge`] for each
//! element it draws while [`badge_step`] says that badges are shown. The
//! delay's timer is the shell's: it starts one when a step says so, and drops
//! it as soon as the state is not [`BadgeState::Waiting`].
use vstd::prelude::*;

use super::chords::{Chord, ChordKey};

verus! {

/// KB-1. Whether one of the modifiers that bring badges is held: control, alt
/// or the platform key. Shift is held to type and to select, and the function
/// key to reach keys, so neither brings any by itself.
pub closed spec fn spec_leads(held: HeldModifiers) -> bool {
    held.control || held.alt || held.platform
}

/// KB-5. The digit that a US layout types this character for with shift, if
/// it is one of the nine that choose something from a list.
pub closed spec fn spec_shifted_digit(key: ChordKey) -> Option<char> {
    match key {
        ChordKey::Char(c) => if c == '!' {
            Some('1')
        } else if c == '@' {
            Some('2')
        } else if c == '#' {
            Some('3')
        } else if c == '$' {
            Some('4')
        } else if c == '%' {
            Some('5')
        } else if c == '^' {
            Some('6')
        } else if c == '&' {
            Some('7')
        } else if c == '*' {
            Some('8')
        } else if c == '(' {
            Some('9')
        } else {
            None
        },
        _ => None,
    }
}

/// KB-3, KB-5. Whether a chord takes shift: it is written with it, or with
/// the character that shift and a digit type.
pub closed spec fn spec_takes_shift(chord: Chord) -> bool {
    chord.shift || spec_shifted_digit(chord.key) is Some
}

/// KB-2. Whether a chord is typed with exactly these modifiers.
pub closed spec fn spec_with(chord: Chord, held: HeldModifiers) -> bool {
    held == HeldModifiers {
        control: chord.control,
        alt: chord.alt,
        shift: spec_takes_shift(chord),
        platform: chord.platform,
        function: chord.function,
    }
}

/// The held modifiers, and shift.
pub closed spec fn spec_and_shift(held: HeldModifiers) -> HeldModifiers {
    HeldModifiers { shift: true, ..held }
}

/// KB-4. Whether `at` is the last of the chords that are typed with exactly
/// these modifiers.
pub closed spec fn spec_last_with(bindings: Seq<Chord>, held: HeldModifiers, at: int) -> bool {
    &&& 0 <= at < bindings.len()
    &&& spec_with(bindings[at], held)
    &&& forall|later: int|
        at < later < bindings.len() ==> !spec_with(#[trigger] bindings[later], held)
}

/// KB-2. Whether no chord is typed with exactly these modifiers.
pub closed spec fn spec_none_with(bindings: Seq<Chord>, held: HeldModifiers) -> bool {
    forall|i: int| 0 <= i < bindings.len() ==> !spec_with(#[trigger] bindings[i], held)
}

/// KB-1 to KB-5. Whether `badge` is what an element with these bindings shows:
/// the last one typed with the held modifiers, brightly; where there is none
/// and shift is not held, the last one that takes shift as well, dimly; and
/// otherwise nothing.
pub closed spec fn spec_badge(
    held: HeldModifiers,
    acts: bool,
    bindings: Seq<Chord>,
    badge: Option<KeyBadge>,
) -> bool {
    let shows = acts && spec_leads(held);
    let bright = shows && !spec_none_with(bindings, held);
    let dim = shows && !bright && !held.shift && !spec_none_with(bindings, spec_and_shift(held));
    match badge {
        None => !bright && !dim,
        Some(shown) => {
            &&& bright || dim
            &&& shown.bright == bright
            &&& spec_last_with(
                bindings,
                if bright {
                    held
                } else {
                    spec_and_shift(held)
                },
                shown.binding as int,
            )
            &&& shown.digit == spec_shifted_digit(bindings[shown.binding as int].key)
        },
    }
}

/// KB-6 to KB-8. The state after an event: a modifier that brings badges
/// starts the wait, or shows them at once; the end of the wait shows them; a
/// key or a mouse button spends them; and they are over with the last such
/// modifier, with the window's place in front, and with the setting.
pub closed spec fn spec_badge_state(
    state: BadgeState,
    event: BadgeEvent,
    on: bool,
    at_once: bool,
) -> BadgeState {
    if !on {
        BadgeState::Idle
    } else {
        match event {
            BadgeEvent::Modifiers(held) => if !spec_leads(held) {
                BadgeState::Idle
            } else if state is Idle {
                if at_once {
                    BadgeState::Shown
                } else {
                    BadgeState::Waiting
                }
            } else {
                state
            },
            BadgeEvent::KeyPressed | BadgeEvent::MousePressed => if state is Idle {
                BadgeState::Idle
            } else {
                BadgeState::Spent
            },
            BadgeEvent::DelayOver => if state is Waiting {
                BadgeState::Shown
            } else {
                state
            },
            BadgeEvent::WindowInactive => BadgeState::Idle,
        }
    }
}

/// The state after these events, with the badges turned on and a delay.
pub closed spec fn spec_run(state: BadgeState, events: Seq<BadgeEvent>) -> BadgeState
    decreases events.len(),
{
    if events.len() == 0 {
        state
    } else {
        spec_badge_state(spec_run(state, events.drop_last()), events.last(), true, false)
    }
}

/// The modifiers that are held, as the window last heard.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct HeldModifiers {
    /// Control is held.
    pub control: bool,
    /// Alt, or Option, is held.
    pub alt: bool,
    /// Shift is held.
    pub shift: bool,
    /// The platform key is held: the Windows key, Command or Super.
    pub platform: bool,
    /// The function key (`fn`) is held.
    pub function: bool,
}

/// The badge an element shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct KeyBadge {
    /// The binding whose keys it shows, by its place in the list.
    pub binding: usize,
    /// Whether the held modifiers are all the binding takes. A badge that is
    /// not bright takes shift as well.
    pub bright: bool,
    /// The digit to show in place of the first keystroke's key, `'1'` to
    /// `'9'`, where the binding is written with the character that shift and
    /// this digit type.
    pub digit: Option<char>,
}

/// How far a window is with its key badges.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeState {
    /// No modifier brings badges. A window starts so.
    Idle,
    /// A modifier is held and the delay runs.
    Waiting,
    /// The badges are on screen.
    Shown,
    /// A key or a mouse button was pressed with the modifier, so there are no
    /// badges until it is let go.
    Spent,
}

/// What a window hears that its key badges depend on.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum BadgeEvent {
    /// The held modifiers are now these.
    Modifiers(HeldModifiers),
    /// A key was pressed.
    KeyPressed,
    /// A mouse button was pressed.
    MousePressed,
    /// The delay's timer ran out.
    DelayOver,
    /// The window is no longer the active one.
    WindowInactive,
}

/// What a step of the key badges leaves.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct BadgeStep {
    /// The state from now on. Badges are on screen exactly while it is
    /// [`BadgeState::Shown`].
    pub state: BadgeState,
    /// Whether the delay's timer is to be started now.
    pub start_delay: bool,
}

/// KB-1. Whether one of the modifiers that bring badges is held.
fn leads(held: HeldModifiers) -> (leads: bool)
    ensures
        leads == spec_leads(held),
{
    held.control || held.alt || held.platform
}

/// KB-5. The digit that shift and a US layout type this key's character from.
fn shifted_digit(key: ChordKey) -> (digit: Option<char>)
    ensures
        digit == spec_shifted_digit(key),
{
    match key {
        ChordKey::Char('!') => Some('1'),
        ChordKey::Char('@') => Some('2'),
        ChordKey::Char('#') => Some('3'),
        ChordKey::Char('$') => Some('4'),
        ChordKey::Char('%') => Some('5'),
        ChordKey::Char('^') => Some('6'),
        ChordKey::Char('&') => Some('7'),
        ChordKey::Char('*') => Some('8'),
        ChordKey::Char('(') => Some('9'),
        _ => None,
    }
}

/// KB-2. Whether a chord is typed with exactly these modifiers.
fn typed_with(chord: Chord, held: HeldModifiers) -> (with: bool)
    ensures
        with == spec_with(chord, held),
{
    let shift = chord.shift || shifted_digit(chord.key).is_some();
    held.control == chord.control && held.alt == chord.alt && held.shift == shift && held.platform
        == chord.platform && held.function == chord.function
}

/// KB-4. The last of the chords that are typed with exactly these modifiers.
fn last_with(bindings: &[Chord], held: HeldModifiers) -> (last: Option<usize>)
    ensures
        match last {
            Some(at) => spec_last_with(bindings@, held, at as int),
            None => spec_none_with(bindings@, held),
        },
{
    let mut at = bindings.len();
    while at > 0
        invariant
            at <= bindings@.len(),
            forall|later: int|
                at <= later < bindings@.len() ==> !spec_with(#[trigger] bindings@[later], held),
        decreases at,
    {
        at -= 1;
        if typed_with(bindings[at], held) {
            return Some(at);
        }
    }
    None
}

/// Decides which badge an element shows while the modifiers `held` are held.
///
/// `acts` says whether the element acts where the focus is. `bindings` are
/// the first keystrokes of its bindings in force there, as the keymap writes
/// them and in rising precedence.
///
/// - KB-1: nothing where the element does not act, or neither control, alt
///   nor the platform key is held.
/// - KB-2, KB-3: a binding typed with exactly the held modifiers is bright;
///   where there is none and shift is not held, one that takes shift as well
///   is dim.
/// - KB-4: of several, the last.
/// - KB-5: a key written as the character that shift and a digit type counts
///   as shift and that digit.
/// - KB-9: the function has no precondition and never panics.
pub fn key_badge(held: HeldModifiers, acts: bool, bindings: &[Chord]) -> (badge: Option<KeyBadge>)
    ensures
        spec_badge(held, acts, bindings@, badge),
        // The same without the two lists of candidates. Nothing shows exactly
        // when the element does not act, no modifier leads, or each binding
        // with the held modifiers but for shift lacks the shift that is held.
        badge is None <==> !acts || !(held.control || held.alt || held.platform) || forall|i: int|
            0 <= i < bindings@.len() && (#[trigger] bindings@[i]).control == held.control
                && bindings@[i].alt == held.alt && bindings@[i].platform == held.platform
                && bindings@[i].function == held.function ==> held.shift && !bindings@[i].shift
                && spec_shifted_digit(bindings@[i].key) is None,
        // What shows has the held modifiers but for shift.
        badge matches Some(shown) ==> shown.binding < bindings@.len() && {
            let chord = bindings@[shown.binding as int];
            chord.control == held.control && chord.alt == held.alt && chord.platform
                == held.platform && chord.function == held.function
        },
        // Bright and dim differ by the shift that is still to press.
        badge matches Some(shown) ==> {
            let chord = bindings@[shown.binding as int];
            &&& shown.bright && !held.shift ==> !chord.shift && shown.digit is None
            &&& shown.bright && held.shift ==> chord.shift || shown.digit is Some
            &&& !shown.bright ==> !held.shift && (chord.shift || shown.digit is Some)
            &&& shown.digit == spec_shifted_digit(chord.key)
        },
        // It is the last such binding, but for those that differ from it by
        // shift; and dim only where no such binding does without shift.
        badge matches Some(shown) ==> forall|i: int|
            0 <= i < bindings@.len() && (#[trigger] bindings@[i]).control == held.control
                && bindings@[i].alt == held.alt && bindings@[i].platform == held.platform
                && bindings@[i].function == held.function ==> {
                let shift = bindings@[i].shift || spec_shifted_digit(bindings@[i].key) is Some;
                if shown.bright {
                    i <= shown.binding || shift != held.shift
                } else {
                    i <= shown.binding && shift
                }
            },
{
    if !acts || !leads(held) {
        return None;
    }
    let (binding, bright) = match last_with(bindings, held) {
        Some(at) => (at, true),
        None if held.shift => return None,
        None => (last_with(bindings, HeldModifiers { shift: true, ..held })?, false),
    };
    Some(KeyBadge { binding, bright, digit: shifted_digit(bindings[binding].key) })
}

/// KB-6. Whether the wait starts with this step.
fn starts_waiting(before: BadgeState, after: BadgeState) -> (starts: bool)
    ensures
        starts <==> after is Waiting && !(before is Waiting),
{
    !matches!(before, BadgeState::Waiting) && matches!(after, BadgeState::Waiting)
}

/// Takes one step of a window's key badges: from the state and what the
/// window heard, the next state and whether the delay's timer starts.
///
/// `on` says whether the badges are turned on, and `at_once` whether the
/// delay is zero, both as the settings have it now.
///
/// - KB-6: the first modifier that brings badges starts the delay, once, or
///   shows them at once; when the delay is over they show.
/// - KB-7: a key or a mouse button pressed with it hides them, or keeps them
///   from coming, until control, alt and the platform key are all let go.
/// - KB-8: they are gone with the last of these modifiers, when the window is
///   no longer the active one, and at the first event after they were turned
///   off.
/// - KB-9: the function has no precondition and never panics.
pub fn badge_step(state: BadgeState, event: BadgeEvent, on: bool, at_once: bool) -> (step:
    BadgeStep)
    ensures
        step.state == spec_badge_state(state, event, on, at_once),
        // The timer starts exactly when the wait does.
        step.start_delay <==> step.state is Waiting && !(state is Waiting),
        step.start_delay <==> on && !at_once && state is Idle && (
        event matches BadgeEvent::Modifiers(held) && (held.control || held.alt || held.platform)),
        // The same by the state that is left: when badges are on screen, when
        // the delay runs and when a press has ended them.
        step.state is Shown <==> on && match event {
            BadgeEvent::Modifiers(held) => (held.control || held.alt || held.platform) && (
            state is Shown || (state is Idle && at_once)),
            BadgeEvent::DelayOver => state is Shown || state is Waiting,
            _ => false,
        },
        step.state is Waiting <==> on && (event matches BadgeEvent::Modifiers(held) && (held.control
            || held.alt || held.platform)) && (state is Waiting || (state is Idle && !at_once)),
        step.state is Spent <==> on && !(state is Idle) && match event {
            BadgeEvent::Modifiers(held) => state is Spent && (held.control || held.alt
                || held.platform),
            BadgeEvent::KeyPressed | BadgeEvent::MousePressed => true,
            BadgeEvent::DelayOver => state is Spent,
            BadgeEvent::WindowInactive => false,
        },
{
    let next = if on {
        match event {
            BadgeEvent::Modifiers(held) if leads(held) => match state {
                BadgeState::Idle if at_once => BadgeState::Shown,
                BadgeState::Idle => BadgeState::Waiting,
                same => same,
            },
            BadgeEvent::Modifiers(_) | BadgeEvent::WindowInactive => BadgeState::Idle,
            BadgeEvent::KeyPressed | BadgeEvent::MousePressed => match state {
                BadgeState::Idle => BadgeState::Idle,
                _ => BadgeState::Spent,
            },
            BadgeEvent::DelayOver => match state {
                BadgeState::Waiting => BadgeState::Shown,
                same => same,
            },
        }
    } else {
        BadgeState::Idle
    };
    BadgeStep { state: next, start_delay: starts_waiting(state, next) }
}

/// These modifiers, in the order control, alt, shift, platform, and not the
/// function key.
pub closed spec fn spec_held(
    control: bool,
    alt: bool,
    shift: bool,
    platform: bool,
) -> HeldModifiers {
    HeldModifiers { control, alt, shift, platform, function: false }
}

/// `alt` and `key`, with shift or without it.
pub closed spec fn spec_alt(shift: bool, key: char) -> Chord {
    Chord {
        control: false,
        alt: true,
        shift,
        platform: false,
        function: false,
        key: ChordKey::Char(key),
    }
}

/// KB-1 to KB-4. An element has one badge at most.
pub proof fn lemma_kb4_one_badge(
    held: HeldModifiers,
    acts: bool,
    bindings: Seq<Chord>,
    a: Option<KeyBadge>,
    b: Option<KeyBadge>,
)
    requires
        spec_badge(held, acts, bindings, a),
        spec_badge(held, acts, bindings, b),
    ensures
        a == b,
{
}

/// KB-1. Shift alone, the function key alone and both together bring no
/// badge, whatever the bindings are.
pub proof fn lemma_kb1_shift_brings_none(shift: bool, function: bool, bindings: Seq<Chord>)
    ensures
        spec_badge(
            HeldModifiers { control: false, alt: false, shift, platform: false, function },
            true,
            bindings,
            None,
        ),
{
}

/// KB-3. Holding shift too makes a dim badge bright, the same key with the
/// same digit, and takes a bright one away or puts another key in its place.
pub proof fn lemma_kb3_shift_makes_it_bright(
    held: HeldModifiers,
    acts: bool,
    bindings: Seq<Chord>,
    without: KeyBadge,
    with: Option<KeyBadge>,
)
    requires
        !held.shift,
        spec_badge(held, acts, bindings, Some(without)),
        spec_badge(HeldModifiers { shift: true, ..held }, acts, bindings, with),
    ensures
        !without.bright ==> with == Some(KeyBadge { bright: true, ..without }),
        without.bright ==> with != Some(without) && (with matches Some(shown) ==> shown.binding
            != without.binding),
{
}

/// KB-2 to KB-5. D861's examples, in values. With `alt` held the bottom
/// dock's button shows `alt-b`; a room, whose keys on Linux are `alt-shift-1`
/// and `alt-!`, shows a dim `1`, and a bright one with shift held too; a
/// control with both kinds of key shows the one without shift; and nothing
/// shows with `ctrl` held, or on a panel without the focus.
pub proof fn lemma_kb2_examples_in_values()
    ensures
        ({
            let alt = spec_held(false, true, false, false);
            let alt_shift = spec_held(false, true, true, false);
            let ctrl = spec_held(true, false, false, false);
            let dock = seq![spec_alt(false, 'b')];
            let room = seq![spec_alt(true, '1'), spec_alt(false, '!')];
            let both = seq![spec_alt(false, 'b'), spec_alt(false, 'c'), spec_alt(true, 'd')];
            &&& spec_badge(
                alt,
                true,
                dock,
                Some(KeyBadge { binding: 0, bright: true, digit: None }),
            )
            &&& spec_badge(alt_shift, true, dock, None)
            &&& spec_badge(ctrl, true, dock, None)
            &&& spec_badge(alt, false, dock, None)
            &&& spec_badge(
                alt,
                true,
                room,
                Some(KeyBadge { binding: 1, bright: false, digit: Some('1') }),
            )
            &&& spec_badge(
                alt_shift,
                true,
                room,
                Some(KeyBadge { binding: 1, bright: true, digit: Some('1') }),
            )
            &&& spec_badge(
                alt,
                true,
                both,
                Some(KeyBadge { binding: 1, bright: true, digit: None }),
            )
            &&& spec_badge(
                alt_shift,
                true,
                both,
                Some(KeyBadge { binding: 2, bright: true, digit: None }),
            )
        }),
{
}

/// KB-5. The nine characters in values, and what stands beside them: `)`,
/// which shift and `0` type, a digit itself, and another sign that shift
/// types.
pub proof fn lemma_kb5_digits_in_values()
    ensures
        spec_shifted_digit(ChordKey::Char('!')) == Some('1'),
        spec_shifted_digit(ChordKey::Char('@')) == Some('2'),
        spec_shifted_digit(ChordKey::Char('#')) == Some('3'),
        spec_shifted_digit(ChordKey::Char('$')) == Some('4'),
        spec_shifted_digit(ChordKey::Char('%')) == Some('5'),
        spec_shifted_digit(ChordKey::Char('^')) == Some('6'),
        spec_shifted_digit(ChordKey::Char('&')) == Some('7'),
        spec_shifted_digit(ChordKey::Char('*')) == Some('8'),
        spec_shifted_digit(ChordKey::Char('(')) == Some('9'),
        spec_shifted_digit(ChordKey::Char(')')) is None,
        spec_shifted_digit(ChordKey::Char('1')) is None,
        spec_shifted_digit(ChordKey::Char('?')) is None,
        spec_shifted_digit(ChordKey::Other) is None,
{
}

/// KB-6. The start in values: `ctrl` starts the delay, `alt` beside it does
/// not start it again, the end of the delay shows the badges, letting go of
/// `ctrl` leaves those of `alt`, and letting go of that too ends them. With a
/// delay of zero `ctrl` shows them at once, and shift never starts anything.
pub proof fn lemma_kb6_a_start_in_values()
    ensures
        ({
            let none = BadgeEvent::Modifiers(spec_held(false, false, false, false));
            let shift = BadgeEvent::Modifiers(spec_held(false, false, true, false));
            let ctrl = BadgeEvent::Modifiers(spec_held(true, false, false, false));
            let ctrl_alt = BadgeEvent::Modifiers(spec_held(true, true, false, false));
            let alt = BadgeEvent::Modifiers(spec_held(false, true, false, false));
            let over = BadgeEvent::DelayOver;
            let next = |state: BadgeState, event: BadgeEvent|
                spec_badge_state(state, event, true, false);
            &&& next(BadgeState::Idle, ctrl) is Waiting
            &&& next(BadgeState::Waiting, ctrl_alt) is Waiting
            &&& next(BadgeState::Waiting, over) is Shown
            &&& next(BadgeState::Shown, alt) is Shown
            &&& next(BadgeState::Shown, none) is Idle
            &&& next(BadgeState::Shown, shift) is Idle
            &&& next(BadgeState::Idle, shift) is Idle
            &&& next(BadgeState::Idle, over) is Idle
            &&& next(BadgeState::Spent, over) is Spent
            &&& spec_badge_state(BadgeState::Idle, ctrl, true, true) is Shown
            &&& spec_badge_state(BadgeState::Idle, shift, true, true) is Idle
        }),
{
}

/// KB-7. After a key or a mouse button pressed with the modifier, no run of
/// events brings badges back in which the window stays the active one and one
/// of the three modifiers stays held.
pub proof fn lemma_kb7_a_press_ends_them(
    state: BadgeState,
    press: BadgeEvent,
    after: Seq<BadgeEvent>,
)
    requires
        !(state is Idle),
        press is KeyPressed || press is MousePressed,
        forall|i: int|
            0 <= i < after.len() ==> !(#[trigger] after[i] is WindowInactive) && (
            after[i] matches BadgeEvent::Modifiers(held) ==> held.control || held.alt
                || held.platform),
    ensures
        spec_run(spec_badge_state(state, press, true, false), after) is Spent,
    decreases after.len(),
{
    if after.len() > 0 {
        assert forall|i: int| 0 <= i < after.drop_last().len() implies !(
        #[trigger] after.drop_last()[i] is WindowInactive) && (
        after.drop_last()[i] matches BadgeEvent::Modifiers(held) ==> held.control || held.alt
            || held.platform) by {
            assert(after.drop_last()[i] == after[i]);
        }
        lemma_kb7_a_press_ends_them(state, press, after.drop_last());
        assert(after.last() == after[after.len() - 1]);
    }
}

/// KB-8. Where the badges end whatever the state is: they are turned off, the
/// window is no longer the active one, or control, alt and the platform key
/// are all let go. From there a press of a modifier begins anew.
pub proof fn lemma_kb8_where_they_end(state: BadgeState, event: BadgeEvent, at_once: bool)
    ensures
        spec_badge_state(state, event, false, at_once) is Idle,
        spec_badge_state(state, BadgeEvent::WindowInactive, true, at_once) is Idle,
        spec_badge_state(
            state,
            BadgeEvent::Modifiers(spec_held(false, false, false, false)),
            true,
            at_once,
        ) is Idle,
        spec_run(
            state,
            seq![
                BadgeEvent::KeyPressed,
                BadgeEvent::Modifiers(spec_held(false, false, false, false)),
                BadgeEvent::Modifiers(spec_held(false, true, false, false)),
                BadgeEvent::DelayOver,
            ],
        ) is Shown,
{
    reveal_with_fuel(spec_run, 6);
    let events = seq![
        BadgeEvent::KeyPressed,
        BadgeEvent::Modifiers(spec_held(false, false, false, false)),
        BadgeEvent::Modifiers(spec_held(false, true, false, false)),
        BadgeEvent::DelayOver,
    ];
    let three = events.drop_last();
    let two = three.drop_last();
    assert(events.last() is DelayOver);
    assert(three.last() == events[2]);
    assert(two.last() == events[1]);
}

} // verus!
