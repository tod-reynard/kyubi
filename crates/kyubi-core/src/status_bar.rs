// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The status bar at the window's foot (D420): how long a message stays in
//! it, whether it is drawn, how an account's state counts, whether the
//! accounts' routes are said, which accounts are drawn, and what a press on a
//! button that shows a view does (D436).
//!
//! Component 109 of [verification.md](../../../docs/verification.md),
//! properties BA-1 to BA-11
//! ([ui-and-keyboard.md](../../../docs/ui-and-keyboard.md#the-status-bar)).
//!
//! No text and no identifier enters here: a message is its kind and its
//! length, and an account is its place in the shell's list. Time is not read
//! either: the shell counts a message's time while the window is active.
use crate::account_state::AccountState;
use crate::action_answer::TextKind;
use crate::egress::NetworkPolicy;
use crate::layout::{Region, Visibility};
use vstd::prelude::*;

verus! {

/// BA-6. How many accounts the bar draws at most.
pub const MAX_DRAWN: usize = 6;

/// BA-1 and BA-2. How long a message stays, in milliseconds: for ever when it
/// says a failure or messages are kept, and otherwise 60 ms for each
/// character, but at least 6 s and at most 20 s.
pub closed spec fn spec_message_time(kind: TextKind, chars: u32, keep: bool) -> Option<u32> {
    if keep || kind is Failed {
        None
    } else if chars * 60 < 6_000 {
        Some(6_000)
    } else if chars * 60 > 20_000 {
        Some(20_000)
    } else {
        Some((chars * 60) as u32)
    }
}

/// BA-4. How an account's state counts: fine when it syncs, waiting when it
/// is on its way there or paused by the user, and trouble otherwise.
pub closed spec fn spec_state_tone(state: AccountState) -> Tone {
    match state {
        AccountState::Syncing => Tone::Fine,
        AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Paused => Tone::Waiting,
        AccountState::Offline
        | AccountState::Error
        | AccountState::Locked
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut
        | AccountState::Stopped => Tone::Trouble,
    }
}

/// BA-5. Whether the routes of accounts with these policies are said: not
/// all of them go directly.
pub closed spec fn spec_routes_said(routes: Seq<NetworkPolicy>) -> bool {
    !(forall|i: int| 0 <= i < routes.len() ==> (#[trigger] routes[i]) == NetworkPolicy::Direct)
}

/// BA-8. How many of the first `upto` accounts have a state of this tone.
pub closed spec fn spec_count(states: Seq<AccountState>, tone: Tone, upto: int) -> nat
    decreases upto,
{
    if upto <= 0 {
        0
    } else if spec_state_tone(states[upto - 1]) == tone {
        spec_count(states, tone, upto - 1) + 1
    } else {
        spec_count(states, tone, upto - 1)
    }
}

/// BA-8. How many accounts are drawn before the one at `at` is: every one
/// whose state is worse, and those before it whose state is as bad.
pub closed spec fn spec_ahead(states: Seq<AccountState>, at: int) -> nat {
    let all = states.len() as int;
    match spec_state_tone(states[at]) {
        Tone::Trouble => spec_count(states, Tone::Trouble, at),
        Tone::Waiting => spec_count(states, Tone::Trouble, all) + spec_count(
            states,
            Tone::Waiting,
            at,
        ),
        Tone::Fine => spec_count(states, Tone::Trouble, all) + spec_count(
            states,
            Tone::Waiting,
            all,
        ) + spec_count(states, Tone::Fine, at),
    }
}

/// BA-7 and BA-8. The places of the accounts drawn among the first `upto`, in
/// the order of the list: of each account that has fewer than [`MAX_DRAWN`]
/// ahead of it.
pub closed spec fn spec_places(states: Seq<AccountState>, upto: int) -> Seq<usize>
    decreases upto,
{
    if upto <= 0 {
        Seq::empty()
    } else if spec_ahead(states, upto - 1) < MAX_DRAWN {
        spec_places(states, upto - 1).push((upto - 1) as usize)
    } else {
        spec_places(states, upto - 1)
    }
}

/// BA-10 and BA-11. What a press on a view's button does: a view that is on
/// screen in a dock is put away with it, by the keyboard's leaving where the
/// dock hides itself then, and any other is opened.
pub closed spec fn spec_view_press(place: Option<ViewPlace>) -> ViewPress {
    match place {
        Some(at) if at.on_screen && at.region != Region::Centre => match at.visibility {
            Visibility::Hidden => ViewPress::Open,
            Visibility::Shown if !at.overlay => ViewPress::Hide(at.region),
            Visibility::Shown | Visibility::AutoHide => ViewPress::Leave,
        },
        _ => ViewPress::Open,
    }
}

/// How many of `count` accounts of one tone are drawn, when `ahead` accounts
/// of worse tones are drawn before them.
spec fn spec_drawn_of(ahead: nat, count: nat) -> int {
    if ahead >= MAX_DRAWN {
        0
    } else if ahead + count <= MAX_DRAWN {
        count as int
    } else {
        MAX_DRAWN - ahead
    }
}

/// BA-8. What the account left out at `out` and the one drawn at `place` have
/// to do with each other, in the terms of `drawn_accounts`' last clauses.
spec fn spec_drawn_first(left: AccountState, drawn: AccountState, out: int, place: int) -> bool {
    &&& !(left is Syncing) ==> !(drawn is Syncing)
    &&& spec_state_tone(left) is Trouble ==> spec_state_tone(drawn) is Trouble
    &&& spec_state_tone(left) == spec_state_tone(drawn) ==> place < out
}

/// How an account's state counts in the bar. A tone says how the state's
/// words are drawn and which accounts are drawn first; it is not the word.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// The account syncs: nothing is said of its state.
    Fine,
    /// The account does not sync, and nothing is wrong: its words are muted.
    Waiting,
    /// The account does not sync and something is wrong: its words are in
    /// the warning colour.
    Trouble,
}

/// Which accounts the bar draws.
#[derive(Clone, PartialEq, Eq)]
pub struct DrawnAccounts {
    /// The places of the accounts drawn, in the list the shell gave, in the
    /// order they are drawn.
    pub places: Vec<usize>,
    /// How many accounts are not drawn. The count that stands for them is
    /// left out when it is 0.
    pub more: usize,
}

/// Where the panel of a view is, and how it is drawn there: what the layout
/// answers of it at the window's size.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ViewPlace {
    /// The region its tab group is in.
    pub region: Region,
    /// The visibility of that dock. It has no meaning in the centre.
    pub visibility: Visibility,
    /// Whether it is its tab group's active tab and that group is drawn in
    /// full: not in a dock that is not drawn, not behind a zoomed group, and
    /// not as a strip.
    pub on_screen: bool,
    /// Whether that dock is drawn over the edge of the centre, as
    /// `DockExtent::overlay` says: it hides itself, or the window is too small
    /// for it, and it goes when the keyboard leaves it. False in the centre.
    pub overlay: bool,
}

/// What a press on a view's button does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ViewPress {
    /// The view is brought to the front where it is, or opened, and gets the
    /// keyboard.
    Open,
    /// This dock is hidden. It is never the centre.
    Hide(Region),
    /// The keyboard goes back to the centre, and the dock, which keeps its
    /// visibility, is no longer drawn.
    Leave,
}

