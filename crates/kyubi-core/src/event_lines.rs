// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What a change of the room names (D1406 to D1408): when its names have their
//! colours, what became of a link between a space and a room, and what a press on a
//! name opens.
//!
//! Component 236 of [verification.md](../../../docs/verification.md),
//! properties EL-1 to EL-10.
//!
//! - [`coloured`]: whether the names of a line have their identity colours;
//! - [`link_deed`]: what a change of a link between a space and a room did;
//! - [`opens`]: what a press on a person, a message, a room or a space opens.
//!
//! How a change is drawn, folded and compared is [`changes`](crate::changes)'.
//! Nothing here keeps state, and no identifier comes in.
use vstd::prelude::*;

verus! {

// ---------------------------------------------------------------------------
// EL-1: colours
// ---------------------------------------------------------------------------
/// When the names in a change have their identity colours
/// (`timeline.change_colours`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Colours {
    /// `always`.
    Always,
    /// `at_hand`: while the pointer or the selection is on the line.
    AtHand,
    /// `never`.
    Never,
}

/// EL-1. Whether the names of a line have their colours: always or never as the
/// setting says, and at hand while the pointer or the shown selection is on it.
pub closed spec fn spec_coloured(setting: Colours, pointed: bool, chosen: bool) -> bool {
    match setting {
        Colours::Always => true,
        Colours::AtHand => pointed || chosen,
        Colours::Never => false,
    }
}

/// Says whether the names in a line of a change have their identity colours.
/// `pointed`: the pointer is on the line. `chosen`: the selection rests on it and is
/// shown. Each element has its own switch for identity colours (D116), which the shell
/// asks as for every other name: one that is off has none whatever this says.
///
/// - EL-1: `always` and `never` hold whatever is on the line; `at_hand` while the
///   pointer or the selection is, one as good as the other.
/// - EL-10: no precondition, and it never panics.
pub fn coloured(setting: Colours, pointed: bool, chosen: bool) -> (coloured: bool)
    ensures
        coloured == spec_coloured(setting, pointed, chosen),
        // EL-1, a second time, by what is on the line.
        pointed ==> (coloured <==> setting != Colours::Never),
        chosen ==> (coloured <==> setting != Colours::Never),
        !pointed && !chosen ==> (coloured <==> setting == Colours::Always),
{
    match setting {
        Colours::Always => true,
        Colours::AtHand => pointed || chosen,
        Colours::Never => false,
    }
}

/// EL-1. The selection of the keys counts as the pointer does (D200), and a line that
/// has its colours does not lose them when the other comes to it too.
pub proof fn lemma_el1_keys_count_as_the_pointer(setting: Colours, pointed: bool, chosen: bool)
    ensures
        spec_coloured(setting, true, false) == spec_coloured(setting, false, true),
        spec_coloured(setting, pointed, chosen) ==> spec_coloured(setting, true, chosen)
            && spec_coloured(setting, pointed, true),
{
}

// ---------------------------------------------------------------------------
// EL-2 to EL-5: a link between a space and a room
// ---------------------------------------------------------------------------
/// What an `m.space.child` or `m.space.parent` content says of the link.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SpaceLink {
    /// Whether it is a link at all: it names a server to join through.
    pub linked: bool,
    /// Whether the space recommends the room (`suggested` of an `m.space.child`;
    /// `false` for an `m.space.parent`).
    pub suggested: bool,
    /// Whether the space is the room's main one (`canonical` of an `m.space.parent`;
    /// `false` for an `m.space.child`).
    pub main: bool,
    /// A number for its place in the order: equal exactly for equal `order` texts, with
    /// one for none that no text has. Only equality counts.
    pub order: u64,
}

/// What a change of a link between a space and a room did.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum LinkDeed {
    /// The link was put there.
    Added,
    /// The link was taken away.
    Removed,
    /// The space recommends the room now.
    Suggested,
    /// The space recommends the room no more.
    NotSuggested,
    /// The space is the room's main one now.
    MadeMain,
    /// The space is the room's main one no more.
    NotMain,
    /// The room has another place in the space's order.
    Moved,
    /// The link stays, and nothing of it that has a word of its own is another: its
    /// servers, or nothing at all.
    Changed,
    /// There was no link and there is none.
    StillNone,
}

/// EL-2 to EL-5. What became of the link: whether one came or went, and where one
/// stays the first thing that differs.
pub closed spec fn spec_link_deed(before: Option<SpaceLink>, after: SpaceLink) -> LinkDeed {
    let was = before is Some && before->0.linked;
    let known_none = before is Some && !before->0.linked;
    if !after.linked {
        if known_none {
            LinkDeed::StillNone
        } else {
            LinkDeed::Removed
        }
    } else if !was {
        LinkDeed::Added
    } else if before->0.suggested != after.suggested {
        if after.suggested {
            LinkDeed::Suggested
        } else {
            LinkDeed::NotSuggested
        }
    } else if before->0.main != after.main {
        if after.main {
            LinkDeed::MadeMain
        } else {
            LinkDeed::NotMain
        }
    } else if before->0.order != after.order {
        LinkDeed::Moved
    } else {
        LinkDeed::Changed
    }
}

