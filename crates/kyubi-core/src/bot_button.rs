// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The buttons under a bot's message (D921, MSC4604): which are shown and in
//! which rows, what a press does or why it does nothing, and what a form sends.
//!
//! Component 170 of [verification.md](../../../docs/verification.md),
//! properties BB-1 to BB-11. The shell asks:
//!
//! - [`placed`] once for each content of a message, for the buttons it draws;
//! - [`address_opens`] for a button that opens a link;
//! - [`press`] for each button that is drawn, whenever something it is told
//!   changes, and once more in the account's actor just before a command is
//!   sent;
//! - [`has_form`] for whether the button's label ends in "…";
//! - [`filled`] while the form of a command is open, and in the actor for the
//!   values that came with a press.
//!
//! What a bot wrote is a stranger's text and stays in the shell, but for the
//! scheme of an address. The shell gives each ID in a message a number of its
//! own: it hands the numbers out one by one and never hashes, or two buttons
//! could have one number.
use vstd::prelude::*;

#[cfg(verus_only)]
use crate::bot_command::{ParameterFacts, spec_either, spec_kept, spec_rising};
use crate::egress::LinkFacts;
#[cfg(verus_only)]
use crate::egress::{LinkAction, LinkModel, NetworkPolicy, spec_link_action};
#[cfg(verus_only)]
use crate::network::{http, https, same_folded};

verus! {

/// BB-1. Whether a button before the end of `buttons` is drawn with this ID, by
/// a walk over them.
pub closed spec fn spec_taken(buttons: Seq<ButtonFacts>, id: u64) -> bool
    decreases buttons.len(),
{
    buttons.len() > 0 && (buttons.last().id == Some(id) && (buttons.last().label
        || buttons.last().icon) || spec_taken(buttons.drop_last(), id))
}

/// BB-3. Whether the bot's rows hold, by a walk over the buttons from the last.
pub closed spec fn spec_rows_hold(buttons: Seq<ButtonFacts>) -> bool
    decreases buttons.len(),
{
    if buttons.len() == 0 {
        true
    } else if buttons.len() == 1 {
        buttons[0].row == Some(1u64)
    } else {
        spec_rows_hold(buttons.drop_last()) && match (
            buttons[buttons.len() - 2].row,
            buttons.last().row,
        ) {
            (Some(before), Some(row)) => before <= row && row - before <= 1,
            _ => false,
        }
    }
}

/// BB-1 to BB-3. The buttons that are drawn, and how many more there are, by a
/// walk over them. `rows` is whether the bot's rows hold.
pub closed spec fn spec_walk(buttons: Seq<ButtonFacts>, rows: bool) -> (Seq<Place>, int)
    decreases buttons.len(),
{
    if buttons.len() == 0 {
        (Seq::empty(), 0)
    } else {
        let less = buttons.drop_last();
        let last = buttons.last();
        let (places, more) = spec_walk(less, rows);
        let drawn = match last.id {
            Some(id) => (last.label || last.icon) && !spec_taken(less, id),
            None => false,
        };
        if !drawn {
            (places, more)
        } else if places.len() >= MOST_BUTTONS {
            (places, more + 1)
        } else {
            let row = if !rows || places.len() == 0 {
                0
            } else if less[places.last().at as int].row == last.row {
                places.last().row as int
            } else {
                places.last().row + 1
            };
            (places.push(Place { at: (buttons.len() - 1) as usize, row: row as usize }), more)
        }
    }
}

/// BB-1 to BB-3. The buttons that are drawn, and how many more there are.
pub closed spec fn spec_placed(buttons: Seq<ButtonFacts>) -> (Seq<Place>, int) {
    spec_walk(buttons, spec_rows_hold(buttons))
}

/// BB-1, in literal terms: the button at `at` has an ID and something to show,
/// and no button before it has the same ID and something to show.
pub open spec fn spec_stands(buttons: Seq<ButtonFacts>, at: int) -> bool {
    &&& 0 <= at < buttons.len() && buttons[at].id is Some && (buttons[at].label || buttons[at].icon)
    &&& forall|i: int|
        0 <= i < at && (#[trigger] buttons[i]).id == buttons[at].id ==> !buttons[i].label
            && !buttons[i].icon
}

/// BB-1 and BB-2, in literal terms: how many of the buttons before `upto` could
/// be drawn.
pub open spec fn spec_standing(buttons: Seq<ButtonFacts>, upto: int) -> int
    decreases upto,
{
    if upto <= 0 {
        0
    } else {
        spec_standing(buttons, upto - 1) + if spec_stands(buttons, upto - 1) {
            1int
        } else {
            0int
        }
    }
}

/// BB-3, in literal terms: every button has a row, the first has row 1, and
/// each later one that of the button before it or the next.
pub open spec fn spec_in_rows(buttons: Seq<ButtonFacts>) -> bool {
    &&& buttons.len() > 0 ==> buttons[0].row == Some(1u64)
    &&& forall|i: int, j: int|
        #![trigger buttons[i], buttons[j]]
        0 <= i && j == i + 1 && j < buttons.len() ==> (buttons[i].row matches Some(before)
            && buttons[j].row matches Some(row) && (row == before || row == before + 1))
}

/// BB-8. Whether the address of a button may be opened.
pub closed spec fn spec_address_opens(link: LinkModel) -> bool {
    link.matrix || !link.unc_path && (same_folded(link.scheme, https()) || same_folded(
        link.scheme,
        http(),
    ))
}

/// BB-4 to BB-6. What a press does, by the first question whose answer stands
/// in its way.
pub closed spec fn spec_press(deed: Deed, facts: PressFacts) -> Press {
    if deed is Nothing {
        Press::Off(Why::NoAction)
    } else if deed is Unknown {
        Press::Off(Why::UnknownAction)
    } else if facts.audience == (Audience::Named { me: false }) {
        Press::Off(Why::ForOthers)
    } else if !facts.latest || facts.deleted {
        Press::Off(Why::Outdated)
    } else if !facts.unchanged {
        Press::Off(Why::Changed)
    } else {
        match deed {
            Deed::Link { opens } => if opens {
                Press::Open
            } else {
                Press::Off(Why::Address)
            },
            Deed::Command { fields, filled, hidden } => match fields {
                None => Press::Off(Why::Unreadable),
                Some(fields) => if !facts.on_server {
                    Press::Off(Why::NotOnServer)
                } else if !facts.joined || !facts.may_send || facts.read_only {
                    Press::Off(Why::CannotWrite)
                } else if facts.under_way {
                    Press::Off(Why::UnderWay)
                } else if fields > 0 && !filled {
                    Press::Form
                } else {
                    Press::Send { hidden }
                },
            },
            _ => Press::Copy,
        }
    }
}

/// BB-7. Whether a form comes before a button's command is sent.
pub closed spec fn spec_has_form(deed: Deed) -> bool {
    match deed {
        Deed::Command { fields: Some(fields), .. } => fields != 0,
        _ => false,
    }
}

/// BB-4 to BB-6, for the values below: nothing is in the way of a press.
pub open spec fn spec_all_well() -> PressFacts {
    PressFacts {
        audience: Audience::Everybody,
        latest: true,
        deleted: false,
        unchanged: true,
        on_server: true,
        joined: true,
        may_send: true,
        read_only: false,
        under_way: false,
    }
}

/// BB-4 to BB-6, for the values below: everything is in the way of a press.
pub open spec fn spec_all_wrong() -> PressFacts {
    PressFacts {
        audience: Audience::Named { me: false },
        latest: false,
        deleted: true,
        unchanged: false,
        on_server: false,
        joined: false,
        may_send: false,
        read_only: true,
        under_way: true,
    }
}

/// BB-9 and BB-10. The fields that are sent, or the first that is in the way,
/// by a walk over them.
pub closed spec fn spec_filled(fields: Seq<Field>) -> Result<Seq<usize>, Gap>
    decreases fields.len(),
{
    if fields.len() == 0 {
        Ok(Seq::empty())
    } else {
        let at = (fields.len() - 1) as usize;
        match spec_filled(fields.drop_last()) {
            Err(gap) => Err(gap),
            Ok(before) => match fields.last().given {
                Given::Fits => Ok(before.push(at)),
                Given::Misfit => Err(Gap::Misfit { field: at }),
                Given::Nothing => if fields.last().optional {
                    Ok(before)
                } else {
                    Err(Gap::Missing { field: at })
                },
            },
        }
    }
}

/// The most buttons of one message that are drawn.
pub const MOST_BUTTONS: usize = 50;

/// What a bot's message says of one entry of its list of buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ButtonFacts {
    /// The shell's number for its ID, or none where it has no ID that is a text
    /// of 1 to 255 bytes. Two buttons of a message have one number exactly if
    /// their IDs are the same, byte for byte.
    pub id: Option<u64>,
    /// Whether it has a label with something in it to show.
    pub label: bool,
    /// Whether it has a picture or an emoji, whether that is drawn here or not.
    pub icon: bool,
    /// Its row, or none where it has none or one that is no whole number from 0
    /// on.
    pub row: Option<u64>,
}

/// Where a button is drawn.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Place {
    /// Its place in the list as the bot sent it.
    pub at: usize,
    /// Its row, from 0 on.
    pub row: usize,
}

