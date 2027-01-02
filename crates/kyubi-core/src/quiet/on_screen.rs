// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether the user can see a message already, so that no notification has to
//! tell them of it (D508).
//!
//! Properties QT-13 and QT-14 of component 101
//! ([verification.md](../../../../docs/verification.md)). [`on_screen`] reads
//! what the window knows of its panels and of the user, and [`unless_seen`]
//! takes back what [`decide_with_quiet`](super::decide_with_quiet) would show
//! of a message that is on screen.
#[cfg(verus_only)]
use super::QuietAnswerModel;
use super::{QuietAnswer, Reason};
use vstd::prelude::*;

verus! {

/// How long after the last key, click or movement of the pointer in the window
/// the user counts as there, in milliseconds: five minutes.
pub const PRESENT_MS: u64 = 300_000;

/// QT-13. Whether the user is at the window: it is the active one, it shows
/// this profile, and it was used less than [`PRESENT_MS`] ago.
pub closed spec fn spec_there(screen: ScreenModel) -> bool {
    screen.active && screen.profile_shown && match screen.idle_ms {
        Some(ms) => ms < PRESENT_MS,
        None => false,
    }
}

/// QT-13. Whether a panel lists the messages of `place`: those of the room or
/// the thread it shows, and a room's timeline the replies in its threads too
/// where its account does not keep threads apart.
pub closed spec fn spec_lists(panel: PanelFacts, place: Place) -> bool {
    panel.place.room == place.room && (panel.place.root == place.root || panel.place.root is None
        && !panel.apart)
}

/// QT-13. Whether a panel draws a message of `place` that just came.
pub closed spec fn spec_draws(panel: PanelFacts, place: Place) -> bool {
    panel.in_front && !panel.covered && panel.at_newest && spec_lists(panel, place)
}

/// QT-13. Whether the user can see a message of `place` that just came.
pub closed spec fn spec_on_screen(place: Place, screen: ScreenModel) -> bool {
    spec_there(screen) && exists|i: int|
        0 <= i < screen.panels.len() && spec_draws(#[trigger] screen.panels[i], place)
}

/// QT-14. What becomes of an answer for a message that is on screen or not.
pub closed spec fn spec_unless_seen(
    answer: QuietAnswerModel,
    seen: bool,
    anyway: bool,
) -> QuietAnswerModel {
    if answer is Silent || anyway || !seen {
        answer
    } else {
        QuietAnswerModel::Silent(Reason::OnScreen)
    }
}

/// Where a message stands: in a room, or in one of its threads.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// The room, by the number every account of the profile has for it.
    pub room: u64,
    /// The root of the thread, by the number every account of the profile has
    /// for the event; `None` for the room itself. A message has the root of the
    /// thread it replies in, whatever its account does with threads.
    pub root: Option<u64>,
}

/// What the window knows of a panel that lists messages.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PanelFacts {
    /// The room or the thread it shows.
    pub place: Place,
    /// Whether the account it shows it through keeps threads apart from their
    /// room. Where it does not, its room's timeline has the replies too.
    pub apart: bool,
    /// Whether it is the shown tab of a group that is drawn in full.
    pub in_front: bool,
    /// Whether something lies over its messages, such as a dialog or the media
    /// viewer.
    pub covered: bool,
    /// Whether it draws its newest message: a message that comes is drawn too.
    pub at_newest: bool,
}

/// What the window knows of itself and of the user when a message comes.
pub struct ScreenFacts {
    /// Whether it is the window the user is in, of all windows of the desktop.
    pub active: bool,
    /// Whether it shows the profile of the account that received the message.
    pub profile_shown: bool,
    /// How long ago a key, a click or the pointer reached it, in milliseconds;
    /// `None` where none did yet.
    pub idle_ms: Option<u64>,
    /// Its panels that list messages.
    pub panels: Vec<PanelFacts>,
}

/// The facts of the window as the specification reads them.
pub ghost struct ScreenModel {
    /// Whether it is the window the user is in.
    pub active: bool,
    /// Whether it shows the profile.
    pub profile_shown: bool,
    /// How long ago it was used.
    pub idle_ms: Option<u64>,
    /// Its panels that list messages.
    pub panels: Seq<PanelFacts>,
}

impl View for ScreenFacts {
    type V = ScreenModel;

    open spec fn view(&self) -> ScreenModel {
        ScreenModel {
            active: self.active,
            profile_shown: self.profile_shown,
            idle_ms: self.idle_ms,
            panels: self.panels@,
        }
    }
}