/// Decides how long a message stays in the bar, in milliseconds, or `None`
/// when no time takes it away. `kind` is what the message says of the action
/// behind it, `chars` how many characters it has, and `keep` the setting
/// `appearance.status_bar.keep_messages`.
///
/// - BA-1: there is no limit exactly for a failure and with `keep`.
/// - BA-2: otherwise the time is 60 ms for each character, at least 6 s and
///   at most 20 s.
/// - BA-9: the function has no precondition and never panics, for any length.
pub fn message_time(kind: TextKind, chars: u32, keep: bool) -> (time: Option<u32>)
    ensures
        time == spec_message_time(kind, chars, keep),
        // BA-1. A failure stays, a message that is kept stays, and nothing
        // else does: a refusal leaves as a result does.
        kind is Failed ==> time is None,
        keep ==> time is None,
        (kind is Said || kind is Refused) && !keep ==> time is Some,
        // BA-2. Six seconds up to a hundred characters, twenty from 334 on,
        // and 60 ms for each character between them.
        time is Some && chars <= 100 ==> time == Some(6_000u32),
        time is Some && 100 <= chars <= 333 ==> time->0 == 60 * chars,
        time is Some && chars >= 334 ==> time == Some(20_000u32),
{
    if keep || matches!(kind, TextKind::Failed) {
        None
    } else if chars <= 100 {
        Some(6_000)
    } else if chars >= 334 {
        Some(20_000)
    } else {
        Some(chars * 60)
    }
}