/// The buttons of a message that are drawn.
#[derive(Clone, PartialEq, Eq)]
pub struct Placed {
    /// Which they are, in order, and the row of each.
    pub buttons: Vec<Place>,
    /// How many more could be drawn.
    pub more: usize,
}

/// What a button is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Deed {
    /// The bot gave it no action.
    Nothing,
    /// An action of a kind Kyubi does not know, or one that lacks what its kind
    /// needs.
    Unknown,
    /// To open an address.
    Link {
        /// What [`address_opens`] says of the address.
        opens: bool,
    },
    /// To copy a text.
    Copy,
    /// To send a command.
    Command {
        /// How many of its parameters are kept
        /// ([`kept`](crate::bot_command::kept)), or none where that has no
        /// answer or a parameter cannot be read at all.
        fields: Option<usize>,
        /// Whether its form was filled in: whether [`filled`] had an answer for
        /// the values that go with this press.
        filled: bool,
        /// Whether it goes out without a message in the room.
        hidden: bool,
    },
}

/// Whom a button is for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Audience {
    /// Everybody: the bot names nobody.
    Everybody,
    /// Those that the bot names.
    Named {
        /// Whether the user of the account is one of them.
        me: bool,
    },
}

/// What stands around a button when it is pressed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PressFacts {
    /// Whom it is for.
    pub audience: Audience,
    /// Whether it is of the latest revision of its message. Never where older
    /// revisions are shown.
    pub latest: bool,
    /// Whether its message was deleted.
    pub deleted: bool,
    /// Whether it is still what the user saw. Only the actor can say no.
    pub unchanged: bool,
    /// Whether its message has an ID that the homeserver gave it.
    pub on_server: bool,
    /// Whether the account is in the room.
    pub joined: bool,
    /// Whether the room lets the account send an event of the type that the
    /// press would send.
    pub may_send: bool,
    /// Whether the user set the room to be read only (D350).
    pub read_only: bool,
    /// Whether what the last press of this button sent is still on its way.
    pub under_way: bool,
}

/// Why a press does nothing.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The bot gave the button no action.
    NoAction,
    /// Kyubi does not know the action, or it lacks something.
    UnknownAction,
    /// The button is for other people.
    ForOthers,
    /// It is not of the latest revision of its message, or that was deleted.
    Outdated,
    /// It is no longer what the user saw.
    Changed,
    /// The address is of a kind that is not opened.
    Address,
    /// The command's parameters cannot be read.
    Unreadable,
    /// The message has not reached the homeserver yet.
    NotOnServer,
    /// The user cannot write in this room.
    CannotWrite,
    /// What the last press sent is still on its way.
    UnderWay,
}

/// What a press does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Press {
    /// Nothing: the button is off.
    Off(Why),
    /// It opens the address, as any other link is opened.
    Open,
    /// It asks whether to copy the text, which it shows.
    Copy,
    /// It shows the form for the command's values.
    Form,
    /// It sends the command.
    Send {
        /// Whether without a message in the room.
        hidden: bool,
    },
}

/// What stands in a field of a form.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Given {
    /// Nothing.
    Nothing,
    /// A value of the parameter's type.
    Fits,
    /// Something that is no value of the parameter's type.
    Misfit,
}

/// A field of a form, for one parameter that is kept.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Field {
    /// Whether the command does without it.
    pub optional: bool,
    /// What stands in it.
    pub given: Given,
}

/// Why a form is not sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    /// Nothing stands in this field, and the command does not go without it.
    Missing {
        /// Its place among the fields.
        field: usize,
    },
    /// What stands in this field does not fit.
    Misfit {
        /// Its place among the fields.
        field: usize,
    },
}

