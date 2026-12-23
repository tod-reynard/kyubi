// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The sidebar of a room: whether a timeline panel's list, its room's members
//! or its room's threads, is drawn beside the messages, over them or not at
//! all, and what the lists' buttons and keys leave of it (D610, D611).
//!
//! Component 128 of [verification.md](../../../docs/verification.md),
//! properties RB-1 to RB-7. A panel holds an `Option<RoomSidebar>`, so it
//! never holds two lists. Whether the panel is wide enough for the messages
//! beside a sidebar is the shell's to say, from pixels: `fits`.
//!
//! A sidebar that is held and not drawn is not closed. It is drawn again as
//! soon as the panel is wide enough or the panel's keys go to it.
use vstd::prelude::*;

verus! {

/// RB-1. How a panel's sidebar is drawn: beside the messages where both fit,
/// whoever has the keys, and over them where they do not, but only while it
/// has the panel's keys.
pub closed spec fn spec_placement(held: Option<RoomSidebar>, fits: bool) -> SidebarPlace {
    match held {
        None => SidebarPlace::Hidden,
        Some(sidebar) => if fits {
            SidebarPlace::Beside
        } else if sidebar.keys {
            SidebarPlace::Over
        } else {
            SidebarPlace::Hidden
        },
    }
}

/// RB-2. Whether the list `asked` is drawn: the panel's sidebar holds it, and
/// is drawn.
pub closed spec fn spec_drawn(held: Option<RoomSidebar>, asked: SidebarList, fits: bool) -> bool {
    &&& held is Some
    &&& held->0.list == asked
    &&& !(spec_placement(held, fits) is Hidden)
}

/// RB-3. What a press on the button of `asked` leaves: nothing if that list
/// is drawn, and otherwise that list, with the keys only where it would not
/// be drawn without them.
pub closed spec fn spec_press(held: Option<RoomSidebar>, asked: SidebarList, fits: bool) -> Option<
    RoomSidebar,
> {
    if spec_drawn(held, asked, fits) {
        None
    } else {
        Some(RoomSidebar { list: asked, keys: !fits })
    }
}

/// RB-4. What the action that sends the keys to the list `asked` leaves: that
/// list, with the keys.
pub closed spec fn spec_focus(asked: SidebarList) -> RoomSidebar {
    RoomSidebar { list: asked, keys: true }
}

/// RB-5. The sidebar once the panel's keys go to it, or no longer do.
pub closed spec fn spec_give_keys(held: Option<RoomSidebar>, keys: bool) -> Option<RoomSidebar> {
    match held {
        None => None,
        Some(sidebar) => Some(RoomSidebar { list: sidebar.list, keys }),
    }
}

/// RB-7. The width a thread gets that opens in a split beside a room `room`
/// wide, where half of it each would take the room's sidebar away: what the
/// messages and the sidebar, `both` wide, leave of the room. `None` where
/// half each is right: the panel holds no sidebar, none that was drawn beside
/// the messages, one that half the room still holds, or one that would leave
/// the thread less than `least`.
pub closed spec fn spec_thread_width(
    held: Option<RoomSidebar>,
    room: int,
    both: int,
    least: int,
) -> Option<int> {
    if spec_placement(held, room >= both) is Beside && room < 2 * both && room - both >= least {
        Some(room - both)
    } else {
        None
    }
}

/// Which list a sidebar shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidebarList {
    /// The room's members.
    Members,
    /// The room's threads.
    Threads,
}

/// The sidebar a timeline panel holds, drawn or not.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct RoomSidebar {
    /// The list it shows.
    pub list: SidebarList,
    /// Whether the panel's keys go to the sidebar rather than to the
    /// messages, also while another panel has the focus.
    pub keys: bool,
}

/// How a panel's sidebar is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SidebarPlace {
    /// At the right of the messages, which make room for it.
    Beside,
    /// Over the right part of the messages.
    Over,
    /// Not at all: the panel holds none, or holds one that waits for more
    /// room or for the keys.
    Hidden,
}