/// Decides whether the bar is drawn. `shown` is the setting
/// `appearance.status_bar.shown`, and `message` says whether the bar has a
/// message.
///
/// - BA-3: it is drawn when it is shown, and also when it is hidden while it
///   has a message.
/// - BA-9: the function has no precondition and never panics.
pub fn bar_drawn(shown: bool, message: bool) -> (drawn: bool)
    ensures
        drawn == (shown || message),
        // BA-3. The four cases.
        shown && message ==> drawn,
        shown && !message ==> drawn,
        !shown && message ==> drawn,
        !shown && !message ==> !drawn,
{
    shown || message
}

/// Says how an account's state counts in the bar.
///
/// - BA-4: an account that syncs is fine; one that connects, waits for Tor
///   or is paused is waiting; and every other one is in trouble.
/// - BA-9: the function has no precondition and never panics.
pub fn state_tone(state: AccountState) -> (tone: Tone)
    ensures
        tone == spec_state_tone(state),
        // BA-4. Each tone, by the states that have it.
        tone is Fine <==> state is Syncing,
        tone is Waiting <==> state is Starting || state is WaitingForTor || state is Paused,
        tone is Trouble <==> state is Offline || state is Error || state is Locked
            || state is Unsupported || state is SoftLoggedOut || state is SignedOut
            || state is Stopped,
{
    match state {
        AccountState::Syncing => Tone::Fine,
        AccountState::Starting
        | AccountState::WaitingForTor
        | AccountState::Paused => Tone::Waiting,
        AccountState::Offline
        | AccountState::Error
        | AccountState::Locked
        | AccountState::Unsupported
        | AccountState::SoftLoggedOut
        | AccountState::SignedOut
        | AccountState::Stopped => Tone::Trouble,
    }
}