/// Says what a change of a link between a space and a room did. `before` is `None`
/// where the homeserver did not send what was there, which it also does not where there
/// was nothing.
///
/// - EL-2: where no link stands now, one was removed, or there was none before either.
/// - EL-3: a link was added exactly where one stands now and none is known to have
///   stood before. So one that is sent again is not told as added, unless the
///   homeserver left out what it was.
/// - EL-4: of a link that stood and stands, the first of these that differs is told:
///   recommended, the main one, its place in the order. Where none does, it changed.
/// - EL-5: where it is not known what was there, nothing is said of that.
/// - EL-10: no precondition, and it never panics.
pub fn link_deed(before: Option<SpaceLink>, after: SpaceLink) -> (deed: LinkDeed)
    ensures
        deed == spec_link_deed(before, after),
        // EL-2, EL-3, a second time, by the answer.
        deed is StillNone <==> !after.linked && (before matches Some(b) && !b.linked),
        deed is Removed <==> !after.linked && (before matches Some(b) ==> b.linked),
        deed is Added <==> after.linked && (before matches Some(b) ==> !b.linked),
        // EL-4, a second time: what each answer says is so, and was not.
        deed is Suggested ==> after.suggested && (before matches Some(b) && !b.suggested),
        deed is NotSuggested ==> !after.suggested && (before matches Some(b) && b.suggested),
        deed is MadeMain ==> after.main && (before matches Some(b) && !b.main && b.suggested
            == after.suggested),
        deed is NotMain ==> !after.main && (before matches Some(b) && b.main && b.suggested
            == after.suggested),
        deed is Moved ==> (before matches Some(b) && b.order != after.order && b.suggested
            == after.suggested && b.main == after.main),
        deed is Changed <==> after.linked && before == Some(after),
        // EL-5, a second time.
        before is None ==> deed == if after.linked {
            LinkDeed::Added
        } else {
            LinkDeed::Removed
        },
{
    match before {
        Some(before) if before.linked => if !after.linked {
            LinkDeed::Removed
        } else if before.suggested != after.suggested {
            if after.suggested {
                LinkDeed::Suggested
            } else {
                LinkDeed::NotSuggested
            }
        } else if before.main != after.main {
            if after.main {
                LinkDeed::MadeMain
            } else {
                LinkDeed::NotMain
            }
        } else if before.order != after.order {
            LinkDeed::Moved
        } else {
            LinkDeed::Changed
        },
        _ if after.linked => LinkDeed::Added,
        Some(_) => LinkDeed::StillNone,
        None => LinkDeed::Removed,
    }
}

/// EL-2 to EL-4. A change that puts back what was before says the opposite: what was
/// added is removed, what was recommended is so no more, and so on.
pub proof fn lemma_el4_back_again(one: SpaceLink, other: SpaceLink)
    ensures
        ({
            let there = spec_link_deed(Some(one), other);
            let back = spec_link_deed(Some(other), one);
            &&& there is Added <==> back is Removed
            &&& there is Suggested <==> back is NotSuggested
            &&& there is MadeMain <==> back is NotMain
            &&& there is Moved <==> back is Moved
            &&& there is Changed <==> back is Changed
            &&& there is StillNone <==> back is StillNone
        }),
{
}

/// EL-2 to EL-5, in values. A room of a space that is recommended, moved in the order,
/// both at once, or sent again as it was; a room's space that is made the main one; a
/// link that came, went, and was none before and after; and what is said where the
/// homeserver did not send what was there.
pub proof fn lemma_el4_in_values()
    ensures
        ({
            let none = SpaceLink { linked: false, suggested: false, main: false, order: 0 };
            let plain = SpaceLink { linked: true, suggested: false, main: false, order: 0 };
            let starred = SpaceLink { linked: true, suggested: true, main: false, order: 0 };
            let second = SpaceLink { linked: true, suggested: false, main: false, order: 2 };
            let both = SpaceLink { linked: true, suggested: true, main: false, order: 2 };
            let main = SpaceLink { linked: true, suggested: false, main: true, order: 0 };
            // What is left in a content without servers makes no link of it.
            let rest = SpaceLink { linked: false, suggested: true, main: true, order: 2 };
            &&& spec_link_deed(Some(plain), starred) == LinkDeed::Suggested
            &&& spec_link_deed(Some(starred), plain) == LinkDeed::NotSuggested
            &&& spec_link_deed(Some(plain), second) == LinkDeed::Moved
            &&& spec_link_deed(Some(second), plain) == LinkDeed::Moved
            &&& spec_link_deed(Some(plain), both) == LinkDeed::Suggested
            &&& spec_link_deed(Some(both), plain) == LinkDeed::NotSuggested
            &&& spec_link_deed(Some(plain), plain) == LinkDeed::Changed
            &&& spec_link_deed(Some(plain), main) == LinkDeed::MadeMain
            &&& spec_link_deed(Some(main), plain) == LinkDeed::NotMain
            &&& spec_link_deed(Some(none), both) == LinkDeed::Added
            &&& spec_link_deed(Some(rest), both) == LinkDeed::Added
            &&& spec_link_deed(Some(both), none) == LinkDeed::Removed
            &&& spec_link_deed(Some(both), rest) == LinkDeed::Removed
            &&& spec_link_deed(Some(none), rest) == LinkDeed::StillNone
            &&& spec_link_deed(None, both) == LinkDeed::Added
            &&& spec_link_deed(None, main) == LinkDeed::Added
            &&& spec_link_deed(None, rest) == LinkDeed::Removed
        }),
{
}