/// Whether two lists are the same one.
fn same_list(a: SidebarList, b: SidebarList) -> (same: bool)
    ensures
        same == (a == b),
{
    matches!(
        (a, b),
        (SidebarList::Members, SidebarList::Members) | (SidebarList::Threads, SidebarList::Threads)
    )
}

/// RB-1. How the sidebar a panel holds is drawn. `fits` says whether the
/// panel is wide enough for the messages beside a sidebar.
pub fn placement(held: Option<RoomSidebar>, fits: bool) -> (place: SidebarPlace)
    ensures
        place == spec_placement(held, fits),
        // The same in terms of the arguments: each place exactly when.
        place is Beside <==> held is Some && fits,
        place is Over <==> held is Some && held->0.keys && !fits,
        place is Hidden <==> held is None || (!fits && !held->0.keys),
{
    match held {
        Some(_) if fits => SidebarPlace::Beside,
        Some(sidebar) if sidebar.keys => SidebarPlace::Over,
        _ => SidebarPlace::Hidden,
    }
}

/// RB-2. Whether the button of the list `asked` is drawn as on: exactly while
/// that list is drawn.
pub fn button_on(held: Option<RoomSidebar>, asked: SidebarList, fits: bool) -> (on: bool)
    ensures
        on == spec_drawn(held, asked, fits),
        // The same without the place: it is held, and has the room or the
        // keys.
        on <==> held == Some(RoomSidebar { list: asked, keys: true }) || (held == Some(
            RoomSidebar { list: asked, keys: false },
        ) && fits),
{
    match held {
        Some(sidebar) => {
            let hidden = matches!(placement(held, fits), SidebarPlace::Hidden);
            same_list(sidebar.list, asked) && !hidden
        },
        None => false,
    }
}

/// RB-3. What the panel holds after a press on the button of the list
/// `asked`, from what it held before the press.
pub fn press_button(held: Option<RoomSidebar>, asked: SidebarList, fits: bool) -> (left: Option<
    RoomSidebar,
>)
    ensures
        left == spec_press(held, asked, fits),
        // The same without what is drawn: when it hides, and what it shows.
        left is None <==> held is Some && held->0.list == asked && (fits || held->0.keys),
        left is Some ==> left->0.list == asked,
        left is Some && fits ==> !left->0.keys,
        left is Some && !fits ==> left->0.keys,
{
    if button_on(held, asked, fits) {
        None
    } else {
        Some(RoomSidebar { list: asked, keys: !fits })
    }
}

/// RB-4. What the panel holds after the action that sends the keys to the
/// list `asked`, whatever it held before.
pub fn focus_list(asked: SidebarList) -> (shown: RoomSidebar)
    ensures
        shown == spec_focus(asked),
        shown.list == asked,
        shown.keys,
{
    RoomSidebar { list: asked, keys: true }
}

/// RB-5. What the panel holds once its keys go to the sidebar (`keys`), or to
/// the messages: the same list, or none if it held none.
#[expect(
    clippy::manual_map,
    reason = "Verus follows a `match` directly; `Option::map` needs the closure's contract"
)]
pub fn give_keys(held: Option<RoomSidebar>, keys: bool) -> (left: Option<RoomSidebar>)
    ensures
        left == spec_give_keys(held, keys),
        // The same by its parts: nothing opens or closes, and the list stays.
        left is Some <==> held is Some,
        left is Some ==> left->0.list == held->0.list,
        left is Some ==> left->0.keys == keys,
{
    match held {
        Some(sidebar) => Some(RoomSidebar { list: sidebar.list, keys }),
        None => None,
    }
}

/// RB-7. How wide a thread is made that opens in a split beside a room that
/// was `room` wide, so that a sidebar that stood beside the room's messages
/// still does; `None` leaves the split at half each. `both` is the width of
/// the messages and the sidebar together, and `least` the narrowest thread
/// worth the sidebar's place.
pub fn thread_width(held: Option<RoomSidebar>, room: u32, both: u32, least: u32) -> (width: Option<
    u32,
>)
    ensures
        (width is Some) == (spec_thread_width(
            held,
            room as int,
            both as int,
            least as int,
        ) is Some),
        width is Some ==> width->0 == spec_thread_width(
            held,
            room as int,
            both as int,
            least as int,
        )->0,
        // The same without the place: when it is not half, and what the room
        // and the thread get then.
        width is Some <==> held is Some && room >= both && room < 2 * both && room - both >= least,
        width is Some ==> room - width->0 == both && width->0 >= least,
{
    if held.is_some() && room >= both {
        let rest = room - both;
        if rest < both && rest >= least {
            return Some(rest);
        }
    }
    None
}