/// Says which buttons of a message are drawn, and in which rows. `buttons` is
/// the list as the bot sent it, whole.
///
/// - BB-1: those with an ID and something to show, in their order; of several
///   with one ID the first of these.
/// - BB-2: the first [`MOST_BUTTONS`] of them, and how many more there are.
/// - BB-3: in the bot's rows, if those hold over the whole list, without the
///   ones in which nothing is drawn; else all in one row.
/// - BB-11: no precondition and no panic.
pub fn placed(buttons: &[ButtonFacts]) -> (r: Placed)
    ensures
        r.buttons@ == spec_placed(buttons@).0,
        r.more == spec_placed(buttons@).1,
        // BB-1. In plain terms: the first that is drawn is the first that could
        // be, the second the second, and so on.
        forall|k: int|
            0 <= k < r.buttons@.len() ==> spec_stands(
                buttons@,
                (#[trigger] r.buttons@[k]).at as int,
            ) && spec_standing(buttons@, r.buttons@[k].at as int) == k,
        // BB-2. In plain terms.
        r.buttons@.len() + r.more == spec_standing(buttons@, buttons@.len() as int),
        r.buttons@.len() <= 50,
        r.more > 0 ==> r.buttons@.len() == 50,
        // BB-3. In plain terms.
        r.buttons@.len() > 0 ==> r.buttons@[0].row == 0,
        !spec_in_rows(buttons@) ==> forall|k: int|
            0 <= k < r.buttons@.len() ==> (#[trigger] r.buttons@[k]).row == 0,
        spec_in_rows(buttons@) ==> forall|k: int, l: int|
            #![trigger r.buttons@[k], r.buttons@[l]]
            0 <= k && l == k + 1 && l < r.buttons@.len() ==> r.buttons@[l].row == r.buttons@[k].row
                + if buttons@[r.buttons@[l].at as int].row
                == buttons@[r.buttons@[k].at as int].row {
                0int
            } else {
                1int
            },
{
    Placed { buttons: Vec::new(), more: 0 }
}

/// Says whether the address of a button may be opened.
///
/// BB-8: one that Kyubi reads as a Matrix link, and one whose scheme is `https`
/// or `http`, in any case, and no other. BB-11: no precondition and no panic.
pub fn address_opens(link: &LinkFacts) -> (r: bool)
    ensures
        r == spec_address_opens(link@),
        // BB-8. In plain terms, by the letters: `http`, and `https`.
        r <==> link.matrix || !link.unc_path && {
            let scheme = link@.scheme;
            &&& scheme.len() == 4 || scheme.len() == 5 && spec_either(scheme[4], 0x53, 0x73)
            &&& spec_either(scheme[0], 0x48, 0x68)
            &&& spec_either(scheme[1], 0x54, 0x74)
            &&& spec_either(scheme[2], 0x54, 0x74)
            &&& spec_either(scheme[3], 0x50, 0x70)
        },
{
    false
}

/// Says what a press of a button does, or why it does nothing.
///
/// - BB-4: it does nothing for the first of these reasons that holds, in the
///   order of [`Why`]: no action; an action that is not known; for others; not
///   of the latest revision, or deleted; changed; an address that is not
///   opened; parameters that cannot be read; not on the homeserver; no writing
///   here; still on its way.
/// - BB-5: the last three are asked of a command alone.
/// - BB-6: else it opens, asks before copying, shows the form where the command
///   keeps parameters and it was not filled in, or sends.
/// - BB-11: no precondition and no panic.
pub fn press(deed: Deed, facts: PressFacts) -> (r: Press)
    ensures
        r == spec_press(deed, facts),
        ({
            let known = deed is Link || deed is Copy || deed is Command;
            let mine = facts.audience is Everybody || facts.audience == (Audience::Named {
                me: true,
            });
            let as_seen = known && mine && facts.latest && !facts.deleted && facts.unchanged;
            let readable = as_seen && deed matches Deed::Command { fields: Some(_), .. };
            let writable = facts.joined && facts.may_send && !facts.read_only;
            let free = facts.on_server && writable && !facts.under_way;
            // BB-4. In plain terms: exactly when each reason is said.
            &&& r == Press::Off(Why::NoAction) <==> deed is Nothing
            &&& r == Press::Off(Why::UnknownAction) <==> deed is Unknown
            &&& r == Press::Off(Why::ForOthers) <==> known && !mine
            &&& r == Press::Off(Why::Outdated) <==> known && mine && !(facts.latest
                && !facts.deleted)
            &&& r == Press::Off(Why::Changed) <==> known && mine && facts.latest && !facts.deleted
                && !facts.unchanged
            &&& r == Press::Off(Why::Address) <==> as_seen && deed == (Deed::Link { opens: false })
            &&& r == Press::Off(Why::Unreadable) <==> as_seen && (deed matches Deed::Command {
                fields: None,
                ..
            })
            &&& r == Press::Off(Why::NotOnServer) <==> readable && !facts.on_server
            &&& r == Press::Off(Why::CannotWrite) <==> readable && facts.on_server && !writable
            &&& r == Press::Off(Why::UnderWay) <==> readable && facts.on_server && writable
                && facts.under_way
            // BB-5 and BB-6. In plain terms: exactly when each thing is done.
            &&& r is Open <==> as_seen && deed == (Deed::Link { opens: true })
            &&& r is Copy <==> as_seen && deed is Copy
            &&& r is Form <==> readable && free && (deed matches Deed::Command {
                fields: Some(fields),
                filled: false,
                ..
            } && fields > 0)
            &&& r is Send <==> readable && free && (deed matches Deed::Command {
                fields: Some(fields),
                filled,
                ..
            } && (filled || fields == 0))
            &&& r matches Press::Send { hidden } ==> (deed matches Deed::Command {
                hidden: asked,
                ..
            } && hidden == asked)
        }),
{
    Press::Off(Why::NoAction)
}

/// Says whether a form comes before the command of a button is sent, also where
/// a press does nothing now: its label ends in "…".
///
/// BB-7: exactly where the command keeps a parameter. BB-11: no precondition and
/// no panic.
pub fn has_form(deed: Deed) -> (r: bool)
    ensures
        r == spec_has_form(deed),
        // BB-7. In plain terms.
        r <==> (deed matches Deed::Command { fields: Some(fields), .. } && fields > 0),
{
    false
}

/// Says which fields of a form are sent, by their places, or why it is not
/// sent.
///
/// - BB-9: it is sent if every field has a value that fits, or is optional and
///   has none. Those with a value are sent, in their order.
/// - BB-10: else the first field in the way is named, with what is wrong.
/// - BB-11: no precondition and no panic.
///
/// # Errors
///
/// The first field in the way.
pub fn filled(fields: &[Field]) -> (r: Result<Vec<usize>, Gap>)
    ensures
        r matches Ok(list) ==> spec_filled(fields@) == Ok::<Seq<usize>, Gap>(list@),
        r matches Err(gap) ==> spec_filled(fields@) == Err::<Seq<usize>, Gap>(gap),
        // BB-9. In plain terms.
        r is Ok <==> forall|i: int|
            0 <= i < fields@.len() ==> (#[trigger] fields@[i]).given is Fits
                || fields@[i].given is Nothing && fields@[i].optional,
        r matches Ok(list) ==> spec_rising(list@) && forall|i: usize| #[trigger]
            list@.contains(i) <==> i < fields@.len() && fields@[i as int].given is Fits,
        // BB-10. In plain terms.
        r matches Err(Gap::Missing { field }) ==> field < fields@.len()
            && fields@[field as int].given is Nothing && !fields@[field as int].optional,
        r matches Err(Gap::Misfit { field }) ==> field < fields@.len()
            && fields@[field as int].given is Misfit,
        r matches Err(gap) ==> forall|i: int|
            0 <= i < (match gap {
                Gap::Missing { field } => field,
                Gap::Misfit { field } => field,
            }) ==> (#[trigger] fields@[i]).given is Fits || fields@[i].given is Nothing
                && fields@[i].optional,
{
    Err(Gap::Missing { field: 0 })
}

/// BB-1, in values: what is needed to be drawn, and two buttons with one ID.
pub proof fn lemma_bb1_drawn_in_values()
    ensures
        ({
            let one = ButtonFacts { id: Some(1), label: true, icon: false, row: None };
            let picture = ButtonFacts { id: Some(2), label: false, icon: true, row: None };
            let bare = ButtonFacts { id: Some(1), label: false, icon: false, row: None };
            let nameless = ButtonFacts { id: None, label: true, icon: true, row: None };
            &&& spec_placed(Seq::empty()) == (
                Seq::<Place>::empty(),
                0int,
            )
            // A label or a picture is enough.
            &&& spec_placed(seq![one, picture]) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }],
                0int,
            )
            // Without an ID, or with nothing to show, none is drawn or counted.
            &&& spec_placed(seq![nameless, one, bare, picture, nameless]) == (
                seq![Place { at: 1, row: 0 }, Place { at: 3, row: 0 }],
                0int,
            )
            // The later of two with one ID is not, wherever it stands.
            &&& spec_placed(seq![one, picture, one, ButtonFacts { icon: true, ..one }]) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }],
                0int,
            )
            // One that is not drawn does not stand in the way of a later one.
            &&& spec_placed(seq![bare, one]) == (
                seq![Place { at: 1, row: 0 }],
                0int,
            )
            // Two without an ID are not alike.
            &&& spec_placed(seq![nameless, nameless]) == (Seq::<Place>::empty(), 0int)
        }),
{
    assert(({
        let one = ButtonFacts { id: Some(1), label: true, icon: false, row: None };
        let picture = ButtonFacts { id: Some(2), label: false, icon: true, row: None };
        let bare = ButtonFacts { id: Some(1), label: false, icon: false, row: None };
        let nameless = ButtonFacts { id: None, label: true, icon: true, row: None };
        &&& spec_placed(Seq::empty()) == (Seq::<Place>::empty(), 0int)
        &&& spec_placed(seq![one, picture]) == (
            seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }],
            0int,
        )
        &&& spec_placed(seq![nameless, one, bare, picture, nameless]) == (
            seq![Place { at: 1, row: 0 }, Place { at: 3, row: 0 }],
            0int,
        )
        &&& spec_placed(seq![one, picture, one, ButtonFacts { icon: true, ..one }]) == (
            seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }],
            0int,
        )
        &&& spec_placed(seq![bare, one]) == (seq![Place { at: 1, row: 0 }], 0int)
        &&& spec_placed(seq![nameless, nameless]) == (Seq::<Place>::empty(), 0int)
    })) by (compute_only);
}

