// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The buttons under a bot's message (D921, MSC4604): which are shown and in
//! which rows, what a press does or why it does nothing, and what a form sends.
//!
//! Component 170 of [verification.md](../../../docs/verification.md),
//! properties BB-1 to BB-12. The shell asks:
//!
//! - [`placed`] once for each content of a message, for the buttons it draws;
//! - [`address_opens`] for a button that opens a link;
//! - [`press`] for each button that is drawn, whenever something it is told
//!   changes, and once more in the account's actor just before a command is
//!   sent;
//! - [`has_form`] for whether the button's label ends in "…";
//! - [`filled`] for which fields of an open form are sent or which one is in the
//!   way, and in the actor for the values that came with a press;
//! - [`reported`] for what the send queue says of a command that was sent.
//!
//! What a bot wrote is a stranger's text and stays in the shell, but for the
//! scheme of an address. The shell gives each ID in a message a number of its
//! own: it hands the numbers out one by one and never hashes, or two buttons
//! could have one number.
use vstd::prelude::*;

use crate::bot_command::{ParameterFacts, kept};
#[cfg(verus_only)]
use crate::bot_command::{lemma_push, lemma_required_is_kept, spec_either, spec_kept, spec_rising};
use crate::egress::LinkFacts;
#[cfg(verus_only)]
use crate::egress::{
    LinkAction, LinkModel, NetworkPolicy, lemma_la7_the_answer_is_a_function_of_the_link,
    spec_link_action,
};
#[cfg(verus_only)]
use crate::network::{
    http, https, lemma_np1_comparison_is_ascii_case_insensitive,
    lemma_np1_words_are_their_ascii_bytes, same_folded,
};
use crate::network::{is_http, is_https, utf8};
use crate::send::PrivacyRead;
#[cfg(verus_only)]
use crate::wrong_account::spec_act_answer;
use crate::wrong_account::{Act, ActAnswer, act_check};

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

/// BB-4 and BB-6. The parameters of a command that are kept, by their places,
/// and none where they cannot be read.
pub closed spec fn spec_fields(parameters: Option<Seq<ParameterFacts>>) -> Option<Seq<usize>> {
    match parameters {
        None => None,
        Some(parameters) => spec_kept(parameters),
    }
}

/// BB-4. Whether a press was made on something else than what stands there now:
/// on another button, from no form on another revision of the message, or from a
/// form with another number of fields.
pub closed spec fn spec_changed(deed: DeedModel, facts: PressFacts) -> bool {
    !facts.same_button || match deed {
        DeedModel::Command { parameters, given, .. } => if given.len() == 0 {
            !facts.same_revision
        } else {
            match spec_fields(parameters) {
                None => false,
                Some(fields) => fields.len() != given.len(),
            }
        },
        _ => !facts.same_revision,
    }
}

/// BB-4 to BB-6. What a press does, by the first question whose answer stands
/// in its way.
pub closed spec fn spec_press(deed: DeedModel, facts: PressFacts) -> Press {
    if deed is Nothing {
        Press::Off(Why::NoAction)
    } else if deed is Unknown {
        Press::Off(Why::UnknownAction)
    } else if facts.audience == (Audience::Named { me: false }) {
        Press::Off(Why::ForOthers)
    } else if facts.pooled {
        Press::Off(Why::Shared)
    } else if !facts.latest || facts.deleted {
        Press::Off(Why::Outdated)
    } else if spec_changed(deed, facts) {
        Press::Off(Why::Changed)
    } else {
        match deed {
            DeedModel::Link { opens } => if opens {
                Press::Open
            } else {
                Press::Off(Why::Address)
            },
            DeedModel::Command { parameters, given, hidden } => if spec_fields(parameters) is None {
                Press::Off(Why::Unreadable)
            } else if !facts.on_server {
                Press::Off(Why::NotOnServer)
            } else if !facts.joined || !facts.may_send || spec_act_answer(
                Act::Message,
                facts.read_only,
            ) is Refused {
                Press::Off(Why::CannotWrite)
            } else if facts.under_way {
                Press::Off(Why::UnderWay)
            } else if spec_filled(parameters->Some_0, given) is Ok {
                Press::Send { hidden }
            } else {
                Press::Form
            },
            _ => Press::Copy,
        }
    }
}

/// BB-7. Whether a form comes before a button's command is sent.
pub closed spec fn spec_has_form(deed: DeedModel) -> bool {
    match deed {
        DeedModel::Command { parameters, .. } => match spec_fields(parameters) {
            Some(fields) => fields.len() != 0,
            None => false,
        },
        _ => false,
    }
}

/// BB-4 to BB-6, for the values below: nothing is in the way of a press.
pub open spec fn spec_all_well() -> PressFacts {
    PressFacts {
        audience: Audience::Everybody,
        pooled: false,
        latest: true,
        deleted: false,
        same_button: true,
        same_revision: true,
        on_server: true,
        joined: true,
        may_send: true,
        read_only: PrivacyRead::Value(false),
        under_way: false,
    }
}

/// BB-4 to BB-6, for the values below: everything is in the way of a press.
pub open spec fn spec_all_wrong() -> PressFacts {
    PressFacts {
        audience: Audience::Named { me: false },
        pooled: true,
        latest: false,
        deleted: true,
        same_button: false,
        same_revision: false,
        on_server: false,
        joined: false,
        may_send: false,
        read_only: PrivacyRead::Value(true),
        under_way: true,
    }
}

/// BB-6 and BB-9, for the values below: a parameter that Kyubi can fill.
pub open spec fn spec_a_parameter(key: u64, optional: bool) -> ParameterFacts {
    ParameterFacts { key, optional, readable: true, default_fits: true, typable: true }
}

/// BB-9 and BB-10. The fields that are sent, or the first that is in the way,
/// by a walk over what stands in them. `fields` are the places of the
/// parameters that they are for.
pub closed spec fn spec_sent(
    parameters: Seq<ParameterFacts>,
    fields: Seq<usize>,
    given: Seq<Given>,
) -> Result<Seq<usize>, Gap>
    decreases given.len(),
{
    if given.len() == 0 {
        Ok(Seq::empty())
    } else {
        let at = (given.len() - 1) as usize;
        match spec_sent(parameters, fields, given.drop_last()) {
            Err(gap) => Err(gap),
            Ok(before) => match given.last() {
                Given::Fits => Ok(before.push(at)),
                Given::Misfit => Err(Gap::Misfit { field: at }),
                Given::Nothing => if parameters[fields[at as int] as int].optional {
                    Ok(before)
                } else {
                    Err(Gap::Missing { field: at })
                },
            },
        }
    }
}

/// BB-9 and BB-10. The fields that are sent, or why the form is not.
pub closed spec fn spec_filled(parameters: Seq<ParameterFacts>, given: Seq<Given>) -> Result<
    Seq<usize>,
    Gap,
> {
    match spec_kept(parameters) {
        None => Err(Gap::NoSuchForm),
        Some(fields) => if fields.len() != given.len() {
            Err(Gap::NoSuchForm)
        } else {
            spec_sent(parameters, fields, given)
        },
    }
}

/// BB-9, in literal terms: there is one entry for each parameter that is kept,
/// and each is a value that fits, or nothing where the parameter is optional.
pub open spec fn spec_is_filled(parameters: Seq<ParameterFacts>, given: Seq<Given>) -> bool {
    spec_kept(parameters) matches Some(fields) && fields.len() == given.len() && forall|k: int|
        0 <= k < given.len() ==> spec_no_gap(parameters, fields, given, k)
}

/// BB-9 and BB-10, in literal terms: the field `k` is not in the way.
pub open spec fn spec_no_gap(
    parameters: Seq<ParameterFacts>,
    fields: Seq<usize>,
    given: Seq<Given>,
    k: int,
) -> bool {
    given[k] is Fits || given[k] is Nothing && parameters[fields[k] as int].optional
}

/// BB-12. What becomes of a command that was sent, by what the queue says.
pub closed spec fn spec_reported(report: Report) -> Stand {
    match report {
        Report::Sent | Report::Gone => Stand::Over,
        Report::Failed { recoverable: false } => Stand::TakeOut,
        _ => Stand::OnItsWay,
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
#[derive(Clone, Copy)]
pub enum Deed<'a> {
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
        /// The parameters in the button's own command, all of them, or none
        /// where one cannot be read at all.
        parameters: Option<&'a [ParameterFacts]>,
        /// What stands in the fields of its form, one for each parameter that
        /// [`kept`] keeps, if this press comes from
        /// an open form. Empty if it does not.
        given: &'a [Given],
        /// Whether it goes out without a message in the room.
        hidden: bool,
    },
}

/// What a button is for, for specifications.
pub ghost enum DeedModel {
    /// [`Deed::Nothing`].
    Nothing,
    /// [`Deed::Unknown`].
    Unknown,
    /// [`Deed::Link`].
    Link {
        /// Whether the address opens.
        opens: bool,
    },
    /// [`Deed::Copy`].
    Copy,
    /// [`Deed::Command`].
    Command {
        /// Its parameters.
        parameters: Option<Seq<ParameterFacts>>,
        /// What stands in the fields.
        given: Seq<Given>,
        /// Whether without a message.
        hidden: bool,
    },
}