/// Decides whether the bar says how accounts reach their homeservers, for all
/// of them or for none. `routes` holds the network policy of every signed-in
/// account, of those too that are not drawn.
///
/// - BA-5: it is said exactly when some account goes another way than
///   directly.
/// - BA-9: the function has no precondition and never panics.
pub fn routes_said(routes: &[NetworkPolicy]) -> (said: bool)
    ensures
        said == spec_routes_said(routes@),
        // BA-5. One account that does not go directly is enough, and
        // nothing else is.
        said <==> exists|i: int|
            0 <= i < routes@.len() && ((#[trigger] routes@[i]) is Tor || routes@[i] is TorExternal
                || routes@[i] is Proxy),
{
    let mut at = 0;
    while at < routes.len()
        invariant
            forall|i: int| 0 <= i < at ==> (#[trigger] routes@[i]) is Direct,
        decreases routes.len() - at,
    {
        if !matches!(routes[at], NetworkPolicy::Direct) {
            return true;
        }
        at += 1;
    }
    false
}

/// Decides which accounts the bar draws. `states` holds the state of every
/// account, in the order in which accounts are drawn.
///
/// - BA-6: all of up to [`MAX_DRAWN`] accounts are drawn, and of more exactly
///   that many; `more` counts the others.
/// - BA-7: the accounts drawn stand in the order of the list, each once.
/// - BA-8: an account in trouble is drawn before one that waits, one that
///   waits before one that syncs, and of two that count alike the earlier.
///   So an account that does not sync is left out only when all those drawn
///   do not sync either.
/// - BA-9: the function has no precondition and never panics.
pub fn drawn_accounts(states: &[AccountState]) -> (drawn: DrawnAccounts)
    ensures
        drawn.places@ == spec_places(states@, states@.len() as int),
        // BA-6. How many are drawn, and how many are not.
        states@.len() <= 6 ==> drawn.places@.len() == states@.len(),
        states@.len() > 6 ==> drawn.places@.len() == 6,
        drawn.places@.len() + drawn.more == states@.len(),
        // BA-7. Places in the list, rising.
        forall|k: int|
            0 <= k < drawn.places@.len() ==> (#[trigger] drawn.places@[k]) < states@.len(),
        forall|j: int, k: int|
            0 <= j < k < drawn.places@.len() ==> (#[trigger] drawn.places@[j]) < (
            #[trigger] drawn.places@[k]),
        // BA-8. When one that does not sync is left out, none drawn syncs.
        forall|i: int, k: int|
            0 <= i < states@.len() && 0 <= k < drawn.places@.len() && !drawn.places@.contains(
                i as usize,
            ) && !((#[trigger] states@[i]) is Syncing) ==> !(states@[(
            #[trigger] drawn.places@[k]) as int] is Syncing),
        // BA-8. When one in trouble is left out, all drawn are in trouble.
        forall|i: int, k: int|
            0 <= i < states@.len() && 0 <= k < drawn.places@.len() && !drawn.places@.contains(
                i as usize,
            ) && spec_state_tone(#[trigger] states@[i]) is Trouble ==> spec_state_tone(
                states@[(#[trigger] drawn.places@[k]) as int],
            ) is Trouble,
        // BA-8. One left out comes after every one drawn that counts alike.
        forall|i: int, k: int|
            0 <= i < states@.len() && 0 <= k < drawn.places@.len() && !drawn.places@.contains(
                i as usize,
            ) && spec_state_tone(#[trigger] states@[i]) == spec_state_tone(
                states@[(#[trigger] drawn.places@[k]) as int],
            ) ==> drawn.places@[k] < i,
{
    let mut trouble = 0usize;
    let mut waiting = 0usize;
    let mut at = 0;
    while at < states.len()
        invariant
            at <= states.len(),
            trouble <= at,
            waiting <= at,
            trouble == spec_count(states@, Tone::Trouble, at as int),
            waiting == spec_count(states@, Tone::Waiting, at as int),
        decreases states.len() - at,
    {
        match state_tone(states[at]) {
            Tone::Trouble => trouble += 1,
            Tone::Waiting => waiting += 1,
            Tone::Fine => {},
        }
        at += 1;
    }
    proof {
        lemma_counts_make_all(states@, at as int);
    }
    // How many accounts are drawn before the next one of each tone.
    let mut before_trouble = 0usize;
    let mut before_waiting = trouble;
    let mut before_fine = trouble + waiting;
    let mut places: Vec<usize> = Vec::new();
    let mut at = 0;
    while at < states.len()
        invariant
            at <= states.len(),
            before_trouble == spec_count(states@, Tone::Trouble, at as int),
            before_waiting == trouble + spec_count(states@, Tone::Waiting, at as int),
            before_fine == trouble + waiting + spec_count(states@, Tone::Fine, at as int),
            trouble == spec_count(states@, Tone::Trouble, states@.len() as int),
            waiting == spec_count(states@, Tone::Waiting, states@.len() as int),
            places@ == spec_places(states@, at as int),
        decreases states.len() - at,
    {
        proof {
            lemma_ahead_in_list(states@, at as int);
        }
        let before = match state_tone(states[at]) {
            Tone::Trouble => {
                before_trouble += 1;
                before_trouble - 1
            },
            Tone::Waiting => {
                before_waiting += 1;
                before_waiting - 1
            },
            Tone::Fine => {
                before_fine += 1;
                before_fine - 1
            },
        };
        if before < MAX_DRAWN {
            places.push(at);
        }
        at += 1;
    }
    proof {
        lemma_places_count(states@, at as int);
        lemma_places_members(states@, at as int);
        assert forall|i: int, k: int|
            0 <= i < states@.len() && 0 <= k < places@.len() && !places@.contains(
                i as usize,
            ) implies spec_drawn_first(
            #[trigger] states@[i],
            states@[(#[trigger] places@[k]) as int],
            i,
            places@[k] as int,
        ) by {
            lemma_drawn_first(states@, i, places@[k] as int);
        }
    }
    let more = states.len() - places.len();
    DrawnAccounts { places, more }
}

/// Decides what a press on the button of a view does. `place` is where the
/// view's panel is, or `None` when no panel shows the view.
///
/// - BA-10: a view that is on screen in a dock is put away. The dock is hidden
///   when it is shown beside the centre, and the keyboard leaves it when it
///   hides itself or is drawn as one that does.
/// - BA-11: otherwise the view is opened, or gone to where it is.
/// - BA-9: the function has no precondition and never panics.
pub fn view_press(place: Option<ViewPlace>) -> (press: ViewPress)
    ensures
        press == spec_view_press(place),
        // BA-10. Each dock is hidden from one place only, a view on screen in
        // that dock, and the centre never is.
        press == ViewPress::Hide(Region::Left) <==> place == Some(
            ViewPlace {
                region: Region::Left,
                visibility: Visibility::Shown,
                on_screen: true,
                overlay: false,
            },
        ),
        press == ViewPress::Hide(Region::Right) <==> place == Some(
            ViewPlace {
                region: Region::Right,
                visibility: Visibility::Shown,
                on_screen: true,
                overlay: false,
            },
        ),
        press == ViewPress::Hide(Region::Bottom) <==> place == Some(
            ViewPlace {
                region: Region::Bottom,
                visibility: Visibility::Shown,
                on_screen: true,
                overlay: false,
            },
        ),
        press != ViewPress::Hide(Region::Centre),
        // BA-10. The keyboard leaves a dock that hides itself, and one that is
        // shown but does not fit the window.
        press is Leave <==> place is Some && place->0.on_screen && (place->0.region is Left
            || place->0.region is Right || place->0.region is Bottom) && (
        place->0.visibility is AutoHide || (place->0.visibility is Shown && place->0.overlay)),
        // BA-11. No panel, a panel not on screen, one in the centre, and one
        // in a hidden dock.
        place is None ==> press is Open,
        place is Some && !place->0.on_screen ==> press is Open,
        place is Some && place->0.region is Centre ==> press is Open,
        place is Some && place->0.visibility is Hidden ==> press is Open,
{
    let Some(at) = place else {
        return ViewPress::Open;
    };
    if !at.on_screen || matches!(at.region, Region::Centre) {
        return ViewPress::Open;
    }
    match at.visibility {
        Visibility::Hidden => ViewPress::Open,
        Visibility::Shown if !at.overlay => ViewPress::Hide(at.region),
        Visibility::Shown | Visibility::AutoHide => ViewPress::Leave,
    }
}

/// Every account has one of the three tones.
proof fn lemma_counts_make_all(states: Seq<AccountState>, upto: int)
    requires
        0 <= upto,
    ensures
        spec_count(states, Tone::Trouble, upto) + spec_count(states, Tone::Waiting, upto)
            + spec_count(states, Tone::Fine, upto) == upto,
    decreases upto,
{
    if upto > 0 {
        lemma_counts_make_all(states, upto - 1);
    }
}

/// A longer stretch of the list holds no fewer accounts of a tone.
proof fn lemma_count_grows(states: Seq<AccountState>, tone: Tone, from: int, to: int)
    requires
        from <= to,
    ensures
        spec_count(states, tone, from) <= spec_count(states, tone, to),
    decreases to - from,
{
    if from < to {
        lemma_count_grows(states, tone, from, to - 1);
    }
}

/// Fewer accounts are ahead of one than the list holds.
proof fn lemma_ahead_in_list(states: Seq<AccountState>, at: int)
    requires
        0 <= at < states.len(),
    ensures
        spec_ahead(states, at) < states.len(),
{
    let all = states.len() as int;
    lemma_counts_make_all(states, all);
    lemma_count_grows(states, spec_state_tone(states[at]), at + 1, all);
}

/// BA-6. How many of the first `upto` accounts are drawn, tone by tone.
proof fn lemma_places_count(states: Seq<AccountState>, upto: int)
    requires
        0 <= upto <= states.len(),
    ensures
        ({
            let trouble = spec_count(states, Tone::Trouble, states.len() as int);
            let waiting = spec_count(states, Tone::Waiting, states.len() as int);
            spec_places(states, upto).len() == spec_drawn_of(
                0,
                spec_count(states, Tone::Trouble, upto),
            ) + spec_drawn_of(trouble, spec_count(states, Tone::Waiting, upto)) + spec_drawn_of(
                trouble + waiting,
                spec_count(states, Tone::Fine, upto),
            )
        }),
    decreases upto,
{
    if upto > 0 {
        lemma_places_count(states, upto - 1);
    }
}

/// BA-7 and BA-8. The places drawn rise, and hold exactly the accounts with
/// fewer than [`MAX_DRAWN`] ahead of them.
proof fn lemma_places_members(states: Seq<AccountState>, upto: int)
    requires
        0 <= upto <= states.len() <= usize::MAX,
    ensures
        forall|k: int|
            0 <= k < spec_places(states, upto).len() ==> (#[trigger] spec_places(states, upto)[k])
                < upto && spec_ahead(states, spec_places(states, upto)[k] as int) < MAX_DRAWN,
        forall|j: int, k: int|
            0 <= j < k < spec_places(states, upto).len() ==> (#[trigger] spec_places(
                states,
                upto,
            )[j]) < (#[trigger] spec_places(states, upto)[k]),
        forall|i: int|
            0 <= i < upto && (#[trigger] spec_ahead(states, i)) < MAX_DRAWN ==> spec_places(
                states,
                upto,
            ).contains(i as usize),
    decreases upto,
{
    broadcast use vstd::seq_lib::lemma_seq_contains_after_push;

    if upto > 0 {
        lemma_places_members(states, upto - 1);
        let earlier = spec_places(states, upto - 1);
        assert(forall|k: int|
            0 <= k < earlier.len() ==> (#[trigger] spec_places(states, upto)[k]) == earlier[k]);
    }
}

/// BA-8. An account with too many ahead of it, beside one that is drawn.
proof fn lemma_drawn_first(states: Seq<AccountState>, out: int, place: int)
    requires
        0 <= out < states.len(),
        0 <= place < states.len(),
        spec_ahead(states, place) < MAX_DRAWN <= spec_ahead(states, out),
    ensures
        spec_drawn_first(states[out], states[place], out, place),
{
    let all = states.len() as int;
    let tone = spec_state_tone(states[out]);
    lemma_count_grows(states, tone, out, all);
    if out <= place {
        lemma_count_grows(states, tone, out, place);
    }
}

/// BA-1 and BA-2, in values: an empty message, both ends of the two limits, a
/// message between them, the last length below the upper limit and the first
/// at it, and the longest there is; a refusal as a result; and a failure and
/// what is kept.
pub proof fn lemma_ba2_times_in_values()
    ensures
        spec_message_time(TextKind::Said, 0, false) == Some(6_000u32),
        spec_message_time(TextKind::Said, 100, false) == Some(6_000u32),
        spec_message_time(TextKind::Said, 101, false) == Some(6_060u32),
        spec_message_time(TextKind::Said, 200, false) == Some(12_000u32),
        spec_message_time(TextKind::Said, 333, false) == Some(19_980u32),
        spec_message_time(TextKind::Said, 334, false) == Some(20_000u32),
        spec_message_time(TextKind::Said, u32::MAX, false) == Some(20_000u32),
        spec_message_time(TextKind::Refused, 20, false) == Some(6_000u32),
        spec_message_time(TextKind::Refused, 200, false) == Some(12_000u32),
        spec_message_time(TextKind::Failed, 20, false) == None::<u32>,
        spec_message_time(TextKind::Said, 20, true) == None::<u32>,
        spec_message_time(TextKind::Refused, 400, true) == None::<u32>,
        spec_message_time(TextKind::Failed, 20, true) == None::<u32>,
{
}

/// BA-5, in values: D420's three direct accounts and one on Tor beside
/// others; an account alone; no account; and each way that is not direct.
pub proof fn lemma_ba5_routes_in_values()
    ensures
        !spec_routes_said(
            seq![NetworkPolicy::Direct, NetworkPolicy::Direct, NetworkPolicy::Direct],
        ),
        spec_routes_said(seq![NetworkPolicy::Direct, NetworkPolicy::Direct, NetworkPolicy::Tor]),
        spec_routes_said(seq![NetworkPolicy::Tor, NetworkPolicy::Direct]),
        spec_routes_said(seq![NetworkPolicy::Direct, NetworkPolicy::TorExternal]),
        spec_routes_said(seq![NetworkPolicy::Direct, NetworkPolicy::Proxy]),
        spec_routes_said(seq![NetworkPolicy::Tor, NetworkPolicy::Tor]),
        spec_routes_said(seq![NetworkPolicy::Proxy]),
        !spec_routes_said(seq![NetworkPolicy::Direct]),
        !spec_routes_said(Seq::<NetworkPolicy>::empty()),
{
    assert(seq![NetworkPolicy::Proxy][0] is Proxy);
}

/// BA-6 to BA-8, in values, of eight accounts: all sync; the last one is
/// offline; one is paused and a later one signed out; five are in trouble
/// among three that wait; and all are offline. And of two, of which the
/// second is in trouble.
pub proof fn lemma_ba8_drawn_in_values()
    ensures
        ({
            let ok = AccountState::Syncing;
            let states = seq![ok, ok, ok, ok, ok, ok, ok, ok];
            spec_places(states, 8) == seq![0usize, 1, 2, 3, 4, 5]
        }),
        ({
            let ok = AccountState::Syncing;
            let states = seq![ok, ok, ok, ok, ok, ok, ok, AccountState::Offline];
            spec_places(states, 8) == seq![0usize, 1, 2, 3, 4, 7]
        }),
        ({
            let ok = AccountState::Syncing;
            let paused = AccountState::Paused;
            let states = seq![ok, ok, ok, ok, ok, ok, paused, AccountState::SignedOut];
            spec_places(states, 8) == seq![0usize, 1, 2, 3, 6, 7]
        }),
        ({
            let bad = AccountState::Offline;
            let tor = AccountState::WaitingForTor;
            let states = seq![tor, bad, tor, bad, bad, tor, bad, AccountState::Locked];
            spec_places(states, 8) == seq![0usize, 1, 3, 4, 6, 7]
        }),
        ({
            let bad = AccountState::Offline;
            let states = seq![bad, bad, bad, bad, bad, bad, bad, bad];
            spec_places(states, 8) == seq![0usize, 1, 2, 3, 4, 5]
        }),
        ({
            let states = seq![AccountState::Syncing, AccountState::Error];
            spec_places(states, 2) == seq![0usize, 1]
        }),
{
    assert(spec_places(
        seq![
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
        ],
        8,
    ) == seq![0usize, 1, 2, 3, 4, 5]) by (compute);
    assert(spec_places(
        seq![
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Offline,
        ],
        8,
    ) == seq![0usize, 1, 2, 3, 4, 7]) by (compute);
    assert(spec_places(
        seq![
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Syncing,
            AccountState::Paused,
            AccountState::SignedOut,
        ],
        8,
    ) == seq![0usize, 1, 2, 3, 6, 7]) by (compute);
    assert(spec_places(
        seq![
            AccountState::WaitingForTor,
            AccountState::Offline,
            AccountState::WaitingForTor,
            AccountState::Offline,
            AccountState::Offline,
            AccountState::WaitingForTor,
            AccountState::Offline,
            AccountState::Locked,
        ],
        8,
    ) == seq![0usize, 1, 3, 4, 6, 7]) by (compute);
    assert(spec_places(
        seq![
            AccountState::Offline,
            AccountState::Offline,
            AccountState::Offline,
            AccountState::Offline,
            AccountState::Offline,
            AccountState::Offline,
            AccountState::Offline,
            AccountState::Offline,
        ],
        8,
    ) == seq![0usize, 1, 2, 3, 4, 5]) by (compute);
    assert(spec_places(seq![AccountState::Syncing, AccountState::Error], 2) == seq![0usize, 1])
        by (compute);
}

} // verus!