/// BB-2. Of buttons that could all be drawn the first 50 are, each at its place,
/// and all others are counted.
pub proof fn lemma_bb2_fifty_are_drawn(buttons: Seq<ButtonFacts>)
    requires
        buttons.len() <= usize::MAX,
        forall|i: int|
            0 <= i < buttons.len() ==> (#[trigger] buttons[i]).id is Some && buttons[i].label,
        forall|i: int, j: int|
            0 <= i < j < buttons.len() ==> (#[trigger] buttons[i]).id != (#[trigger] buttons[j]).id,
    ensures
        ({
            let (places, more) = spec_placed(buttons);
            &&& buttons.len() <= 50 ==> places.len() == buttons.len() && more == 0
            &&& buttons.len() > 50 ==> places.len() == 50 && more == buttons.len() - 50
            &&& forall|k: int| 0 <= k < places.len() ==> (#[trigger] places[k]).at == k
        }),
{
}

/// BB-3, in values: rows that hold, a row in which nothing is drawn, and each
/// way in which the rows do not hold.
pub proof fn lemma_bb3_rows_in_values()
    ensures
        ({
            let a = ButtonFacts { id: Some(1), label: true, icon: false, row: Some(1) };
            let b = ButtonFacts { id: Some(2), ..a };
            let c = ButtonFacts { id: Some(3), ..a };
            let d = ButtonFacts { id: Some(4), ..a };
            // Rows 1, 1, 2 and 3.
            &&& spec_placed(
                seq![a, b, ButtonFacts { row: Some(2), ..c }, ButtonFacts { row: Some(3), ..d }],
            ) == (
                seq![
                    Place { at: 0, row: 0 },
                    Place { at: 1, row: 0 },
                    Place { at: 2, row: 1 },
                    Place { at: 3, row: 2 },
                ],
                0int,
            )
            // The only button of row 2 is ignored: row 3 follows row 1.
            &&& spec_placed(
                seq![
                    a,
                    ButtonFacts { label: false, ..ButtonFacts { row: Some(2), ..b } },
                    ButtonFacts { row: Some(3), ..c },
                    ButtonFacts { row: Some(3), ..d },
                ],
            ) == (
                seq![Place { at: 0, row: 0 }, Place { at: 2, row: 1 }, Place { at: 3, row: 1 }],
                0int,
            )
            // The first row has nothing to show.
            &&& spec_placed(
                seq![
                    ButtonFacts { id: None, ..a },
                    ButtonFacts { row: Some(2), ..b },
                    ButtonFacts { row: Some(3), ..c },
                ],
            ) == (
                seq![Place { at: 1, row: 0 }, Place { at: 2, row: 1 }],
                0int,
            )
            // Rows from 0 or from 2 on do not hold.
            &&& spec_placed(
                seq![ButtonFacts { row: Some(0), ..a }, b, ButtonFacts { row: Some(2), ..c }],
            ) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }],
                0int,
            )
            &&& spec_placed(
                seq![ButtonFacts { row: Some(2), ..a }, ButtonFacts { row: Some(3), ..b }],
            ) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }],
                0int,
            )
            // Nor does one that is left out, or one lower than before.
            &&& spec_placed(
                seq![a, ButtonFacts { row: Some(2), ..b }, ButtonFacts { row: Some(4), ..c }],
            ) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }],
                0int,
            )
            &&& spec_placed(seq![a, ButtonFacts { row: Some(2), ..b }, c]) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }],
                0int,
            )
            // Nor a button without a row, first, last or alone.
            &&& spec_placed(
                seq![ButtonFacts { row: None, ..a }, b, ButtonFacts { row: Some(2), ..c }],
            ) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }],
                0int,
            )
            &&& spec_placed(
                seq![a, ButtonFacts { row: Some(2), ..b }, ButtonFacts { row: None, ..c }],
            ) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }],
                0int,
            )
            &&& spec_placed(seq![ButtonFacts { row: None, ..a }, ButtonFacts { row: None, ..b }])
                == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }],
                0int,
            )
            // One that is ignored counts for the rule.
            &&& spec_placed(
                seq![
                    a,
                    ButtonFacts { row: Some(2), ..b },
                    ButtonFacts { id: None, label: false, row: None, ..a },
                    ButtonFacts { row: Some(3), ..d },
                ],
            ) == (
                seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 3, row: 0 }],
                0int,
            )
        }),
{
    assert(({
        let a = ButtonFacts { id: Some(1), label: true, icon: false, row: Some(1) };
        let b = ButtonFacts { id: Some(2), ..a };
        let c = ButtonFacts { id: Some(3), ..a };
        let d = ButtonFacts { id: Some(4), ..a };
        &&& spec_placed(
            seq![a, b, ButtonFacts { row: Some(2), ..c }, ButtonFacts { row: Some(3), ..d }],
        ) == (
            seq![
                Place { at: 0, row: 0 },
                Place { at: 1, row: 0 },
                Place { at: 2, row: 1 },
                Place { at: 3, row: 2 },
            ],
            0int,
        )
        &&& spec_placed(
            seq![
                a,
                ButtonFacts { label: false, ..ButtonFacts { row: Some(2), ..b } },
                ButtonFacts { row: Some(3), ..c },
                ButtonFacts { row: Some(3), ..d },
            ],
        ) == (seq![Place { at: 0, row: 0 }, Place { at: 2, row: 1 }, Place { at: 3, row: 1 }], 0int)
        &&& spec_placed(
            seq![
                ButtonFacts { id: None, ..a },
                ButtonFacts { row: Some(2), ..b },
                ButtonFacts { row: Some(3), ..c },
            ],
        ) == (seq![Place { at: 1, row: 0 }, Place { at: 2, row: 1 }], 0int)
        &&& spec_placed(
            seq![ButtonFacts { row: Some(0), ..a }, b, ButtonFacts { row: Some(2), ..c }],
        ) == (seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }], 0int)
        &&& spec_placed(seq![ButtonFacts { row: Some(2), ..a }, ButtonFacts { row: Some(3), ..b }])
            == (seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }], 0int)
        &&& spec_placed(
            seq![a, ButtonFacts { row: Some(2), ..b }, ButtonFacts { row: Some(4), ..c }],
        ) == (seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }], 0int)
        &&& spec_placed(seq![a, ButtonFacts { row: Some(2), ..b }, c]) == (
            seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }],
            0int,
        )
        &&& spec_placed(seq![ButtonFacts { row: None, ..a }, b, ButtonFacts { row: Some(2), ..c }])
            == (
            seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }],
            0int,
        )
        &&& spec_placed(seq![a, ButtonFacts { row: Some(2), ..b }, ButtonFacts { row: None, ..c }])
            == (
            seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 2, row: 0 }],
            0int,
        )
        &&& spec_placed(seq![ButtonFacts { row: None, ..a }, ButtonFacts { row: None, ..b }]) == (
            seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }],
            0int,
        )
        &&& spec_placed(
            seq![
                a,
                ButtonFacts { row: Some(2), ..b },
                ButtonFacts { id: None, label: false, row: None, ..a },
                ButtonFacts { row: Some(3), ..d },
            ],
        ) == (seq![Place { at: 0, row: 0 }, Place { at: 1, row: 0 }, Place { at: 3, row: 0 }], 0int)
    })) by (compute_only);
}