impl View for Deed<'_> {
    type V = DeedModel;

    open spec fn view(&self) -> DeedModel {
        match *self {
            Deed::Nothing => DeedModel::Nothing,
            Deed::Unknown => DeedModel::Unknown,
            Deed::Link { opens } => DeedModel::Link { opens },
            Deed::Copy => DeedModel::Copy,
            Deed::Command { parameters, given, hidden } => DeedModel::Command {
                parameters: match parameters {
                    Some(parameters) => Some(parameters@),
                    None => None,
                },
                given: given@,
                hidden,
            },
        }
    }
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
    /// Whether the key pool decrypted its message: another account's client
    /// could read it, and this one's cannot (D46).
    pub pooled: bool,
    /// Whether it is of the latest revision of its message. Never where older
    /// revisions are shown.
    pub latest: bool,
    /// Whether its message was deleted.
    pub deleted: bool,
    /// Whether the button is still the one that was pressed, or that the open
    /// form was opened on: its label, its picture and its action.
    pub same_button: bool,
    /// Whether its message is still of the revision that was drawn when it was
    /// pressed. Not asked of a press from an open form.
    pub same_revision: bool,
    /// Whether its message has an ID that the homeserver gave it.
    pub on_server: bool,
    /// Whether the account is in the room.
    pub joined: bool,
    /// Whether the room lets the account send an event of the type that goes
    /// out: in an encrypted room that is `m.room.encrypted`.
    pub may_send: bool,
    /// What reading `writing.composer.read_only` gave for the place that the event goes
    /// to, the thread included (D350).
    pub read_only: PrivacyRead,
    /// Whether what the last press of this button sent is still on its way, by
    /// [`reported`].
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
    /// Another account's keys opened its message.
    Shared,
    /// It is not of the latest revision of its message, or that was deleted.
    Outdated,
    /// It is no longer what the user saw or filled a form in for.
    Changed,
    /// The address is of a kind that is not opened.
    Address,
    /// The command's parameters cannot be read.
    Unreadable,
    /// The message has not reached the homeserver yet.
    NotOnServer,
    /// The user cannot write here.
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

/// Why a form is not sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Gap {
    /// The values are of no form of this command: its parameters cannot be read,
    /// or it keeps more or fewer of them.
    NoSuchForm,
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

/// What the send queue says of a command that was sent: matrix-sdk 0.20.1's
/// `RoomSendQueueUpdate` for its transaction.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Report {
    /// It is in the queue: `NewLocalEvent`, `ReplacedLocalEvent` or
    /// `RetryEvent`, or it is found there after updates were missed.
    Waits,
    /// `SendError`. The queue has it still, whatever the error was.
    Failed {
        /// The update's `is_recoverable`.
        recoverable: bool,
    },
    /// `SentEvent`: the homeserver took it.
    Sent,
    /// `CancelledLocalEvent`, or it is not found in the queue after updates were
    /// missed.
    Gone,
}

/// How a command that was sent stands.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    /// It may go out yet: its button waits.
    OnItsWay,
    /// It is refused for good. The shell takes it out of the queue and tells the
    /// user. Its button waits until it is out.
    TakeOut,
    /// It is out of the queue: its button can be pressed again.
    Over,
}

/// [`spec_taken`] with a quantifier (BB-1).
proof fn lemma_taken(buttons: Seq<ButtonFacts>, id: u64)
    ensures
        spec_taken(buttons, id) <==> exists|i: int|
            0 <= i < buttons.len() && (#[trigger] buttons[i]).id == Some(id) && (buttons[i].label
                || buttons[i].icon),
    decreases buttons.len(),
{
    if buttons.len() > 0 {
        let less = buttons.drop_last();
        lemma_taken(less, id);
        assert forall|i: int| 0 <= i < less.len() implies #[trigger] buttons[i] == less[i] by {}
    }
}

/// [`spec_rows_hold`] is [`spec_in_rows`] (BB-3).
proof fn lemma_rows_hold(buttons: Seq<ButtonFacts>)
    ensures
        spec_rows_hold(buttons) == spec_in_rows(buttons),
    decreases buttons.len(),
{
    if buttons.len() > 1 {
        let less = buttons.drop_last();
        let n = buttons.len() as int;
        lemma_rows_hold(less);
        assert forall|i: int| 0 <= i < less.len() implies #[trigger] buttons[i] == less[i] by {}
    }
}

/// What could be drawn of the buttons before `upto` does not depend on the last
/// button (BB-1).
proof fn lemma_standing_before(buttons: Seq<ButtonFacts>, upto: int)
    requires
        0 <= upto < buttons.len(),
    ensures
        spec_standing(buttons.drop_last(), upto) == spec_standing(buttons, upto),
        forall|at: int|
            0 <= at < upto ==> spec_stands(buttons.drop_last(), at) == #[trigger] spec_stands(
                buttons,
                at,
            ),
    decreases upto,
{
    let less = buttons.drop_last();
    assert forall|i: int| 0 <= i < less.len() implies #[trigger] buttons[i] == less[i] by {}
    if upto > 0 {
        lemma_standing_before(buttons, upto - 1);
    }
}