/// RB-1. More room never takes a sidebar away; one with the keys is drawn at
/// any width; and one that is not drawn has not got the keys.
pub proof fn lemma_rb1_room_and_keys(held: Option<RoomSidebar>, fits: bool)
    ensures
        !(spec_placement(held, false) is Hidden) ==> !(spec_placement(held, true) is Hidden),
        held is Some && held->0.keys ==> !(spec_placement(held, fits) is Hidden),
        held is Some && spec_placement(held, fits) is Hidden ==> !held->0.keys,
{
}

/// RB-2. At most one list is drawn, and one is exactly while the sidebar is.
pub proof fn lemma_rb2_one_list_at_most(held: Option<RoomSidebar>, fits: bool)
    ensures
        !(spec_drawn(held, SidebarList::Members, fits) && spec_drawn(
            held,
            SidebarList::Threads,
            fits,
        )),
        spec_placement(held, fits) is Hidden <==> !spec_drawn(held, SidebarList::Members, fits)
            && !spec_drawn(held, SidebarList::Threads, fits),
{
}

/// RB-3. A press always changes what is drawn: its list is drawn after it
/// exactly when it was not before, and the other list is not drawn after it.
/// So after a second press, at the same width, its list is drawn exactly when
/// it was before the first.
pub proof fn lemma_rb3_a_press_turns_its_list(
    held: Option<RoomSidebar>,
    asked: SidebarList,
    other: SidebarList,
    fits: bool,
)
    ensures
        spec_drawn(spec_press(held, asked, fits), asked, fits) <==> !spec_drawn(held, asked, fits),
        other != asked ==> !spec_drawn(spec_press(held, asked, fits), other, fits),
        spec_drawn(spec_press(spec_press(held, asked, fits), asked, fits), asked, fits)
            <==> spec_drawn(held, asked, fits),
{
}

/// RB-4. The list the keys were sent to is drawn at any width, and a press on
/// its button hides it there: `shift-t` in the list it showed.
pub proof fn lemma_rb4_the_keys_show_their_list(asked: SidebarList, fits: bool)
    ensures
        spec_drawn(Some(spec_focus(asked)), asked, fits),
        spec_press(Some(spec_focus(asked)), asked, fits) is None,
{
}

/// RB-5. Where both fit, the keys do not change what is drawn. Where they do
/// not, a sidebar is drawn exactly from when the keys go to it until they
/// leave it.
pub proof fn lemma_rb5_the_keys_draw_where_it_is_narrow(held: Option<RoomSidebar>, keys: bool)
    ensures
        spec_placement(spec_give_keys(held, keys), true) == spec_placement(held, true),
        held is Some ==> (spec_placement(spec_give_keys(held, keys), false) is Hidden <==> !keys),
        held is None ==> spec_placement(spec_give_keys(held, keys), false) is Hidden,
{
}

/// RB-7. A room that gives its thread that width has room for its sidebar
/// beside the messages after the split, with the keys or without, where half
/// of it had not; the thread gets the smaller part. Where the split is left at
/// half each although a sidebar stood beside the messages, half the room still
/// holds it, or the thread would have got less than `least`.
pub proof fn lemma_rb7_the_split_keeps_the_sidebar(
    held: Option<RoomSidebar>,
    keys: bool,
    room: int,
    both: int,
    least: int,
)
    requires
        0 <= both,
    ensures
        ({
            let width = spec_thread_width(held, room, both, least);
            let after = spec_give_keys(held, keys);
            &&& width is Some ==> {
                &&& spec_placement(after, room - width->0 >= both) is Beside
                &&& room < 2 * both
                &&& 2 * width->0 < room
            }
            &&& width is None && spec_placement(held, room >= both) is Beside ==> {
                ||| 2 * both <= room
                ||| room - both < least
            }
        }),
{
}