/// Whether two roots are of one thread, or both of none.
fn same_root(one: Option<u64>, other: Option<u64>) -> (same: bool)
    ensures
        same == (one == other),
{
    match (one, other) {
        (Some(one), Some(other)) => one == other,
        (None, None) => true,
        _ => false,
    }
}

/// Whether a panel draws a message of `place` that just came (QT-13).
fn draws(panel: &PanelFacts, place: Place) -> (drawn: bool)
    ensures
        drawn == spec_draws(*panel, place),
{
    panel.in_front && !panel.covered && panel.at_newest && panel.place.room == place.room && (
    same_root(panel.place.root, place.root) || panel.place.root.is_none() && !panel.apart)
}

/// Whether the user can see a message of `place` that just came.
///
/// QT-13: exactly when the window is the active one and shows the profile, a
/// key, a click or the pointer reached it less than five minutes ago, and one
/// of its panels is in front with nothing over its messages, stands at its
/// newest message, and lists the messages of that place, whichever account it
/// shows them through. The function has no precondition and never panics.
pub fn on_screen(place: Place, screen: &ScreenFacts) -> (seen: bool)
    ensures
        seen == spec_on_screen(place, screen@),
        // Each fact of the window alone keeps it from being seen.
        !screen.active ==> !seen,
        !screen.profile_shown ==> !seen,
        screen.idle_ms is None ==> !seen,
        screen.idle_ms matches Some(ms) ==> (ms >= 300_000 ==> !seen),
        // Without a panel that shows it, it is not seen.
        (forall|i: int|
            0 <= i < screen.panels@.len() ==> {
                let panel = #[trigger] screen.panels@[i];
                ||| !panel.in_front || panel.covered || !panel.at_newest
                ||| panel.place.room != place.room
                ||| panel.place.root is None && place.root is Some && panel.apart
                ||| panel.place.root is Some && panel.place.root != place.root
            }) ==> !seen,
        // One panel that does is enough.
        screen.active && screen.profile_shown && (screen.idle_ms matches Some(ms) && ms < 300_000)
            && (exists|i: int|
            0 <= i < screen.panels@.len() && {
                let panel = #[trigger] screen.panels@[i];
                panel.in_front && !panel.covered && panel.at_newest && panel.place == place
            }) ==> seen,
        // So is the timeline of the room of a reply, where it has the replies.
        screen.active && screen.profile_shown && (screen.idle_ms matches Some(ms) && ms < 300_000)
            && (exists|i: int|
            0 <= i < screen.panels@.len() && {
                let panel = #[trigger] screen.panels@[i];
                panel.in_front && !panel.covered && panel.at_newest && panel.place.room
                    == place.room && panel.place.root is None && !panel.apart
            }) ==> seen,
{
    let used = match screen.idle_ms {
        Some(ms) => ms < PRESENT_MS,
        None => false,
    };
    if !screen.active || !screen.profile_shown || !used {
        return false;
    }
    let mut at: usize = 0;
    while at < screen.panels.len()
        invariant
            spec_there(screen@),
            at <= screen.panels@.len(),
            forall|i: int| 0 <= i < at ==> !spec_draws(#[trigger] screen.panels@[i], place),
        decreases screen.panels@.len() - at,
    {
        if draws(&screen.panels[at], place) {
            assert(spec_draws(screen@.panels[at as int], place));
            return true;
        }
        at += 1;
    }
    false
}

/// Takes back what would be shown of a message that is on screen. `seen` is
/// [`on_screen`]'s answer for it, and `anyway` whether the user wants to be
/// notified all the same (`notifications.messages.when_on_screen`).
///
/// QT-14: an answer that shows nothing keeps its reason. One that shows a
/// notification, new or merged, stays as it is unless the message is seen and
/// the user does not want it anyway; then nothing is shown, because it is on
/// screen. The function has no precondition and never panics.
pub fn unless_seen(answer: QuietAnswer<'_>, seen: bool, anyway: bool) -> (kept: QuietAnswer<'_>)
    ensures
        kept@ == spec_unless_seen(answer@, seen, anyway),
        // What is silent stays so, for its own reason.
        answer@ matches QuietAnswerModel::Silent(reason) ==> kept@ == QuietAnswerModel::Silent(
            reason,
        ),
        // Shown as it was, or not at all.
        !seen || anyway ==> kept@ == answer@,
        seen && !anyway ==> kept is Silent,
        seen && !anyway && !(answer is Silent) ==> kept@ == QuietAnswerModel::Silent(
            Reason::OnScreen,
        ),
{
    match answer {
        QuietAnswer::Silent(reason) => QuietAnswer::Silent(reason),
        shown => if seen && !anyway {
            QuietAnswer::Silent(Reason::OnScreen)
        } else {
            shown
        },
    }
}

/// QT-13, in values: room 7 in one panel, looked at by a user who touched the
/// window `idle` milliseconds ago.
///
/// - A message to the room is seen until five minutes have passed, and not at
///   five minutes.
/// - A reply in the thread of event 9 is seen in that thread's panel, and in
///   the room's timeline of an account that does not keep threads apart, but
///   not in that of one that does, nor in another thread.
/// - A message to the room is seen in either timeline and not in a thread.
/// - Nothing of another room is seen.
pub proof fn lemma_qt13_in_values(idle: u64)
    ensures
        ({
            let room = Place { room: 7, root: None };
            let thread = |root: u64| Place { room: 7, root: Some(root) };
            let seen = |message: Place, place: Place, apart: bool|
                spec_on_screen(
                    message,
                    ScreenModel {
                        active: true,
                        profile_shown: true,
                        idle_ms: Some(idle),
                        panels: seq![
                            PanelFacts {
                                place,
                                apart,
                                in_front: true,
                                covered: false,
                                at_newest: true,
                            },
                        ],
                    },
                );
            &&& seen(room, room, true) <==> idle <= 299_999
            &&& seen(room, room, false) <==> idle <= 299_999
            &&& seen(thread(9), thread(9), true) <==> idle <= 299_999
            &&& seen(thread(9), room, false) <==> idle <= 299_999
            &&& !seen(thread(9), room, true)
            &&& !seen(thread(9), thread(8), true)
            &&& !seen(room, thread(9), true)
            &&& !seen(Place { room: 6, root: None }, room, true)
            &&& !seen(Place { room: 6, root: Some(9) }, thread(9), true)
            &&& !seen(Place { room: 6, root: Some(9) }, room, false)
        }),
{
    let room = Place { room: 7, root: None };
    let reply = Place { room: 7, root: Some(9) };
    let on = |place: Place, apart: bool|
        ScreenModel {
            active: true,
            profile_shown: true,
            idle_ms: Some(idle),
            panels: seq![
                PanelFacts { place, apart, in_front: true, covered: false, at_newest: true },
            ],
        };
    if idle < 300_000 {
        assert(spec_draws(on(room, true).panels[0], room));
        assert(spec_draws(on(room, false).panels[0], room));
        assert(spec_draws(on(reply, true).panels[0], reply));
        assert(spec_draws(on(room, false).panels[0], reply));
    }
}

/// QT-13. A relation between two windows: panels beside the one that shows a
/// message never hide it, wherever they stand, and a message that no panel of
/// either half shows is not seen in both together.
pub proof fn lemma_qt13_other_panels_change_nothing(
    place: Place,
    screen: ScreenModel,
    left: Seq<PanelFacts>,
    right: Seq<PanelFacts>,
)
    ensures
        spec_on_screen(place, ScreenModel { panels: left + right, ..screen }) <==> spec_on_screen(
            place,
            ScreenModel { panels: left, ..screen },
        ) || spec_on_screen(place, ScreenModel { panels: right, ..screen }),
{
    let one = ScreenModel { panels: left, ..screen };
    let other = ScreenModel { panels: right, ..screen };
    let both = ScreenModel { panels: left + right, ..screen };
    if spec_on_screen(place, one) {
        let i = choose|i: int| 0 <= i < left.len() && spec_draws(#[trigger] one.panels[i], place);
        assert(both.panels[i] == left[i]);
    }
    if spec_on_screen(place, other) {
        let i = choose|i: int|
            0 <= i < right.len() && spec_draws(#[trigger] other.panels[i], place);
        assert(both.panels[left.len() + i] == right[i]);
    }
    if spec_on_screen(place, both) {
        let i = choose|i: int|
            0 <= i < both.panels.len() && spec_draws(#[trigger] both.panels[i], place);
        if i < left.len() {
            assert(one.panels[i] == both.panels[i]);
        } else {
            assert(other.panels[i - left.len()] == both.panels[i]);
        }
    }
}

} // verus!