// ---------------------------------------------------------------------------
// EL-6 to EL-9: what a press opens
// ---------------------------------------------------------------------------
/// What a change names, as far as it opens something of its own.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Named {
    /// Somebody.
    Person,
    /// A message of the room.
    Message,
    /// A room that is no space.
    Room,
    /// A space.
    Space,
}

/// How the panel's account stands to the room or space that is named. For a person and
/// a message it makes no difference.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Standing {
    /// It is in it.
    Joined,
    /// It is invited.
    Invited,
    /// It asks to join.
    Knocked,
    /// None of these: it never was in it, it left, or it is banned.
    Outside,
}

/// What a press on something that a change names opens.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Opens {
    /// The view of the person (D440, D714).
    Person,
    /// The message, which the timeline goes to.
    Message,
    /// The information of the room or space, beside the panel.
    Info,
    /// The page of the room or space, where an invitation is answered and a request
    /// taken back.
    Page,
    /// The preview (D730). Only this asks a server about the room.
    Preview,
}

/// EL-6 to EL-9. What a press opens.
pub closed spec fn spec_opens(named: Named, standing: Standing) -> Opens {
    match named {
        Named::Person => Opens::Person,
        Named::Message => Opens::Message,
        Named::Room | Named::Space => match standing {
            Standing::Joined => Opens::Info,
            Standing::Invited | Standing::Knocked => Opens::Page,
            Standing::Outside => Opens::Preview,
        },
    }
}

/// Says what a press on something that a change names opens, for the panel's account.
///
/// - EL-6: a person opens the view of them and a message is gone to, however the
///   account stands to any room.
/// - EL-7: a room and a space open alike: the page where the account is invited or
///   asks to join, and else what EL-8 and EL-9 say.
/// - EL-8: a server is asked about a room, by its preview, exactly for a room or a
///   space that the account is neither in nor invited to nor asks to join.
/// - EL-9: the information opens exactly for one that the account is in.
/// - EL-10: no precondition, and it never panics.
pub fn opens(named: Named, standing: Standing) -> (opens: Opens)
    ensures
        opens == spec_opens(named, standing),
        // EL-6, a second time.
        opens is Person <==> named is Person,
        opens is Message <==> named is Message,
        // EL-8 and EL-9, a second time, by the answer.
        opens is Preview <==> !(named is Person || named is Message) && !(standing is Joined
            || standing is Invited || standing is Knocked),
        opens is Info <==> (named is Room || named is Space) && standing is Joined,
        // EL-7, a second time.
        opens is Page <==> (named is Room || named is Space) && (standing is Invited
            || standing is Knocked),
{
    match named {
        Named::Person => Opens::Person,
        Named::Message => Opens::Message,
        Named::Room | Named::Space => match standing {
            Standing::Joined => Opens::Info,
            Standing::Invited | Standing::Knocked => Opens::Page,
            Standing::Outside => Opens::Preview,
        },
    }
}

/// EL-6, EL-7. A room opens what a space does, and for a person and a message the
/// account's standing makes no difference.
pub proof fn lemma_el7_a_space_opens_as_a_room(one: Standing, other: Standing)
    ensures
        spec_opens(Named::Room, one) == spec_opens(Named::Space, one),
        spec_opens(Named::Person, one) == spec_opens(Named::Person, other),
        spec_opens(Named::Message, one) == spec_opens(Named::Message, other),
{
}

/// EL-7 to EL-9, in values: a room and a space for each way to stand to them.
pub proof fn lemma_el8_in_values()
    ensures
        spec_opens(Named::Room, Standing::Joined) == Opens::Info,
        spec_opens(Named::Room, Standing::Invited) == Opens::Page,
        spec_opens(Named::Room, Standing::Knocked) == Opens::Page,
        spec_opens(Named::Room, Standing::Outside) == Opens::Preview,
        spec_opens(Named::Space, Standing::Joined) == Opens::Info,
        spec_opens(Named::Space, Standing::Invited) == Opens::Page,
        spec_opens(Named::Space, Standing::Knocked) == Opens::Page,
        spec_opens(Named::Space, Standing::Outside) == Opens::Preview,
{
}

} // verus!