/// RB-7. D613 in values, with the thread list's widths: a room of 910 that
/// shows its threads keeps the 570 they and the messages take, and the thread
/// gets 340; one of 1,200 is halved, since 600 hold both; one of 880 is
/// halved, since a thread of 310 is too narrow; and so is a room without a
/// sidebar, or one whose sidebar did not stand beside the messages.
pub proof fn lemma_rb7_widths_in_values()
    ensures
        ({
            let threads = Some(RoomSidebar { list: SidebarList::Threads, keys: true });
            &&& spec_thread_width(threads, 910, 570, 320) == Some(340int)
            &&& spec_thread_width(threads, 1200, 570, 320) == None::<int>
            &&& spec_thread_width(threads, 880, 570, 320) == None::<int>
            &&& spec_thread_width(None, 910, 570, 320) == None::<int>
            &&& spec_thread_width(threads, 560, 570, 320) == None::<int>
        }),
{
}

/// RB-1 to RB-5. D611 in values, in a panel too narrow for both. The threads'
/// button shows them over the messages, with the keys; escape leaves them
/// held and not drawn, and they stand beside the messages if the panel grows;
/// the button then shows them again, rather than closing them, and hides them
/// while they are drawn. The members take their place, with the keys too.
pub proof fn lemma_rb3_a_narrow_panel_in_values()
    ensures
        ({
            let keyed = Some(RoomSidebar { list: SidebarList::Threads, keys: true });
            let waiting = Some(RoomSidebar { list: SidebarList::Threads, keys: false });
            let members = Some(RoomSidebar { list: SidebarList::Members, keys: true });
            &&& spec_press(None, SidebarList::Threads, false) == keyed
            &&& spec_placement(keyed, false) == SidebarPlace::Over
            &&& spec_drawn(keyed, SidebarList::Threads, false)
            &&& !spec_drawn(keyed, SidebarList::Members, false)
            &&& spec_give_keys(keyed, false) == waiting
            &&& spec_placement(waiting, false) == SidebarPlace::Hidden
            &&& !spec_drawn(waiting, SidebarList::Threads, false)
            &&& spec_placement(waiting, true) == SidebarPlace::Beside
            &&& spec_press(waiting, SidebarList::Threads, false) == keyed
            &&& spec_press(keyed, SidebarList::Threads, false) == None::<RoomSidebar>
            &&& spec_press(keyed, SidebarList::Members, false) == members
            &&& spec_press(waiting, SidebarList::Members, false) == members
        }),
{
}

/// RB-1 to RB-5. D611 in values, in a panel wide enough for both. The
/// members' button shows them beside the messages, which keep the keys, and
/// hides them, with the keys or without; the threads take their place, and
/// leave the keys to the messages also where the members had them; and the
/// action that sends the keys to a list shows it with them.
pub proof fn lemma_rb3_a_wide_panel_in_values()
    ensures
        ({
            let members = Some(RoomSidebar { list: SidebarList::Members, keys: false });
            let keyed = Some(RoomSidebar { list: SidebarList::Members, keys: true });
            let threads = Some(RoomSidebar { list: SidebarList::Threads, keys: false });
            &&& spec_press(None, SidebarList::Members, true) == members
            &&& spec_placement(members, true) == SidebarPlace::Beside
            &&& spec_drawn(members, SidebarList::Members, true)
            &&& !spec_drawn(members, SidebarList::Threads, true)
            &&& Some(spec_focus(SidebarList::Members)) == keyed
            &&& spec_placement(keyed, true) == SidebarPlace::Beside
            &&& spec_press(members, SidebarList::Members, true) == None::<RoomSidebar>
            &&& spec_press(keyed, SidebarList::Members, true) == None::<RoomSidebar>
            &&& spec_press(members, SidebarList::Threads, true) == threads
            &&& spec_press(keyed, SidebarList::Threads, true) == threads
        }),
{
}

} // verus!