/// BB-3. Where the bot's rows hold, Kyubi's are the bot's without the empty
/// ones: two buttons stand in one row exactly if the bot put them in one, a
/// later row of the bot's is a later one, and none is lower than the bot's.
pub proof fn lemma_bb3_the_rows_are_the_bots(buttons: Seq<ButtonFacts>, k: int, l: int)
    requires
        buttons.len() <= usize::MAX,
        spec_in_rows(buttons),
        0 <= k <= l < spec_placed(buttons).0.len(),
    ensures
        ({
            let places = spec_placed(buttons).0;
            let sent = |k: int| buttons[places[k].at as int].row->Some_0;
            &&& places[k].row == places[l].row <==> sent(k) == sent(l)
            &&& places[k].row < places[l].row <==> sent(k) < sent(l)
            &&& places[l].row < sent(l)
        }),
{
}

/// BB-4 and BB-6, in values: the order of the reasons. Everything is in the way
/// of a press, and one thing after another is mended.
pub proof fn lemma_bb4_the_order_of_the_reasons_in_values()
    ensures
        ({
            let f0 = spec_all_wrong();
            let f1 = PressFacts { audience: Audience::Named { me: true }, ..f0 };
            let f2 = PressFacts { latest: true, ..f1 };
            let f3 = PressFacts { deleted: false, ..f2 };
            let f4 = PressFacts { unchanged: true, ..f3 };
            let f5 = PressFacts { on_server: true, ..f4 };
            let f6 = PressFacts { joined: true, ..f5 };
            let f7 = PressFacts { may_send: true, ..f6 };
            let f8 = PressFacts { read_only: false, ..f7 };
            let f9 = PressFacts { under_way: false, ..f8 };
            let unread = Deed::Command { fields: None, filled: false, hidden: true };
            let ask = Deed::Command { fields: Some(2), filled: false, hidden: true };
            let done = Deed::Command { fields: Some(2), filled: true, hidden: true };
            let bad = Deed::Link { opens: false };
            let good = Deed::Link { opens: true };
            // Whatever stands around it.
            &&& spec_press(Deed::Nothing, f0) == Press::Off(Why::NoAction)
            &&& spec_press(Deed::Nothing, f9) == Press::Off(Why::NoAction)
            &&& spec_press(Deed::Unknown, f0) == Press::Off(Why::UnknownAction)
            &&& spec_press(Deed::Unknown, f9) == Press::Off(
                Why::UnknownAction,
            )
            // A command.
            &&& spec_press(unread, f0) == Press::Off(Why::ForOthers)
            &&& spec_press(unread, f1) == Press::Off(Why::Outdated)
            &&& spec_press(unread, f2) == Press::Off(Why::Outdated)
            &&& spec_press(unread, f3) == Press::Off(Why::Changed)
            &&& spec_press(unread, f4) == Press::Off(Why::Unreadable)
            &&& spec_press(unread, f9) == Press::Off(Why::Unreadable)
            &&& spec_press(ask, f4) == Press::Off(Why::NotOnServer)
            &&& spec_press(ask, f5) == Press::Off(Why::CannotWrite)
            &&& spec_press(ask, f6) == Press::Off(Why::CannotWrite)
            &&& spec_press(ask, f7) == Press::Off(Why::CannotWrite)
            &&& spec_press(ask, f8) == Press::Off(Why::UnderWay)
            &&& spec_press(ask, f9) == Press::Form
            &&& spec_press(done, f4) == Press::Off(Why::NotOnServer)
            &&& spec_press(done, f7) == Press::Off(Why::CannotWrite)
            &&& spec_press(done, f8) == Press::Off(Why::UnderWay)
            &&& spec_press(done, f9) == Press::Send {
                hidden: true,
            }
            // A link and a copy, of which the room is not asked.
            &&& spec_press(bad, f0) == Press::Off(Why::ForOthers)
            &&& spec_press(bad, f1) == Press::Off(Why::Outdated)
            &&& spec_press(bad, f2) == Press::Off(Why::Outdated)
            &&& spec_press(bad, f3) == Press::Off(Why::Changed)
            &&& spec_press(bad, f4) == Press::Off(Why::Address)
            &&& spec_press(good, f3) == Press::Off(Why::Changed)
            &&& spec_press(good, f4) == Press::Open
            &&& spec_press(Deed::Copy, f0) == Press::Off(Why::ForOthers)
            &&& spec_press(Deed::Copy, f1) == Press::Off(Why::Outdated)
            &&& spec_press(Deed::Copy, f2) == Press::Off(Why::Outdated)
            &&& spec_press(Deed::Copy, f3) == Press::Off(Why::Changed)
            &&& spec_press(Deed::Copy, f4) == Press::Copy
        }),
{
    assert(({
        let f0 = spec_all_wrong();
        let f1 = PressFacts { audience: Audience::Named { me: true }, ..f0 };
        let f2 = PressFacts { latest: true, ..f1 };
        let f3 = PressFacts { deleted: false, ..f2 };
        let f4 = PressFacts { unchanged: true, ..f3 };
        let f5 = PressFacts { on_server: true, ..f4 };
        let f6 = PressFacts { joined: true, ..f5 };
        let f7 = PressFacts { may_send: true, ..f6 };
        let f8 = PressFacts { read_only: false, ..f7 };
        let f9 = PressFacts { under_way: false, ..f8 };
        let unread = Deed::Command { fields: None, filled: false, hidden: true };
        let ask = Deed::Command { fields: Some(2), filled: false, hidden: true };
        let done = Deed::Command { fields: Some(2), filled: true, hidden: true };
        let bad = Deed::Link { opens: false };
        let good = Deed::Link { opens: true };
        &&& spec_press(Deed::Nothing, f0) == Press::Off(Why::NoAction)
        &&& spec_press(Deed::Nothing, f9) == Press::Off(Why::NoAction)
        &&& spec_press(Deed::Unknown, f0) == Press::Off(Why::UnknownAction)
        &&& spec_press(Deed::Unknown, f9) == Press::Off(Why::UnknownAction)
        &&& spec_press(unread, f0) == Press::Off(Why::ForOthers)
        &&& spec_press(unread, f1) == Press::Off(Why::Outdated)
        &&& spec_press(unread, f2) == Press::Off(Why::Outdated)
        &&& spec_press(unread, f3) == Press::Off(Why::Changed)
        &&& spec_press(unread, f4) == Press::Off(Why::Unreadable)
        &&& spec_press(unread, f9) == Press::Off(Why::Unreadable)
        &&& spec_press(ask, f4) == Press::Off(Why::NotOnServer)
        &&& spec_press(ask, f5) == Press::Off(Why::CannotWrite)
        &&& spec_press(ask, f6) == Press::Off(Why::CannotWrite)
        &&& spec_press(ask, f7) == Press::Off(Why::CannotWrite)
        &&& spec_press(ask, f8) == Press::Off(Why::UnderWay)
        &&& spec_press(ask, f9) == Press::Form
        &&& spec_press(done, f4) == Press::Off(Why::NotOnServer)
        &&& spec_press(done, f7) == Press::Off(Why::CannotWrite)
        &&& spec_press(done, f8) == Press::Off(Why::UnderWay)
        &&& spec_press(done, f9) == Press::Send { hidden: true }
        &&& spec_press(bad, f0) == Press::Off(Why::ForOthers)
        &&& spec_press(bad, f1) == Press::Off(Why::Outdated)
        &&& spec_press(bad, f2) == Press::Off(Why::Outdated)
        &&& spec_press(bad, f3) == Press::Off(Why::Changed)
        &&& spec_press(bad, f4) == Press::Off(Why::Address)
        &&& spec_press(good, f3) == Press::Off(Why::Changed)
        &&& spec_press(good, f4) == Press::Open
        &&& spec_press(Deed::Copy, f0) == Press::Off(Why::ForOthers)
        &&& spec_press(Deed::Copy, f1) == Press::Off(Why::Outdated)
        &&& spec_press(Deed::Copy, f2) == Press::Off(Why::Outdated)
        &&& spec_press(Deed::Copy, f3) == Press::Off(Why::Changed)
        &&& spec_press(Deed::Copy, f4) == Press::Copy
    })) by (compute_only);
}