/// [`spec_walk`] in literal terms (BB-1 to BB-3).
proof fn lemma_walk(buttons: Seq<ButtonFacts>, rows: bool)
    requires
        buttons.len() <= usize::MAX,
    ensures
        ({
            let (places, more) = spec_walk(buttons, rows);
            &&& more >= 0
            &&& places.len() <= 50
            &&& more > 0 ==> places.len() == 50
            &&& places.len() + more == spec_standing(buttons, buttons.len() as int)
            &&& places.len() + more <= buttons.len()
            &&& forall|k: int|
                0 <= k < places.len() ==> spec_stands(buttons, (#[trigger] places[k]).at as int)
                    && spec_standing(buttons, places[k].at as int) == k && places[k].row <= k
            &&& forall|k: int, l: int|
                0 <= k < l < places.len() ==> (#[trigger] places[k]).at < (#[trigger] places[l]).at
            &&& places.len() > 0 ==> places[0].row == 0
            &&& !rows ==> forall|k: int| 0 <= k < places.len() ==> (#[trigger] places[k]).row == 0
            &&& rows ==> forall|k: int, l: int|
                #![trigger places[k], places[l]]
                0 <= k && l == k + 1 && l < places.len() ==> places[l].row == places[k].row
                    + if buttons[places[l].at as int].row == buttons[places[k].at as int].row {
                    0int
                } else {
                    1int
                }
        }),
    decreases buttons.len(),
{
    if buttons.len() > 0 {
        let less = buttons.drop_last();
        let n = buttons.len() - 1;
        let before = spec_walk(less, rows).0;
        lemma_walk(less, rows);
        lemma_standing_before(buttons, n);
        assert forall|i: int| 0 <= i < n implies #[trigger] buttons[i] == less[i] by {}
        if let Some(id) = buttons.last().id {
            lemma_taken(less, id);
        }
        assert forall|k: int| 0 <= k < before.len() implies spec_stands(
            buttons,
            (#[trigger] before[k]).at as int,
        ) && spec_standing(buttons, before[k].at as int) == k by {
            lemma_standing_before(buttons, before[k].at as int);
        }
    }
}

/// Where every button can be drawn, `upto` of them stand before `upto` (BB-2).
proof fn lemma_all_stand(buttons: Seq<ButtonFacts>, upto: int)
    requires
        0 <= upto <= buttons.len(),
        forall|i: int|
            0 <= i < buttons.len() ==> (#[trigger] buttons[i]).id is Some && buttons[i].label,
        forall|i: int, j: int|
            0 <= i < j < buttons.len() ==> (#[trigger] buttons[i]).id != (#[trigger] buttons[j]).id,
    ensures
        spec_standing(buttons, upto) == upto,
    decreases upto,
{
    if upto > 0 {
        lemma_all_stand(buttons, upto - 1);
    }
}

/// Rows that hold never go down, and none is lower than the first (BB-3).
proof fn lemma_rows_rise(buttons: Seq<ButtonFacts>, i: int, j: int)
    requires
        spec_in_rows(buttons),
        0 <= i <= j < buttons.len(),
    ensures
        buttons[i].row is Some,
        buttons[j].row is Some,
        1 <= buttons[i].row->Some_0 <= buttons[j].row->Some_0,
    decreases j,
{
    if j > 0 {
        lemma_rows_rise(
            buttons,
            if i < j {
                i
            } else {
                j - 1
            },
            j - 1,
        );
    }
}

/// The rows of two buttons that are drawn, against the bot's (BB-3).
proof fn lemma_rows_agree(buttons: Seq<ButtonFacts>, k: int, l: int)
    requires
        buttons.len() <= usize::MAX,
        spec_in_rows(buttons),
        0 <= k <= l < spec_placed(buttons).0.len(),
    ensures
        ({
            let places = spec_placed(buttons).0;
            let one = buttons[places[k].at as int].row->Some_0;
            let other = buttons[places[l].at as int].row->Some_0;
            &&& places[k].row == places[l].row <==> one == other
            &&& places[k].row < places[l].row <==> one < other
            &&& places[l].row < other
        }),
    decreases l,
{
    let places = spec_placed(buttons).0;
    lemma_rows_hold(buttons);
    lemma_walk(buttons, true);
    lemma_rows_rise(buttons, places[l].at as int, places[l].at as int);
    if l > 0 {
        lemma_rows_agree(
            buttons,
            if k < l {
                k
            } else {
                l - 1
            },
            l - 1,
        );
        lemma_rows_rise(buttons, places[l - 1].at as int, places[l].at as int);
        if k < l {
            lemma_rows_rise(buttons, places[k].at as int, places[l - 1].at as int);
        }
    }
}

/// No more parameters are kept than there are (BB-9).
proof fn lemma_kept_are_no_more(parameters: Seq<ParameterFacts>)
    ensures
        spec_kept(parameters) matches Some(fields) ==> fields.len() <= parameters.len(),
    decreases parameters.len(),
{
    if parameters.len() > 0 {
        lemma_kept_are_no_more(parameters.drop_last());
    }
}

/// When a form is sent, with a quantifier (BB-9).
proof fn lemma_sent_or_not(parameters: Seq<ParameterFacts>, fields: Seq<usize>, given: Seq<Given>)
    requires
        given.len() <= usize::MAX,
    ensures
        spec_sent(parameters, fields, given) is Ok <==> forall|k: int|
            0 <= k < given.len() ==> spec_no_gap(parameters, fields, given, k),
    decreases given.len(),
{
    if given.len() > 0 {
        let less = given.drop_last();
        let n = given.len() - 1;
        lemma_sent_or_not(parameters, fields, less);
        assert forall|k: int| 0 <= k < n implies #[trigger] spec_no_gap(
            parameters,
            fields,
            given,
            k,
        ) == spec_no_gap(parameters, fields, less, k) by {}
        if forall|k: int| 0 <= k < given.len() ==> spec_no_gap(parameters, fields, given, k) {
            assert forall|k: int| 0 <= k < n implies spec_no_gap(parameters, fields, less, k) by {
                assert(spec_no_gap(parameters, fields, given, k));
            }
            assert(spec_no_gap(parameters, fields, given, n));
        }
    }
}

/// [`spec_sent`] in literal terms (BB-9 and BB-10).
proof fn lemma_sent(parameters: Seq<ParameterFacts>, fields: Seq<usize>, given: Seq<Given>)
    requires
        given.len() <= usize::MAX,
    ensures
        match spec_sent(parameters, fields, given) {
            Ok(list) => spec_rising(list) && forall|i: usize| #[trigger]
                list.contains(i) <==> i < given.len() && given[i as int] is Fits,
            Err(gap) => {
                let field = match gap {
                    Gap::NoSuchForm => -1,
                    Gap::Missing { field } => field as int,
                    Gap::Misfit { field } => field as int,
                };
                &&& 0 <= field < given.len()
                &&& gap is Missing ==> given[field] is Nothing
                    && !parameters[fields[field] as int].optional
                &&& gap is Misfit ==> given[field] is Misfit
                &&& forall|k: int| 0 <= k < field ==> spec_no_gap(parameters, fields, given, k)
            },
        },
    decreases given.len(),
{
    if given.len() > 0 {
        let less = given.drop_last();
        let n = given.len() - 1;
        lemma_sent(parameters, fields, less);
        lemma_sent_or_not(parameters, fields, less);
        assert forall|k: int| 0 <= k < n implies #[trigger] spec_no_gap(
            parameters,
            fields,
            given,
            k,
        ) == spec_no_gap(parameters, fields, less, k) by {}
        if let Ok(before) = spec_sent(parameters, fields, less) {
            lemma_push(before, n as usize);
        }
    }
}

/// The first field in the way decides (BB-10).
proof fn lemma_sent_stops(
    parameters: Seq<ParameterFacts>,
    fields: Seq<usize>,
    given: Seq<Given>,
    upto: int,
)
    requires
        0 <= upto <= given.len(),
        spec_sent(parameters, fields, given.take(upto)) is Err,
    ensures
        spec_sent(parameters, fields, given) == spec_sent(parameters, fields, given.take(upto)),
    decreases given.len(),
{
    if upto == given.len() {
        assert(given.take(upto) =~= given);
    } else {
        assert(given.drop_last().take(upto) =~= given.take(upto));
        lemma_sent_stops(parameters, fields, given.drop_last(), upto);
    }
}

/// The schemes of BB-8 by their letters.
proof fn lemma_web(scheme: Seq<u8>)
    ensures
        same_folded(scheme, https()) || same_folded(scheme, http()) <==> {
            &&& scheme.len() == 4 || scheme.len() == 5 && spec_either(scheme[4], 0x53, 0x73)
            &&& spec_either(scheme[0], 0x48, 0x68)
            &&& spec_either(scheme[1], 0x54, 0x74)
            &&& spec_either(scheme[2], 0x54, 0x74)
            &&& spec_either(scheme[3], 0x50, 0x70)
        },
{
    lemma_np1_words_are_their_ascii_bytes();
    lemma_np1_comparison_is_ascii_case_insensitive(scheme, https());
    lemma_np1_comparison_is_ascii_case_insensitive(scheme, http());
}

/// Whether a button before `upto` is drawn with this ID (BB-1).
fn taken(buttons: &[ButtonFacts], upto: usize, id: u64) -> (r: bool)
    requires
        upto <= buttons@.len(),
    ensures
        r == spec_taken(buttons@.take(upto as int), id),
{
    let ghost before = buttons@.take(upto as int);
    proof {
        lemma_taken(before, id);
    }
    let mut i: usize = 0;
    while i < upto
        invariant
            i <= upto <= buttons@.len(),
            before == buttons@.take(upto as int),
            spec_taken(before, id) <==> exists|k: int|
                0 <= k < before.len() && (#[trigger] before[k]).id == Some(id) && (before[k].label
                    || before[k].icon),
            forall|k: int|
                0 <= k < i ==> !((#[trigger] before[k]).id == Some(id) && (before[k].label
                    || before[k].icon)),
        decreases upto - i,
    {
        let one = buttons[i];
        assert(before[i as int] == one);
        if one.id == Some(id) && (one.label || one.icon) {
            return true;
        }
        i += 1;
    }
    false
}

/// Whether the bot's rows hold (BB-3).
fn rows_hold(buttons: &[ButtonFacts]) -> (r: bool)
    ensures
        r == spec_in_rows(buttons@),
{
    if buttons.is_empty() {
        return true;
    }
    if buttons[0].row != Some(1) {
        return false;
    }
    let mut i: usize = 1;
    while i < buttons.len()
        invariant
            1 <= i <= buttons@.len(),
            buttons@[0].row == Some(1u64),
            forall|k: int, l: int|
                #![trigger buttons@[k], buttons@[l]]
                0 <= k && l == k + 1 && l < i ==> (buttons@[k].row matches Some(before)
                    && buttons@[l].row matches Some(row) && (row == before || row == before + 1)),
        decreases buttons@.len() - i,
    {
        let follows = match (buttons[i - 1].row, buttons[i].row) {
            (Some(before), Some(row)) => before <= row && row - before <= 1,
            _ => false,
        };
        if !follows {
            return false;
        }
        i += 1;
    }
    true
}

/// How many parameters of a command are kept, or none where they cannot be read
/// (BB-4).
fn fields_of(parameters: Option<&[ParameterFacts]>) -> (r: Option<usize>)
    ensures
        r is Some <==> (parameters matches Some(all) && spec_kept(all@) is Some),
        r matches Some(count) ==> count == spec_kept(parameters->Some_0@)->Some_0.len(),
{
    let list = kept(parameters?)?;
    Some(list.len())
}

/// What stands in the way of every press on a button that has an action, before
/// it is asked what the user saw (BB-4).
fn stopped(facts: PressFacts) -> (r: Option<Why>)
    ensures
        r == if facts.audience == (Audience::Named { me: false }) {
            Some(Why::ForOthers)
        } else if facts.pooled {
            Some(Why::Shared)
        } else if !facts.latest || facts.deleted {
            Some(Why::Outdated)
        } else {
            None
        },
{
    if matches!(facts.audience, Audience::Named { me: false }) {
        Some(Why::ForOthers)
    } else if facts.pooled {
        Some(Why::Shared)
    } else if !facts.latest || facts.deleted {
        Some(Why::Outdated)
    } else {
        None
    }
}

/// What a press on a command does where [`stopped`] finds nothing (BB-4 and
/// BB-6).
fn press_command(
    parameters: Option<&[ParameterFacts]>,
    given: &[Given],
    hidden: bool,
    facts: PressFacts,
) -> (r: Press)
    requires
        facts.audience != (Audience::Named { me: false }),
        !facts.pooled,
        facts.latest,
        !facts.deleted,
    ensures
        r == spec_press(Deed::Command { parameters, given, hidden }@, facts),
{
    let fields = fields_of(parameters);
    let changed = !facts.same_button || if given.is_empty() {
        !facts.same_revision
    } else {
        match fields {
            Some(count) => count != given.len(),
            None => false,
        }
    };
    if changed {
        return Press::Off(Why::Changed);
    }
    let parameters = match parameters {
        Some(parameters) if fields.is_some() => parameters,
        _ => return Press::Off(Why::Unreadable),
    };
    if !facts.on_server {
        Press::Off(Why::NotOnServer)
    } else if !facts.joined || !facts.may_send
        || matches!(
        act_check(Act::Message, facts.read_only),
        ActAnswer::Refused(_)
    ) {
        Press::Off(Why::CannotWrite)
    } else if facts.under_way {
        Press::Off(Why::UnderWay)
    } else if filled(parameters, given).is_ok() {
        Press::Send { hidden }
    } else {
        Press::Form
    }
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
    let rows = rows_hold(buttons);
    proof {
        lemma_rows_hold(buttons@);
        lemma_walk(buttons@, rows);
    }
    let mut list: Vec<Place> = Vec::new();
    let mut more: usize = 0;
    let mut i: usize = 0;
    while i < buttons.len()
        invariant
            i <= buttons@.len(),
            spec_walk(buttons@.take(i as int), rows) == (list@, more as int),
        decreases buttons@.len() - i,
    {
        let one = buttons[i];
        proof {
            assert(buttons@.take(i + 1).drop_last() =~= buttons@.take(i as int));
            lemma_walk(buttons@.take(i as int), rows);
        }
        let drawn = match one.id {
            Some(id) => (one.label || one.icon) && !taken(buttons, i, id),
            None => false,
        };
        if drawn {
            if list.len() >= MOST_BUTTONS {
                more += 1;
            } else {
                let row = if !rows || list.is_empty() {
                    0
                } else {
                    let last = list[list.len() - 1];
                    if buttons[last.at].row == one.row {
                        last.row
                    } else {
                        last.row + 1
                    }
                };
                list.push(Place { at: i, row });
            }
        }
        i += 1;
    }
    proof {
        assert(buttons@.take(i as int) =~= buttons@);
    }
    Placed { buttons: list, more }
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
    proof {
        lemma_web(link@.scheme);
    }
    link.matrix || !link.unc_path && {
        let scheme = utf8(link.scheme.as_str());
        is_https(scheme) || is_http(scheme)
    }
}

/// Says what a press of a button does, or why it does nothing.
///
/// - BB-4: it does nothing for the first of these reasons that holds, in the
///   order of [`Why`]: no action; an action that is not known; for others;
///   opened by another account's keys; not of the latest revision, or deleted;
///   changed; an address that is not opened; parameters that cannot be read;
///   not on the homeserver; no writing here; still on its way.
/// - BB-5: the last three are asked of a command alone.
/// - BB-6: else it opens, asks before copying, sends where [`filled`] takes
///   what is given, or shows the form.
/// - BB-11: no precondition and no panic.
pub fn press(deed: Deed<'_>, facts: PressFacts) -> (r: Press)
    ensures
        r == spec_press(deed@, facts),
        ({
            let known = deed is Link || deed is Copy || deed is Command;
            let mine = known && (facts.audience is Everybody || facts.audience == (Audience::Named {
                me: true,
            }));
            let own = mine && !facts.pooled;
            let current = own && facts.latest && !facts.deleted;
            // From an open form the text of the message is not asked about, and
            // the form must have the fields that the command has now.
            let from_a_form = deed matches Deed::Command { given, .. } && given@.len() > 0;
            let of_another_form = deed matches Deed::Command {
                parameters: Some(parameters),
                given,
                ..
            } && given@.len() > 0 && (spec_kept(parameters@) matches Some(fields) && fields.len()
                != given@.len());
            let same = facts.same_button && (facts.same_revision || from_a_form)
                && !of_another_form;
            let as_seen = current && same;
            let readable = as_seen && (deed matches Deed::Command {
                parameters: Some(parameters),
                ..
            } && spec_kept(parameters@) is Some);
            let writable = facts.joined && facts.may_send && (facts.read_only == PrivacyRead::Value(
                false,
            ) || facts.read_only is Absent);
            let free = readable && facts.on_server && writable && !facts.under_way;
            let ready = deed matches Deed::Command { parameters: Some(parameters), given, .. }
                && spec_is_filled(parameters@, given@);
            // BB-4. In plain terms: exactly when each reason is said.
            &&& r == Press::Off(Why::NoAction) <==> deed is Nothing
            &&& r == Press::Off(Why::UnknownAction) <==> deed is Unknown
            &&& r == Press::Off(Why::ForOthers) <==> known && !mine
            &&& r == Press::Off(Why::Shared) <==> mine && facts.pooled
            &&& r == Press::Off(Why::Outdated) <==> own && !current
            &&& r == Press::Off(Why::Changed) <==> current && !same
            &&& r == Press::Off(Why::Address) <==> as_seen && deed == (Deed::Link { opens: false })
            &&& r == Press::Off(Why::Unreadable) <==> as_seen && deed is Command && !readable
            &&& r == Press::Off(Why::NotOnServer) <==> readable && !facts.on_server
            &&& r == Press::Off(Why::CannotWrite) <==> readable && facts.on_server && !writable
            &&& r == Press::Off(Why::UnderWay) <==> readable && facts.on_server && writable
                && facts.under_way
            // BB-5 and BB-6. In plain terms: exactly when each thing is done.
            &&& r is Open <==> as_seen && deed == (Deed::Link { opens: true })
            &&& r is Copy <==> as_seen && deed is Copy
            &&& r is Form <==> free && !ready
            &&& r is Send <==> free && ready
            &&& r matches Press::Send { hidden } ==> (deed matches Deed::Command {
                hidden: asked,
                ..
            } && hidden == asked)
        }),
{
    match deed {
        Deed::Nothing => return Press::Off(Why::NoAction),
        Deed::Unknown => return Press::Off(Why::UnknownAction),
        Deed::Link { .. } | Deed::Copy | Deed::Command { .. } => {},
    }
    if let Some(why) = stopped(facts) {
        return Press::Off(why);
    }
    if let Deed::Command { parameters, given, hidden } = deed {
        proof {
            assert(given@.len() == given.len());
            if let Some(all) = parameters {
                if let Some(fields) = spec_kept(all@) {
                    lemma_sent_or_not(all@, fields, given@);
                }
            }
        }
        return press_command(parameters, given, hidden, facts);
    }
    if !facts.same_button || !facts.same_revision {
        return Press::Off(Why::Changed);
    }
    match deed {
        Deed::Link { opens: true } => Press::Open,
        Deed::Link { opens: false } => Press::Off(Why::Address),
        _ => Press::Copy,
    }
}

/// Says whether a form comes before the command of a button is sent, also where
/// a press does nothing now: its label ends in "…".
///
/// BB-7: exactly where the command keeps a parameter. BB-11: no precondition and
/// no panic.
pub fn has_form(deed: Deed<'_>) -> (r: bool)
    ensures
        r == spec_has_form(deed@),
        // BB-7. In plain terms.
        r <==> (deed matches Deed::Command { parameters: Some(parameters), .. } && (spec_kept(
            parameters@,
        ) matches Some(fields) && fields.len() > 0)),
{
    match deed {
        Deed::Command { parameters, .. } => match fields_of(parameters) {
            Some(count) => count > 0,
            None => false,
        },
        _ => false,
    }
}

/// Says which fields of a command's form are sent, by their places among the
/// fields, or why it is not sent. `parameters` are the command's, all of them,
/// and `given` has one entry for each that
/// [`kept`] keeps, in its order.
///
/// - BB-9: it is sent if every field has a value that fits, or has none and its
///   parameter is optional. Those with a value are sent, in their order.
/// - BB-10: else it is said that there is no such form, or the first field in
///   the way is named, with what is wrong.
/// - BB-11: no precondition and no panic.
///
/// # Errors
///
/// [`Gap::NoSuchForm`], or the first field in the way.
pub fn filled(parameters: &[ParameterFacts], given: &[Given]) -> (r: Result<Vec<usize>, Gap>)
    ensures
        r matches Ok(list) ==> spec_filled(parameters@, given@) == Ok::<Seq<usize>, Gap>(list@),
        r matches Err(gap) ==> spec_filled(parameters@, given@) == Err::<Seq<usize>, Gap>(gap),
        // BB-9. In plain terms.
        r is Ok <==> spec_is_filled(parameters@, given@),
        r matches Ok(list) ==> spec_rising(list@) && forall|i: usize| #[trigger]
            list@.contains(i) <==> i < given@.len() && given@[i as int] is Fits,
        // BB-10. In plain terms.
        r == Err::<Vec<usize>, Gap>(Gap::NoSuchForm) <==> !(spec_kept(parameters@) matches Some(
            fields,
        ) && fields.len() == given@.len()),
        r matches Err(Gap::Missing { field }) ==> field < given@.len()
            && given@[field as int] is Nothing && !parameters@[spec_kept(
            parameters@,
        )->Some_0[field as int] as int].optional,
        r matches Err(Gap::Misfit { field }) ==> field < given@.len()
            && given@[field as int] is Misfit,
        r matches Err(gap) ==> forall|k: int|
            0 <= k < (match gap {
                Gap::NoSuchForm => 0,
                Gap::Missing { field } => field as int,
                Gap::Misfit { field } => field as int,
            }) ==> spec_no_gap(parameters@, spec_kept(parameters@)->Some_0, given@, k),
{
    let Some(fields) = kept(parameters) else {
        return Err(Gap::NoSuchForm);
    };
    if fields.len() != given.len() {
        return Err(Gap::NoSuchForm);
    }
    let mut list: Vec<usize> = Vec::new();
    let mut i: usize = 0;
    while i < given.len()
        invariant
            i <= given@.len(),
            spec_kept(parameters@) == Some(fields@),
            fields@.len() == given@.len(),
            forall|k: usize| #[trigger] fields@.contains(k) ==> k < parameters@.len(),
            spec_sent(parameters@, fields@, given@.take(i as int)) == Ok::<Seq<usize>, Gap>(list@),
        decreases given@.len() - i,
    {
        proof {
            assert(given@.take(i + 1).drop_last() =~= given@.take(i as int));
            assert(fields@.contains(fields@[i as int]));
        }
        let gap = match given[i] {
            Given::Fits => {
                list.push(i);
                None
            },
            Given::Misfit => Some(Gap::Misfit { field: i }),
            Given::Nothing => if parameters[fields[i]].optional {
                None
            } else {
                Some(Gap::Missing { field: i })
            },
        };
        if let Some(gap) = gap {
            proof {
                lemma_sent_stops(parameters@, fields@, given@, i + 1);
                lemma_sent(parameters@, fields@, given@);
                lemma_sent_or_not(parameters@, fields@, given@);
            }
            return Err(gap);
        }
        i += 1;
    }
    proof {
        assert(given@.take(i as int) =~= given@);
        lemma_sent(parameters@, fields@, given@);
        lemma_sent_or_not(parameters@, fields@, given@);
    }
    Ok(list)
}

/// Says how a command that a button sent stands, by what the send queue reports
/// of it.
///
/// BB-12: it is over once it was sent or is gone from the queue. A failure ends
/// nothing, as the queue has it still: one that may pass leaves it on its way,
/// and one that does not says to take it out. BB-11: no precondition and no
/// panic.
pub fn reported(report: Report) -> (r: Stand)
    ensures
        r == spec_reported(report),
        // BB-12. In plain terms: exactly when each is said.
        r is OnItsWay <==> report is Waits || report == (Report::Failed { recoverable: true }),
        r is TakeOut <==> report == (Report::Failed { recoverable: false }),
        r is Over <==> report is Sent || report is Gone,
{
    match report {
        Report::Sent | Report::Gone => Stand::Over,
        Report::Failed { recoverable: false } => Stand::TakeOut,
        Report::Waits | Report::Failed { recoverable: true } => Stand::OnItsWay,
    }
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
            &&& spec_placed(seq![nameless, nameless]) == (
                Seq::<Place>::empty(),
                0int,
            )
            // One with a picture alone holds its ID against a later one too.
            &&& spec_placed(seq![ButtonFacts { id: Some(1), ..picture }, one]) == (
                seq![Place { at: 0, row: 0 }],
                0int,
            )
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
        &&& spec_placed(seq![nameless, nameless]) == (
            Seq::<Place>::empty(),
            0int,
        )
        // One with a picture alone holds its ID against a later one too.
        &&& spec_placed(seq![ButtonFacts { id: Some(1), ..picture }, one]) == (
            seq![Place { at: 0, row: 0 }],
            0int,
        )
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
    lemma_walk(buttons, spec_rows_hold(buttons));
    lemma_all_stand(buttons, buttons.len() as int);
    let places = spec_placed(buttons).0;
    assert forall|k: int| 0 <= k < places.len() implies (#[trigger] places[k]).at == k by {
        lemma_all_stand(buttons, places[k].at as int);
    }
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
            // So does the later of two with one ID.
            &&& spec_placed(
                seq![
                    a,
                    ButtonFacts { row: Some(2), ..b },
                    ButtonFacts { row: None, ..a },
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
        &&& spec_placed(
            seq![
                a,
                ButtonFacts { row: Some(2), ..b },
                ButtonFacts { row: None, ..a },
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
    lemma_rows_agree(buttons, k, l);
}

/// BB-4 and BB-6, in values: the order of the reasons. Everything is in the way
/// of a press, and one thing after another is mended.
pub proof fn lemma_bb4_the_order_of_the_reasons_in_values()
    ensures
        ({
            let f0 = spec_all_wrong();
            let f1 = PressFacts { audience: Audience::Named { me: true }, ..f0 };
            let f2 = PressFacts { pooled: false, ..f1 };
            let f3 = PressFacts { latest: true, ..f2 };
            let f4 = PressFacts { deleted: false, ..f3 };
            let f5 = PressFacts { same_button: true, ..f4 };
            let f6 = PressFacts { same_revision: true, ..f5 };
            let f7 = PressFacts { on_server: true, ..f6 };
            let f8 = PressFacts { joined: true, ..f7 };
            let f9 = PressFacts { may_send: true, ..f8 };
            let f10 = PressFacts { read_only: PrivacyRead::Value(false), ..f9 };
            let f11 = PressFacts { under_way: false, ..f10 };
            let two = Some(seq![spec_a_parameter(1, false), spec_a_parameter(2, true)]);
            let none = Seq::<Given>::empty();
            let both = seq![Given::Fits, Given::Fits];
            let unread = DeedModel::Command { parameters: None, given: none, hidden: true };
            let ask = DeedModel::Command { parameters: two, given: none, hidden: true };
            let done = DeedModel::Command { parameters: two, given: both, hidden: true };
            let bad = DeedModel::Link { opens: false };
            let good = DeedModel::Link { opens: true };
            // Whatever stands around it.
            &&& spec_press(DeedModel::Nothing, f0) == Press::Off(Why::NoAction)
            &&& spec_press(DeedModel::Nothing, f11) == Press::Off(Why::NoAction)
            &&& spec_press(DeedModel::Unknown, f0) == Press::Off(Why::UnknownAction)
            &&& spec_press(DeedModel::Unknown, f11) == Press::Off(
                Why::UnknownAction,
            )
            // A command.
            &&& spec_press(unread, f0) == Press::Off(Why::ForOthers)
            &&& spec_press(unread, f1) == Press::Off(Why::Shared)
            &&& spec_press(unread, f2) == Press::Off(Why::Outdated)
            &&& spec_press(unread, f3) == Press::Off(Why::Outdated)
            &&& spec_press(unread, f4) == Press::Off(Why::Changed)
            &&& spec_press(unread, f5) == Press::Off(Why::Changed)
            &&& spec_press(unread, f6) == Press::Off(Why::Unreadable)
            &&& spec_press(unread, f11) == Press::Off(Why::Unreadable)
            &&& spec_press(ask, f5) == Press::Off(Why::Changed)
            &&& spec_press(ask, f6) == Press::Off(Why::NotOnServer)
            &&& spec_press(ask, f7) == Press::Off(Why::CannotWrite)
            &&& spec_press(ask, f8) == Press::Off(Why::CannotWrite)
            &&& spec_press(ask, f9) == Press::Off(Why::CannotWrite)
            &&& spec_press(ask, f10) == Press::Off(Why::UnderWay)
            &&& spec_press(ask, f11)
                == Press::Form
            // From a form, which does not ask about the text of the message.
            &&& spec_press(done, f1) == Press::Off(Why::Shared)
            &&& spec_press(done, f3) == Press::Off(Why::Outdated)
            &&& spec_press(done, f4) == Press::Off(Why::Changed)
            &&& spec_press(done, f5) == Press::Off(Why::NotOnServer)
            &&& spec_press(done, f9) == Press::Off(Why::CannotWrite)
            &&& spec_press(done, f10) == Press::Off(Why::UnderWay)
            &&& spec_press(done, f11) == Press::Send {
                hidden: true,
            }
            // A link and a copy, of which the room is not asked.
            &&& spec_press(bad, f0) == Press::Off(Why::ForOthers)
            &&& spec_press(bad, f1) == Press::Off(Why::Shared)
            &&& spec_press(bad, f2) == Press::Off(Why::Outdated)
            &&& spec_press(bad, f3) == Press::Off(Why::Outdated)
            &&& spec_press(bad, f4) == Press::Off(Why::Changed)
            &&& spec_press(bad, f5) == Press::Off(Why::Changed)
            &&& spec_press(bad, f6) == Press::Off(Why::Address)
            &&& spec_press(good, f5) == Press::Off(Why::Changed)
            &&& spec_press(good, f6) == Press::Open
            &&& spec_press(DeedModel::Copy, f0) == Press::Off(Why::ForOthers)
            &&& spec_press(DeedModel::Copy, f1) == Press::Off(Why::Shared)
            &&& spec_press(DeedModel::Copy, f3) == Press::Off(Why::Outdated)
            &&& spec_press(DeedModel::Copy, f5) == Press::Off(Why::Changed)
            &&& spec_press(DeedModel::Copy, f6) == Press::Copy
        }),
{
    assert(({
        let f0 = spec_all_wrong();
        let f1 = PressFacts { audience: Audience::Named { me: true }, ..f0 };
        let f2 = PressFacts { pooled: false, ..f1 };
        let f3 = PressFacts { latest: true, ..f2 };
        let f4 = PressFacts { deleted: false, ..f3 };
        let f5 = PressFacts { same_button: true, ..f4 };
        let f6 = PressFacts { same_revision: true, ..f5 };
        let f7 = PressFacts { on_server: true, ..f6 };
        let f8 = PressFacts { joined: true, ..f7 };
        let f9 = PressFacts { may_send: true, ..f8 };
        let f10 = PressFacts { read_only: PrivacyRead::Value(false), ..f9 };
        let f11 = PressFacts { under_way: false, ..f10 };
        let two = Some(seq![spec_a_parameter(1, false), spec_a_parameter(2, true)]);
        let none = Seq::<Given>::empty();
        let both = seq![Given::Fits, Given::Fits];
        let unread = DeedModel::Command { parameters: None, given: none, hidden: true };
        let ask = DeedModel::Command { parameters: two, given: none, hidden: true };
        let done = DeedModel::Command { parameters: two, given: both, hidden: true };
        let bad = DeedModel::Link { opens: false };
        let good = DeedModel::Link { opens: true };
        &&& spec_press(DeedModel::Nothing, f0) == Press::Off(Why::NoAction)
        &&& spec_press(DeedModel::Nothing, f11) == Press::Off(Why::NoAction)
        &&& spec_press(DeedModel::Unknown, f0) == Press::Off(Why::UnknownAction)
        &&& spec_press(DeedModel::Unknown, f11) == Press::Off(Why::UnknownAction)
        &&& spec_press(unread, f0) == Press::Off(Why::ForOthers)
        &&& spec_press(unread, f1) == Press::Off(Why::Shared)
        &&& spec_press(unread, f2) == Press::Off(Why::Outdated)
        &&& spec_press(unread, f3) == Press::Off(Why::Outdated)
        &&& spec_press(unread, f4) == Press::Off(Why::Changed)
        &&& spec_press(unread, f5) == Press::Off(Why::Changed)
        &&& spec_press(unread, f6) == Press::Off(Why::Unreadable)
        &&& spec_press(unread, f11) == Press::Off(Why::Unreadable)
        &&& spec_press(ask, f5) == Press::Off(Why::Changed)
        &&& spec_press(ask, f6) == Press::Off(Why::NotOnServer)
        &&& spec_press(ask, f7) == Press::Off(Why::CannotWrite)
        &&& spec_press(ask, f8) == Press::Off(Why::CannotWrite)
        &&& spec_press(ask, f9) == Press::Off(Why::CannotWrite)
        &&& spec_press(ask, f10) == Press::Off(Why::UnderWay)
        &&& spec_press(ask, f11) == Press::Form
        &&& spec_press(done, f1) == Press::Off(Why::Shared)
        &&& spec_press(done, f3) == Press::Off(Why::Outdated)
        &&& spec_press(done, f4) == Press::Off(Why::Changed)
        &&& spec_press(done, f5) == Press::Off(Why::NotOnServer)
        &&& spec_press(done, f9) == Press::Off(Why::CannotWrite)
        &&& spec_press(done, f10) == Press::Off(Why::UnderWay)
        &&& spec_press(done, f11) == Press::Send { hidden: true }
        &&& spec_press(bad, f0) == Press::Off(Why::ForOthers)
        &&& spec_press(bad, f1) == Press::Off(Why::Shared)
        &&& spec_press(bad, f2) == Press::Off(Why::Outdated)
        &&& spec_press(bad, f3) == Press::Off(Why::Outdated)
        &&& spec_press(bad, f4) == Press::Off(Why::Changed)
        &&& spec_press(bad, f5) == Press::Off(Why::Changed)
        &&& spec_press(bad, f6) == Press::Off(Why::Address)
        &&& spec_press(good, f5) == Press::Off(Why::Changed)
        &&& spec_press(good, f6) == Press::Open
        &&& spec_press(DeedModel::Copy, f0) == Press::Off(Why::ForOthers)
        &&& spec_press(DeedModel::Copy, f1) == Press::Off(Why::Shared)
        &&& spec_press(DeedModel::Copy, f3) == Press::Off(Why::Outdated)
        &&& spec_press(DeedModel::Copy, f5) == Press::Off(Why::Changed)
        &&& spec_press(DeedModel::Copy, f6) == Press::Copy
    })) by (compute_only);
}

/// BB-4 and BB-5, in values: each thing alone that is in the way of a press.
pub proof fn lemma_bb4_each_reason_alone_in_values()
    ensures
        ({
            let well = spec_all_well();
            let one = Some(seq![spec_a_parameter(1, false)]);
            let send = DeedModel::Command {
                parameters: Some(Seq::<ParameterFacts>::empty()),
                given: Seq::<Given>::empty(),
                hidden: false,
            };
            let form = DeedModel::Command {
                parameters: one,
                given: seq![Given::Fits],
                hidden: false,
            };
            let link = DeedModel::Link { opens: true };
            // A command without parameters.
            &&& spec_press(send, PressFacts { audience: Audience::Named { me: false }, ..well })
                == Press::Off(Why::ForOthers)
            &&& spec_press(send, PressFacts { pooled: true, ..well }) == Press::Off(Why::Shared)
            &&& spec_press(send, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(send, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(send, PressFacts { same_button: false, ..well }) == Press::Off(
                Why::Changed,
            )
            &&& spec_press(send, PressFacts { same_revision: false, ..well }) == Press::Off(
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
            &&& spec_press(send, PressFacts { read_only: PrivacyRead::Value(true), ..well })
                == Press::Off(Why::CannotWrite)
            &&& spec_press(send, PressFacts { read_only: PrivacyRead::Failed, ..well })
                == Press::Off(Why::CannotWrite)
            &&& spec_press(send, PressFacts { read_only: PrivacyRead::Absent, ..well })
                == Press::Send { hidden: false }
            &&& spec_press(send, PressFacts { under_way: true, ..well }) == Press::Off(
                Why::UnderWay,
            )
            // One whose form was filled in.
            &&& spec_press(form, PressFacts { audience: Audience::Named { me: false }, ..well })
                == Press::Off(Why::ForOthers)
            &&& spec_press(form, PressFacts { pooled: true, ..well }) == Press::Off(Why::Shared)
            &&& spec_press(form, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(form, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(form, PressFacts { same_button: false, ..well }) == Press::Off(
                Why::Changed,
            )
            &&& spec_press(form, PressFacts { same_revision: false, ..well }) == Press::Send {
                hidden: false,
            }
            &&& spec_press(form, PressFacts { on_server: false, ..well }) == Press::Off(
                Why::NotOnServer,
            )
            &&& spec_press(form, PressFacts { joined: false, ..well }) == Press::Off(
                Why::CannotWrite,
            )
            &&& spec_press(form, PressFacts { may_send: false, ..well }) == Press::Off(
                Why::CannotWrite,
            )
            &&& spec_press(form, PressFacts { read_only: PrivacyRead::Value(true), ..well })
                == Press::Off(Why::CannotWrite)
            &&& spec_press(form, PressFacts { read_only: PrivacyRead::Failed, ..well })
                == Press::Off(Why::CannotWrite)
            &&& spec_press(form, PressFacts { read_only: PrivacyRead::Absent, ..well })
                == Press::Send { hidden: false }
            &&& spec_press(form, PressFacts { under_way: true, ..well }) == Press::Off(
                Why::UnderWay,
            )
            // A link.
            &&& spec_press(link, PressFacts { audience: Audience::Named { me: false }, ..well })
                == Press::Off(Why::ForOthers)
            &&& spec_press(link, PressFacts { pooled: true, ..well }) == Press::Off(Why::Shared)
            &&& spec_press(link, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(link, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
            &&& spec_press(link, PressFacts { same_button: false, ..well }) == Press::Off(
                Why::Changed,
            )
            &&& spec_press(link, PressFacts { same_revision: false, ..well }) == Press::Off(
                Why::Changed,
            )
            &&& spec_press(link, PressFacts { on_server: false, ..well }) == Press::Open
            &&& spec_press(link, PressFacts { joined: false, ..well }) == Press::Open
            &&& spec_press(link, PressFacts { may_send: false, ..well }) == Press::Open
            &&& spec_press(link, PressFacts { read_only: PrivacyRead::Value(true), ..well })
                == Press::Open
            &&& spec_press(link, PressFacts { read_only: PrivacyRead::Failed, ..well })
                == Press::Open
            &&& spec_press(link, PressFacts { read_only: PrivacyRead::Absent, ..well })
                == Press::Open
            &&& spec_press(link, PressFacts { under_way: true, ..well })
                == Press::Open
            // A copy.
            &&& spec_press(
                DeedModel::Copy,
                PressFacts { audience: Audience::Named { me: false }, ..well },
            ) == Press::Off(Why::ForOthers)
            &&& spec_press(DeedModel::Copy, PressFacts { pooled: true, ..well }) == Press::Off(
                Why::Shared,
            )
            &&& spec_press(DeedModel::Copy, PressFacts { latest: false, ..well }) == Press::Off(
                Why::Outdated,
            )
            &&& spec_press(DeedModel::Copy, PressFacts { deleted: true, ..well }) == Press::Off(
                Why::Outdated,
            )
            &&& spec_press(DeedModel::Copy, PressFacts { same_button: false, ..well })
                == Press::Off(Why::Changed)
            &&& spec_press(DeedModel::Copy, PressFacts { same_revision: false, ..well })
                == Press::Off(Why::Changed)
            &&& spec_press(DeedModel::Copy, PressFacts { on_server: false, ..well }) == Press::Copy
            &&& spec_press(DeedModel::Copy, PressFacts { joined: false, ..well }) == Press::Copy
            &&& spec_press(DeedModel::Copy, PressFacts { may_send: false, ..well }) == Press::Copy
            &&& spec_press(
                DeedModel::Copy,
                PressFacts { read_only: PrivacyRead::Value(true), ..well },
            ) == Press::Copy
            &&& spec_press(DeedModel::Copy, PressFacts { read_only: PrivacyRead::Failed, ..well })
                == Press::Copy
            &&& spec_press(DeedModel::Copy, PressFacts { read_only: PrivacyRead::Absent, ..well })
                == Press::Copy
            &&& spec_press(DeedModel::Copy, PressFacts { under_way: true, ..well }) == Press::Copy
        }),
{
    assert(({
        let well = spec_all_well();
        let one = Some(seq![spec_a_parameter(1, false)]);
        let send = DeedModel::Command {
            parameters: Some(Seq::<ParameterFacts>::empty()),
            given: Seq::<Given>::empty(),
            hidden: false,
        };
        let form = DeedModel::Command { parameters: one, given: seq![Given::Fits], hidden: false };
        let link = DeedModel::Link { opens: true };
        &&& spec_press(send, PressFacts { audience: Audience::Named { me: false }, ..well })
            == Press::Off(Why::ForOthers)
        &&& spec_press(send, PressFacts { pooled: true, ..well }) == Press::Off(Why::Shared)
        &&& spec_press(send, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(send, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(send, PressFacts { same_button: false, ..well }) == Press::Off(Why::Changed)
        &&& spec_press(send, PressFacts { same_revision: false, ..well }) == Press::Off(
            Why::Changed,
        )
        &&& spec_press(send, PressFacts { on_server: false, ..well }) == Press::Off(
            Why::NotOnServer,
        )
        &&& spec_press(send, PressFacts { joined: false, ..well }) == Press::Off(Why::CannotWrite)
        &&& spec_press(send, PressFacts { may_send: false, ..well }) == Press::Off(Why::CannotWrite)
        &&& spec_press(send, PressFacts { read_only: PrivacyRead::Value(true), ..well })
            == Press::Off(Why::CannotWrite)
        &&& spec_press(send, PressFacts { read_only: PrivacyRead::Failed, ..well }) == Press::Off(
            Why::CannotWrite,
        )
        &&& spec_press(send, PressFacts { read_only: PrivacyRead::Absent, ..well }) == Press::Send {
            hidden: false,
        }
        &&& spec_press(send, PressFacts { under_way: true, ..well }) == Press::Off(Why::UnderWay)
        &&& spec_press(form, PressFacts { audience: Audience::Named { me: false }, ..well })
            == Press::Off(Why::ForOthers)
        &&& spec_press(form, PressFacts { pooled: true, ..well }) == Press::Off(Why::Shared)
        &&& spec_press(form, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(form, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(form, PressFacts { same_button: false, ..well }) == Press::Off(Why::Changed)
        &&& spec_press(form, PressFacts { same_revision: false, ..well }) == Press::Send {
            hidden: false,
        }
        &&& spec_press(form, PressFacts { on_server: false, ..well }) == Press::Off(
            Why::NotOnServer,
        )
        &&& spec_press(form, PressFacts { joined: false, ..well }) == Press::Off(Why::CannotWrite)
        &&& spec_press(form, PressFacts { may_send: false, ..well }) == Press::Off(Why::CannotWrite)
        &&& spec_press(form, PressFacts { read_only: PrivacyRead::Value(true), ..well })
            == Press::Off(Why::CannotWrite)
        &&& spec_press(form, PressFacts { read_only: PrivacyRead::Failed, ..well }) == Press::Off(
            Why::CannotWrite,
        )
        &&& spec_press(form, PressFacts { read_only: PrivacyRead::Absent, ..well }) == Press::Send {
            hidden: false,
        }
        &&& spec_press(form, PressFacts { under_way: true, ..well }) == Press::Off(Why::UnderWay)
        &&& spec_press(link, PressFacts { audience: Audience::Named { me: false }, ..well })
            == Press::Off(Why::ForOthers)
        &&& spec_press(link, PressFacts { pooled: true, ..well }) == Press::Off(Why::Shared)
        &&& spec_press(link, PressFacts { latest: false, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(link, PressFacts { deleted: true, ..well }) == Press::Off(Why::Outdated)
        &&& spec_press(link, PressFacts { same_button: false, ..well }) == Press::Off(Why::Changed)
        &&& spec_press(link, PressFacts { same_revision: false, ..well }) == Press::Off(
            Why::Changed,
        )
        &&& spec_press(link, PressFacts { on_server: false, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { joined: false, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { may_send: false, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { read_only: PrivacyRead::Value(true), ..well })
            == Press::Open
        &&& spec_press(link, PressFacts { read_only: PrivacyRead::Failed, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { read_only: PrivacyRead::Absent, ..well }) == Press::Open
        &&& spec_press(link, PressFacts { under_way: true, ..well }) == Press::Open
        &&& spec_press(
            DeedModel::Copy,
            PressFacts { audience: Audience::Named { me: false }, ..well },
        ) == Press::Off(Why::ForOthers)
        &&& spec_press(DeedModel::Copy, PressFacts { pooled: true, ..well }) == Press::Off(
            Why::Shared,
        )
        &&& spec_press(DeedModel::Copy, PressFacts { latest: false, ..well }) == Press::Off(
            Why::Outdated,
        )
        &&& spec_press(DeedModel::Copy, PressFacts { deleted: true, ..well }) == Press::Off(
            Why::Outdated,
        )
        &&& spec_press(DeedModel::Copy, PressFacts { same_button: false, ..well }) == Press::Off(
            Why::Changed,
        )
        &&& spec_press(DeedModel::Copy, PressFacts { same_revision: false, ..well }) == Press::Off(
            Why::Changed,
        )
        &&& spec_press(DeedModel::Copy, PressFacts { on_server: false, ..well }) == Press::Copy
        &&& spec_press(DeedModel::Copy, PressFacts { joined: false, ..well }) == Press::Copy
        &&& spec_press(DeedModel::Copy, PressFacts { may_send: false, ..well }) == Press::Copy
        &&& spec_press(DeedModel::Copy, PressFacts { read_only: PrivacyRead::Value(true), ..well })
            == Press::Copy
        &&& spec_press(DeedModel::Copy, PressFacts { read_only: PrivacyRead::Failed, ..well })
            == Press::Copy
        &&& spec_press(DeedModel::Copy, PressFacts { read_only: PrivacyRead::Absent, ..well })
            == Press::Copy
        &&& spec_press(DeedModel::Copy, PressFacts { under_way: true, ..well }) == Press::Copy
    })) by (compute_only);
}

/// BB-4, BB-6 and BB-7, in values: what a command does by its parameters and by
/// what was given, and what its label says.
pub proof fn lemma_bb6_commands_in_values()
    ensures
        ({
            let well = spec_all_well();
            let needed = spec_a_parameter(1, false);
            let spare = spec_a_parameter(2, true);
            let odd = ParameterFacts { readable: false, ..spec_a_parameter(3, true) };
            let none = Seq::<Given>::empty();
            let fits = seq![Given::Fits];
            let seen = |parameters: Seq<ParameterFacts>, given: Seq<Given>|
                DeedModel::Command { parameters: Some(parameters), given, hidden: false };
            let hidden = |parameters: Seq<ParameterFacts>, given: Seq<Given>|
                DeedModel::Command { parameters: Some(parameters), given, hidden: true };
            let unread = DeedModel::Command { parameters: None, given: fits, hidden: false };
            // Without a parameter it is sent, and with one it is asked for.
            &&& spec_press(seen(Seq::empty(), none), well) == Press::Send { hidden: false }
            &&& spec_press(hidden(Seq::empty(), none), well) == Press::Send { hidden: true }
            &&& spec_press(seen(seq![needed], none), well) == Press::Form
            &&& spec_press(hidden(seq![needed], none), well) == Press::Form
            &&& spec_press(seen(seq![spare], none), well)
                == Press::Form
            // One that Kyubi leaves out is not asked for.
            &&& spec_press(seen(seq![odd], none), well) == Press::Send {
                hidden: false,
            }
            // Once the form is filled in it is sent.
            &&& spec_press(seen(seq![needed], fits), well) == Press::Send { hidden: false }
            &&& spec_press(hidden(seq![needed, spare], seq![Given::Fits, Given::Nothing]), well)
                == Press::Send { hidden: true }
            // And not before.
            &&& spec_press(seen(seq![needed], seq![Given::Nothing]), well) == Press::Form
            &&& spec_press(seen(seq![needed], seq![Given::Misfit]), well) == Press::Form
            &&& spec_press(seen(seq![needed, spare], seq![Given::Fits, Given::Misfit]), well)
                == Press::Form
            // A form of another command is not this one's.
            &&& spec_press(seen(seq![needed, spare], fits), well) == Press::Off(Why::Changed)
            &&& spec_press(seen(Seq::empty(), fits), well) == Press::Off(
                Why::Changed,
            )
            // A form that is filled in mends no parameters.
            &&& spec_press(unread, well) == Press::Off(Why::Unreadable)
            &&& spec_press(seen(seq![needed, needed], fits), well) == Press::Off(
                Why::Unreadable,
            )
            // For the user by name, as for everybody.
            &&& spec_press(
                DeedModel::Copy,
                PressFacts { audience: Audience::Named { me: true }, ..well },
            ) == Press::Copy
            // The label.
            &&& spec_has_form(seen(seq![needed], none))
            &&& spec_has_form(hidden(seq![needed, spare], fits))
            &&& spec_has_form(seen(seq![spare], none))
            &&& !spec_has_form(seen(seq![odd], none))
            &&& !spec_has_form(hidden(Seq::empty(), none))
            &&& !spec_has_form(seen(seq![needed, needed], none))
            &&& !spec_has_form(unread)
            &&& !spec_has_form(DeedModel::Link { opens: true })
            &&& !spec_has_form(DeedModel::Copy)
            &&& !spec_has_form(DeedModel::Nothing)
            &&& !spec_has_form(DeedModel::Unknown)
        }),
{
    assert(({
        let well = spec_all_well();
        let needed = spec_a_parameter(1, false);
        let spare = spec_a_parameter(2, true);
        let odd = ParameterFacts { readable: false, ..spec_a_parameter(3, true) };
        let none = Seq::<Given>::empty();
        let fits = seq![Given::Fits];
        let seen = |parameters: Seq<ParameterFacts>, given: Seq<Given>|
            DeedModel::Command { parameters: Some(parameters), given, hidden: false };
        let hidden = |parameters: Seq<ParameterFacts>, given: Seq<Given>|
            DeedModel::Command { parameters: Some(parameters), given, hidden: true };
        let unread = DeedModel::Command { parameters: None, given: fits, hidden: false };
        &&& spec_press(seen(Seq::empty(), none), well) == Press::Send { hidden: false }
        &&& spec_press(hidden(Seq::empty(), none), well) == Press::Send { hidden: true }
        &&& spec_press(seen(seq![needed], none), well) == Press::Form
        &&& spec_press(hidden(seq![needed], none), well) == Press::Form
        &&& spec_press(seen(seq![spare], none), well) == Press::Form
        &&& spec_press(seen(seq![odd], none), well) == Press::Send { hidden: false }
        &&& spec_press(seen(seq![needed], fits), well) == Press::Send { hidden: false }
        &&& spec_press(hidden(seq![needed, spare], seq![Given::Fits, Given::Nothing]), well)
            == Press::Send { hidden: true }
        &&& spec_press(seen(seq![needed], seq![Given::Nothing]), well) == Press::Form
        &&& spec_press(seen(seq![needed], seq![Given::Misfit]), well) == Press::Form
        &&& spec_press(seen(seq![needed, spare], seq![Given::Fits, Given::Misfit]), well)
            == Press::Form
        &&& spec_press(seen(seq![needed, spare], fits), well) == Press::Off(Why::Changed)
        &&& spec_press(seen(Seq::empty(), fits), well) == Press::Off(Why::Changed)
        &&& spec_press(unread, well) == Press::Off(Why::Unreadable)
        &&& spec_press(seen(seq![needed, needed], fits), well) == Press::Off(Why::Unreadable)
        &&& spec_press(
            DeedModel::Copy,
            PressFacts { audience: Audience::Named { me: true }, ..well },
        ) == Press::Copy
        &&& spec_has_form(seen(seq![needed], none))
        &&& spec_has_form(hidden(seq![needed, spare], fits))
        &&& spec_has_form(seen(seq![spare], none))
        &&& !spec_has_form(seen(seq![odd], none))
        &&& !spec_has_form(hidden(Seq::empty(), none))
        &&& !spec_has_form(seen(seq![needed, needed], none))
        &&& !spec_has_form(unread)
        &&& !spec_has_form(DeedModel::Link { opens: true })
        &&& !spec_has_form(DeedModel::Copy)
        &&& !spec_has_form(DeedModel::Nothing)
        &&& !spec_has_form(DeedModel::Unknown)
    })) by (compute_only);
}

/// BB-5. A link and a copy tell the bot nothing, so nothing is asked of the
/// message's way to the homeserver, of the right to write, or of the last
/// press: with other answers to those a press does the same.
pub proof fn lemma_bb5_a_link_and_a_copy_ask_nothing_of_the_room(
    deed: DeedModel,
    facts: PressFacts,
    others: PressFacts,
)
    requires
        !(deed is Command),
        facts.audience == others.audience,
        facts.pooled == others.pooled,
        facts.latest == others.latest,
        facts.deleted == others.deleted,
        facts.same_button == others.same_button,
        facts.same_revision == others.same_revision,
    ensures
        spec_press(deed, facts) == spec_press(deed, others),
{
}

/// BB-6. No command is sent without a value that it needs: whatever the shell
/// says, a press that sends has a value that fits for each required parameter of
/// the command's description.
pub proof fn lemma_bb6_what_is_required_is_given(
    parameters: Seq<ParameterFacts>,
    given: Seq<Given>,
    hidden: bool,
    facts: PressFacts,
    required: int,
)
    requires
        parameters.len() <= usize::MAX,
        0 <= required < parameters.len(),
        !parameters[required].optional,
        spec_press(
            DeedModel::Command { parameters: Some(parameters), given, hidden },
            facts,
        ) is Send,
    ensures
        exists|k: int|
            0 <= k < given.len() && spec_kept(parameters)->Some_0[k] == required
                && #[trigger] given[k] is Fits,
{
    let fields = spec_kept(parameters)->Some_0;
    lemma_kept_are_no_more(parameters);
    lemma_sent_or_not(parameters, fields, given);
    lemma_required_is_kept(parameters, required);
    let k = choose|k: int| 0 <= k < fields.len() && fields[k] == required;
    assert(spec_no_gap(parameters, fields, given, k));
}

/// BB-6. A form that is filled in changes one thing: where the form was shown,
/// the command is sent. Whatever else was in the way still is.
pub proof fn lemma_bb6_a_form_only_turns_into_sending(
    parameters: Seq<ParameterFacts>,
    given: Seq<Given>,
    hidden: bool,
    facts: PressFacts,
)
    requires
        parameters.len() <= usize::MAX,
        given.len() > 0,
        spec_is_filled(parameters, given),
        facts.same_revision,
    ensures
        ({
            let with = |given: Seq<Given>|
                spec_press(
                    DeedModel::Command { parameters: Some(parameters), given, hidden },
                    facts,
                );
            with(given) == match with(Seq::empty()) {
                Press::Form => Press::Send { hidden },
                other => other,
            }
        }),
{
    lemma_kept_are_no_more(parameters);
    lemma_sent_or_not(parameters, spec_kept(parameters)->Some_0, given);
}

/// BB-7. The label says what follows: a press shows a form only if the label
/// ends in "…", and with that label a press from no form shows it or does
/// nothing.
pub proof fn lemma_bb7_the_label_says_what_follows(deed: DeedModel, facts: PressFacts)
    ensures
        spec_press(deed, facts) is Form ==> spec_has_form(deed),
        spec_has_form(deed) && (deed matches DeedModel::Command { given, .. } && given.len() == 0)
            ==> spec_press(deed, facts) is Form || spec_press(deed, facts) is Off,
{
}

/// BB-12. No command goes out twice for one press after another: while the
/// queue has what the last one sent, failed or not, none is sent.
pub proof fn lemma_bb12_none_is_sent_while_one_is_queued(
    deed: DeedModel,
    facts: PressFacts,
    report: Report,
)
    requires
        report is Waits || report is Failed,
        facts.under_way == !(spec_reported(report) is Over),
    ensures
        !(spec_press(deed, facts) is Send),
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
    lemma_la7_the_answer_is_a_function_of_the_link(link, policy, require_tor);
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
    lemma_web(seq![b'H', b'T', b'T', b'P', b'S']);
    lemma_web(seq![b'h', b't', b't', b'p']);
    lemma_web(seq![b'm', b'a', b't', b'r', b'i', b'x']);
    lemma_web(Seq::empty());
    lemma_web(seq![b'f', b'i', b'l', b'e']);
    lemma_web(seq![b'f', b't', b'p']);
    lemma_web(seq![b'm', b'a', b'i', b'l', b't', b'o']);
    lemma_web(seq![b'm', b'a', b'g', b'n', b'e', b't']);
    lemma_web(seq![b'h', b't', b't', b'p', b'x']);
    lemma_web(seq![b'h', b't', b't']);
}

/// BB-9 and BB-10, in values. `r` and `s` are required parameters, `o` and `p`
/// optional ones, and `odd` is an optional one that is left out.
pub proof fn lemma_bb9_forms_in_values()
    ensures
        ({
            let r = spec_a_parameter(1, false);
            let s = spec_a_parameter(2, false);
            let o = spec_a_parameter(3, true);
            let p = spec_a_parameter(4, true);
            let odd = ParameterFacts { readable: false, ..spec_a_parameter(5, true) };
            let fits = Given::Fits;
            let none = Given::Nothing;
            let bad = Given::Misfit;
            &&& spec_filled(Seq::empty(), Seq::empty()) == Ok::<Seq<usize>, Gap>(Seq::empty())
            &&& spec_filled(seq![r, o], seq![fits, fits]) == Ok::<Seq<usize>, Gap>(
                seq![0usize, 1usize],
            )
            // An optional field with nothing in it is left out.
            &&& spec_filled(seq![o, r, p], seq![none, fits, fits]) == Ok::<Seq<usize>, Gap>(
                seq![1usize, 2usize],
            )
            &&& spec_filled(seq![o], seq![none]) == Ok::<Seq<usize>, Gap>(
                Seq::empty(),
            )
            // A required one is in the way, and so is what does not fit.
            &&& spec_filled(seq![r], seq![none]) == Err::<Seq<usize>, Gap>(
                Gap::Missing { field: 0 },
            )
            &&& spec_filled(seq![r, o, s], seq![fits, none, none]) == Err::<Seq<usize>, Gap>(
                Gap::Missing { field: 2 },
            )
            &&& spec_filled(seq![r], seq![bad]) == Err::<Seq<usize>, Gap>(Gap::Misfit { field: 0 })
            &&& spec_filled(seq![r, o], seq![fits, bad]) == Err::<Seq<usize>, Gap>(
                Gap::Misfit { field: 1 },
            )
            // The first of several is named.
            &&& spec_filled(seq![o, r, p, s], seq![fits, none, bad, none]) == Err::<
                Seq<usize>,
                Gap,
            >(Gap::Missing { field: 1 })
            &&& spec_filled(seq![o, r], seq![bad, none]) == Err::<Seq<usize>, Gap>(
                Gap::Misfit { field: 0 },
            )
            // A parameter that is left out has no field.
            &&& spec_filled(seq![odd, r], seq![fits]) == Ok::<Seq<usize>, Gap>(seq![0usize])
            &&& spec_filled(seq![odd, r, o], seq![none, fits]) == Err::<Seq<usize>, Gap>(
                Gap::Missing { field: 0 },
            )
            &&& spec_filled(seq![r, odd, o], seq![fits, none]) == Ok::<Seq<usize>, Gap>(
                seq![0usize],
            )
            // One field more or fewer, and parameters that cannot be read.
            &&& spec_filled(seq![r, o], seq![fits]) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
            &&& spec_filled(seq![r], seq![fits, fits]) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
            &&& spec_filled(seq![r], Seq::empty()) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
            &&& spec_filled(Seq::empty(), seq![none]) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
            &&& spec_filled(seq![r, r], seq![fits, fits]) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
        }),
{
    assert(({
        let r = spec_a_parameter(1, false);
        let s = spec_a_parameter(2, false);
        let o = spec_a_parameter(3, true);
        let p = spec_a_parameter(4, true);
        let odd = ParameterFacts { readable: false, ..spec_a_parameter(5, true) };
        let fits = Given::Fits;
        let none = Given::Nothing;
        let bad = Given::Misfit;
        &&& spec_filled(Seq::empty(), Seq::empty()) == Ok::<Seq<usize>, Gap>(Seq::empty())
        &&& spec_filled(seq![r, o], seq![fits, fits]) == Ok::<Seq<usize>, Gap>(seq![0usize, 1usize])
        &&& spec_filled(seq![o, r, p], seq![none, fits, fits]) == Ok::<Seq<usize>, Gap>(
            seq![1usize, 2usize],
        )
        &&& spec_filled(seq![o], seq![none]) == Ok::<Seq<usize>, Gap>(Seq::empty())
        &&& spec_filled(seq![r], seq![none]) == Err::<Seq<usize>, Gap>(Gap::Missing { field: 0 })
        &&& spec_filled(seq![r, o, s], seq![fits, none, none]) == Err::<Seq<usize>, Gap>(
            Gap::Missing { field: 2 },
        )
        &&& spec_filled(seq![r], seq![bad]) == Err::<Seq<usize>, Gap>(Gap::Misfit { field: 0 })
        &&& spec_filled(seq![r, o], seq![fits, bad]) == Err::<Seq<usize>, Gap>(
            Gap::Misfit { field: 1 },
        )
        &&& spec_filled(seq![o, r, p, s], seq![fits, none, bad, none]) == Err::<Seq<usize>, Gap>(
            Gap::Missing { field: 1 },
        )
        &&& spec_filled(seq![o, r], seq![bad, none]) == Err::<Seq<usize>, Gap>(
            Gap::Misfit { field: 0 },
        )
        &&& spec_filled(seq![odd, r], seq![fits]) == Ok::<Seq<usize>, Gap>(seq![0usize])
        &&& spec_filled(seq![odd, r, o], seq![none, fits]) == Err::<Seq<usize>, Gap>(
            Gap::Missing { field: 0 },
        )
        &&& spec_filled(seq![r, odd, o], seq![fits, none]) == Ok::<Seq<usize>, Gap>(seq![0usize])
        &&& spec_filled(seq![r, o], seq![fits]) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
        &&& spec_filled(seq![r], seq![fits, fits]) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
        &&& spec_filled(seq![r], Seq::empty()) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
        &&& spec_filled(Seq::empty(), seq![none]) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
        &&& spec_filled(seq![r, r], seq![fits, fits]) == Err::<Seq<usize>, Gap>(Gap::NoSuchForm)
    })) by (compute_only);
}

} // verus!