/// BB-4 and BB-5, in values: each thing alone that is in the way of a press.
pub proof fn lemma_bb4_each_reason_alone_in_values()
    ensures
        ({
            let well = spec_all_well();
            let send = Deed::Command { fields: Some(0), filled: false, hidden: false };
            let link = Deed::Link { opens: true };
            // A command.
            &&& spec_press(send, PressFacts { audience: Audience::Named { me: false }, ..well })
                == Press::Off(Why::ForOthers)
            &&& spec_press(send, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(send, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(send, PressFacts { unchanged: false, ..well }) == Press::Off(
                Why::Changed,
            )
            &&& spec_press(send, PressFacts { on_server: false, ..well }) == Press::Off(
                Why::NotOnServer,
            )
            &&& spec_press(send, PressFacts { joined: false, ..well }) == Press::Off(
                Why::CannotWrite,
            )
            &&& spec_press(send, PressFacts { may_send: false, ..well }) == Press::Off(
                Why::CannotWrite,
            )
            &&& spec_press(send, PressFacts { read_only: true, ..well }) == Press::Off(
                Why::CannotWrite,
            )
            &&& spec_press(send, PressFacts { under_way: true, ..well }) == Press::Off(
                Why::UnderWay,
            )
            // A link.
            &&& spec_press(link, PressFacts { audience: Audience::Named { me: false }, ..well })
                == Press::Off(Why::ForOthers)
            &&& spec_press(link, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(link, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(link, PressFacts { unchanged: false, ..well }) == Press::Off(
                Why::Changed,
            )
            &&& spec_press(link, PressFacts { on_server: false, ..well }) == Press::Open
            &&& spec_press(link, PressFacts { joined: false, ..well }) == Press::Open
            &&& spec_press(link, PressFacts { may_send: false, ..well }) == Press::Open
            &&& spec_press(link, PressFacts { read_only: true, ..well }) == Press::Open
            &&& spec_press(link, PressFacts { under_way: true, ..well })
                == Press::Open
            // A copy.
            &&& spec_press(
                Deed::Copy,
                PressFacts { audience: Audience::Named { me: false }, ..well },
            ) == Press::Off(Why::ForOthers)
            &&& spec_press(Deed::Copy, PressFacts { latest: false, ..well }) == Press::Off(
                Why::Outdated,
            )
            &&& spec_press(Deed::Copy, PressFacts { deleted: true, ..well }) == Press::Off(
                Why::Outdated,
            )
            &&& spec_press(Deed::Copy, PressFacts { unchanged: false, ..well }) == Press::Off(
                Why::Changed,
            )
            &&& spec_press(Deed::Copy, PressFacts { on_server: false, ..well }) == Press::Copy
            &&& spec_press(Deed::Copy, PressFacts { joined: false, ..well }) == Press::Copy
            &&& spec_press(Deed::Copy, PressFacts { may_send: false, ..well }) == Press::Copy
            &&& spec_press(Deed::Copy, PressFacts { read_only: true, ..well }) == Press::Copy
            &&& spec_press(Deed::Copy, PressFacts { under_way: true, ..well }) == Press::Copy
        }),
{
    assert(({
        let well = spec_all_well();
        let send = Deed::Command { fields: Some(0), filled: false, hidden: false };
        let link = Deed::Link { opens: true };
        &&& spec_press(send, PressFacts { audience: Audience::Named { me: false }, ..well })
            == Press::Off(Why::ForOthers)
        &&& spec_press(send, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(send, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(send, PressFacts { unchanged: false, ..well }) == Press::Off(Why::Changed)
        &&& spec_press(send, PressFacts { on_server: false, ..well }) == Press::Off(
            Why::NotOnServer,
        )
        &&& spec_press(send, PressFacts { joined: false, ..well }) == Press::Off(Why::CannotWrite)
        &&& spec_press(send, PressFacts { may_send: false, ..well }) == Press::Off(Why::CannotWrite)
        &&& spec_press(send, PressFacts { read_only: true, ..well }) == Press::Off(Why::CannotWrite)
        &&& spec_press(send, PressFacts { under_way: true, ..well }) == Press::Off(Why::UnderWay)
        &&& spec_press(link, PressFacts { audience: Audience::Named { me: false }, ..well })
            == Press::Off(Why::ForOthers)
        &&& spec_press(link, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(link, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(link, PressFacts { unchanged: false, ..well }) == Press::Off(Why::Changed)
        &&& spec_press(link, PressFacts { on_server: false, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { joined: false, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { may_send: false, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { read_only: true, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { under_way: true, ..well }) == Press::Open
        &&& spec_press(Deed::Copy, PressFacts { audience: Audience::Named { me: false }, ..well })
            == Press::Off(Why::ForOthers)
        &&& spec_press(Deed::Copy, PressFacts { latest: false, ..well }) == Press::Off(
            Why::Outdated,
        )
        &&& spec_press(Deed::Copy, PressFacts { deleted: true, ..well }) == Press::Off(
            Why::Outdated,
        )
        &&& spec_press(Deed::Copy, PressFacts { unchanged: false, ..well }) == Press::Off(
            Why::Changed,
        )
        &&& spec_press(Deed::Copy, PressFacts { on_server: false, ..well }) == Press::Copy
        &&& spec_press(Deed::Copy, PressFacts { joined: false, ..well }) == Press::Copy
        &&& spec_press(Deed::Copy, PressFacts { may_send: false, ..well }) == Press::Copy
        &&& spec_press(Deed::Copy, PressFacts { read_only: true, ..well }) == Press::Copy
        &&& spec_press(Deed::Copy, PressFacts { under_way: true, ..well }) == Press::Copy
    })) by (compute_only);
}

/// BB-6 and BB-7, in values: what a command does with and without parameters,
/// and what its label says.
pub proof fn lemma_bb6_commands_in_values()
    ensures
        ({
            let well = spec_all_well();
            // Without a parameter it is sent, and with one it is asked for.
            &&& spec_press(Deed::Command { fields: Some(0), filled: false, hidden: false }, well)
                == Press::Send { hidden: false }
            &&& spec_press(Deed::Command { fields: Some(0), filled: false, hidden: true }, well)
                == Press::Send { hidden: true }
            &&& spec_press(Deed::Command { fields: Some(1), filled: false, hidden: false }, well)
                == Press::Form
            &&& spec_press(Deed::Command { fields: Some(1), filled: false, hidden: true }, well)
                == Press::Form
            // Once the form is filled in it is sent.
            &&& spec_press(Deed::Command { fields: Some(1), filled: true, hidden: false }, well)
                == Press::Send { hidden: false }
            &&& spec_press(Deed::Command { fields: Some(3), filled: true, hidden: true }, well)
                == Press::Send {
                hidden: true,
            }
            // A form that is filled in mends no parameters.
            &&& spec_press(Deed::Command { fields: None, filled: true, hidden: false }, well)
                == Press::Off(
                Why::Unreadable,
            )
            // For the user by name, as for everybody.
            &&& spec_press(
                Deed::Copy,
                PressFacts { audience: Audience::Named { me: true }, ..well },
            ) == Press::Copy
            // The label.
            &&& spec_has_form(Deed::Command { fields: Some(1), filled: false, hidden: false })
            &&& spec_has_form(Deed::Command { fields: Some(7), filled: true, hidden: true })
            &&& !spec_has_form(Deed::Command { fields: Some(0), filled: false, hidden: true })
            &&& !spec_has_form(Deed::Command { fields: None, filled: false, hidden: false })
            &&& !spec_has_form(Deed::Link { opens: true })
            &&& !spec_has_form(Deed::Copy)
            &&& !spec_has_form(Deed::Nothing)
            &&& !spec_has_form(Deed::Unknown)
        }),
{
    assert(({
        let well = spec_all_well();
        &&& spec_press(Deed::Command { fields: Some(0), filled: false, hidden: false }, well)
            == Press::Send { hidden: false }
        &&& spec_press(Deed::Command { fields: Some(0), filled: false, hidden: true }, well)
            == Press::Send { hidden: true }
        &&& spec_press(Deed::Command { fields: Some(1), filled: false, hidden: false }, well)
            == Press::Form
        &&& spec_press(Deed::Command { fields: Some(1), filled: false, hidden: true }, well)
            == Press::Form
        &&& spec_press(Deed::Command { fields: Some(1), filled: true, hidden: false }, well)
            == Press::Send { hidden: false }
        &&& spec_press(Deed::Command { fields: Some(3), filled: true, hidden: true }, well)
            == Press::Send { hidden: true }
        &&& spec_press(Deed::Command { fields: None, filled: true, hidden: false }, well)
            == Press::Off(Why::Unreadable)
        &&& spec_press(Deed::Copy, PressFacts { audience: Audience::Named { me: true }, ..well })
            == Press::Copy
        &&& spec_has_form(Deed::Command { fields: Some(1), filled: false, hidden: false })
        &&& spec_has_form(Deed::Command { fields: Some(7), filled: true, hidden: true })
        &&& !spec_has_form(Deed::Command { fields: Some(0), filled: false, hidden: true })
        &&& !spec_has_form(Deed::Command { fields: None, filled: false, hidden: false })
        &&& !spec_has_form(Deed::Link { opens: true })
        &&& !spec_has_form(Deed::Copy)
        &&& !spec_has_form(Deed::Nothing)
        &&& !spec_has_form(Deed::Unknown)
    })) by (compute_only);
}

/// BB-5. A link and a copy tell the bot nothing, so nothing is asked of the
/// message's way to the homeserver, of the right to write, or of the last
/// press: with other answers to those a press does the same.
pub proof fn lemma_bb5_a_link_and_a_copy_ask_nothing_of_the_room(
    deed: Deed,
    facts: PressFacts,
    others: PressFacts,
)
    requires
        !(deed is Command),
        facts.audience == others.audience,
        facts.latest == others.latest,
        facts.deleted == others.deleted,
        facts.unchanged == others.unchanged,
    ensures
        spec_press(deed, facts) == spec_press(deed, others),
{
}

/// BB-6. No command that needs a value is sent without its form: with one
/// required parameter in its description, by what
/// [`kept`](crate::bot_command::kept) makes of that, a press that comes from no
/// filled form never sends.
pub proof fn lemma_bb6_what_is_required_is_asked_for(
    parameters: Seq<ParameterFacts>,
    required: int,
    hidden: bool,
    facts: PressFacts,
)
    requires
        parameters.len() <= usize::MAX,
        0 <= required < parameters.len(),
        !parameters[required].optional,
    ensures
        ({
            let fields = match spec_kept(parameters) {
                Some(list) => Some(list.len() as usize),
                None => None,
            };
            !(spec_press(Deed::Command { fields, filled: false, hidden }, facts) is Send)
        }),
{
}

/// BB-6. A form that is filled in changes one thing: where the form was shown,
/// the command is sent. Whatever else was in the way still is.
pub proof fn lemma_bb6_a_form_only_turns_into_sending(
    fields: usize,
    hidden: bool,
    facts: PressFacts,
)
    ensures
        spec_press(Deed::Command { fields: Some(fields), filled: true, hidden }, facts)
            == match spec_press(
            Deed::Command { fields: Some(fields), filled: false, hidden },
            facts,
        ) {
            Press::Form => Press::Send { hidden },
            other => other,
        },
{
}

/// BB-7. The label says what follows: of a button that is on, and whose form
/// was not filled in, a press shows the form exactly if the label ends in "…".
pub proof fn lemma_bb7_the_label_says_what_follows(deed: Deed, facts: PressFacts)
    ensures
        spec_press(deed, facts) is Form ==> spec_has_form(deed),
        spec_has_form(deed) && !(deed matches Deed::Command { filled: true, .. }) ==> spec_press(
            deed,
            facts,
        ) is Form || spec_press(deed, facts) is Off,
{
}

/// BB-8. A button never offers an address that a link's click would refuse
/// (LA-4, LA-5), whatever the account's route is.
pub proof fn lemma_bb8_what_opens_is_not_refused(
    link: LinkModel,
    policy: NetworkPolicy,
    require_tor: bool,
)
    ensures
        spec_address_opens(link) ==> !(spec_link_action(link, policy, require_tor) is Refuse),
{
}

/// BB-8, in values: `HTTPS`, `http`, a Matrix link, and what is not opened.
pub proof fn lemma_bb8_addresses_in_values()
    ensures
        ({
            let web = |scheme: Seq<u8>| LinkModel { scheme, matrix: false, unc_path: false };
            &&& spec_address_opens(web(seq![b'H', b'T', b'T', b'P', b'S']))
            &&& spec_address_opens(
                web(seq![b'h', b't', b't', b'p']),
            )
            // A Matrix link that Kyubi reads, and one that it does not.
            &&& spec_address_opens(
                LinkModel {
                    scheme: seq![b'm', b'a', b't', b'r', b'i', b'x'],
                    matrix: true,
                    unc_path: false,
                },
            )
            &&& !spec_address_opens(
                web(seq![b'm', b'a', b't', b'r', b'i', b'x']),
            )
            // Nothing, `file`, `ftp`, `mailto`, `magnet`, `httpx` and `htt`.
            &&& !spec_address_opens(web(Seq::empty()))
            &&& !spec_address_opens(web(seq![b'f', b'i', b'l', b'e']))
            &&& !spec_address_opens(web(seq![b'f', b't', b'p']))
            &&& !spec_address_opens(web(seq![b'm', b'a', b'i', b'l', b't', b'o']))
            &&& !spec_address_opens(web(seq![b'm', b'a', b'g', b'n', b'e', b't']))
            &&& !spec_address_opens(web(seq![b'h', b't', b't', b'p', b'x']))
            &&& !spec_address_opens(
                web(seq![b'h', b't', b't']),
            )
            // A path on another machine, whatever its scheme is said to be.
            &&& !spec_address_opens(
                LinkModel { scheme: seq![b'h', b't', b't', b'p'], matrix: false, unc_path: true },
            )
        }),
{
}

/// BB-9 and BB-10, in values. `r` is a required field and `o` an optional one.
pub proof fn lemma_bb9_forms_in_values()
    ensures
        ({
            let r = Field { optional: false, given: Given::Fits };
            let r_none = Field { optional: false, given: Given::Nothing };
            let r_bad = Field { optional: false, given: Given::Misfit };
            let o = Field { optional: true, given: Given::Fits };
            let o_none = Field { optional: true, given: Given::Nothing };
            let o_bad = Field { optional: true, given: Given::Misfit };
            &&& spec_filled(Seq::empty()) == Ok::<Seq<usize>, Gap>(Seq::empty())
            &&& spec_filled(seq![r, o]) == Ok::<Seq<usize>, Gap>(
                seq![0usize, 1usize],
            )
            // An optional field with nothing in it is left out.
            &&& spec_filled(seq![o_none, r, o_none, o]) == Ok::<Seq<usize>, Gap>(
                seq![1usize, 3usize],
            )
            &&& spec_filled(seq![o_none]) == Ok::<Seq<usize>, Gap>(
                Seq::empty(),
            )
            // A required one is in the way, and so is what does not fit.
            &&& spec_filled(seq![r_none]) == Err::<Seq<usize>, Gap>(Gap::Missing { field: 0 })
            &&& spec_filled(seq![r, o_none, r_none]) == Err::<Seq<usize>, Gap>(
                Gap::Missing { field: 2 },
            )
            &&& spec_filled(seq![r_bad]) == Err::<Seq<usize>, Gap>(Gap::Misfit { field: 0 })
            &&& spec_filled(seq![r, o_bad]) == Err::<Seq<usize>, Gap>(
                Gap::Misfit { field: 1 },
            )
            // The first of several is named.
            &&& spec_filled(seq![o, r_none, o_bad, r_none]) == Err::<Seq<usize>, Gap>(
                Gap::Missing { field: 1 },
            )
            &&& spec_filled(seq![o_bad, r_none]) == Err::<Seq<usize>, Gap>(Gap::Misfit { field: 0 })
        }),
{
    assert(({
        let r = Field { optional: false, given: Given::Fits };
        let r_none = Field { optional: false, given: Given::Nothing };
        let r_bad = Field { optional: false, given: Given::Misfit };
        let o = Field { optional: true, given: Given::Fits };
        let o_none = Field { optional: true, given: Given::Nothing };
        let o_bad = Field { optional: true, given: Given::Misfit };
        &&& spec_filled(Seq::empty()) == Ok::<Seq<usize>, Gap>(Seq::empty())
        &&& spec_filled(seq![r, o]) == Ok::<Seq<usize>, Gap>(seq![0usize, 1usize])
        &&& spec_filled(seq![o_none, r, o_none, o]) == Ok::<Seq<usize>, Gap>(seq![1usize, 3usize])
        &&& spec_filled(seq![o_none]) == Ok::<Seq<usize>, Gap>(Seq::empty())
        &&& spec_filled(seq![r_none]) == Err::<Seq<usize>, Gap>(Gap::Missing { field: 0 })
        &&& spec_filled(seq![r, o_none, r_none]) == Err::<Seq<usize>, Gap>(
            Gap::Missing { field: 2 },
        )
        &&& spec_filled(seq![r_bad]) == Err::<Seq<usize>, Gap>(Gap::Misfit { field: 0 })
        &&& spec_filled(seq![r, o_bad]) == Err::<Seq<usize>, Gap>(Gap::Misfit { field: 1 })
        &&& spec_filled(seq![o, r_none, o_bad, r_none]) == Err::<Seq<usize>, Gap>(
            Gap::Missing { field: 1 },
        )
        &&& spec_filled(seq![o_bad, r_none]) == Err::<Seq<usize>, Gap>(Gap::Misfit { field: 0 })
    })) by (compute_only);
}

} // verus!
