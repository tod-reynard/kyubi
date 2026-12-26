// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The `polls` feature module
//! ([features-and-mscs.md, Roadmap](../../docs/features-and-mscs.md#roadmap)):
//! polls (MSC3381), which passed FCP and has no spec PR yet. It reads both
//! identifier sets, `m.poll.*` and `org.matrix.msc3381.poll.*` with
//! `org.matrix.msc1767.text`, and sends the set `kyubi-core`'s
//! `identifier_use` chooses for its resolution: the unstable one while the
//! module is client-only with no stable spec version, until matrix-sdk
//! handles the stable names ([Q63](../../docs/open-questions.md#waiting-on-upstream)).
//! It is on by default ([D49](../../docs/architecture.md#decision-records)).
//! The unstable identifiers are MSC3381's own, which other clients send;
//! none names kyubi, so D23's "no kyubi-specific identifier" holds.
//!
//! What the module holds, by D15: the declarations (gate, flag, event
//! types), the renderer, the actions and the account hook, and the
//! conversion between a poll row and `kyubi_core::poll`. Which responses
//! count, when a poll closed, who may end it and whether its results show
//! are the core's `tally`, `may_end` and `results_visible` (PL-1 to
//! PL-12). The related events come from the account actor
//! (`kyubi_matrix::account::polls`), which back-fills and keeps them for
//! rooms where this module is active, as the account hook tells it.
//!
//! **Egress.** Every request goes through the account's client to its own
//! homeserver: the events it sends and `/relations` for each poll shown.
//! That is egress inventory row 1 of
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-inventory);
//! the module reaches no third party, so it needs no row and no third-party
//! egress review (D16). What it sends is the user's question, answers and
//! choices, plus random answer IDs and the two texts MSC3381 requires for
//! clients that show no polls, both from `kyubi-core`'s one table of
//! generated text (`kyubi_core::attachment::generated_text`, AT-5): on a
//! start the question followed by a numbered line for each answer, as the
//! clients on matrix-sdk's bindings send it (D23), and on an end a fixed
//! English sentence. The account actor writes both where it builds the
//! events.

#![forbid(unsafe_code)]

pub mod convert;
pub mod render;

use gpui::{Action, App, Window};
use kyubi_core::command::{Arguments, Follows};
use kyubi_core::egress::Transport;
use kyubi_core::gate::{NameSet, Resolution, identifier_use};
use kyubi_core::poll::check_poll_draft;
use kyubi_feature_api::actions::{ActionCx, ActionRegistry, PaletteEntry};
use kyubi_feature_api::command_line::Parsed;
use kyubi_feature_api::composer::{
    ArgError, CommandSpec, FlagSpec, FlagTakes, SlashCommand, ValueKind,
};
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, TransportNeeds,
};
use kyubi_feature_api::hooks::AccountHooks;
use kyubi_feature_api::host::{self, HeldSend, HostRequest, PanelPlace};
use kyubi_feature_api::keys::{KeyBindingSpec, KeyGroupSpec, Layer};
use kyubi_feature_api::render::{ContentKind, RendererKey, RendererRegistry};
use kyubi_feature_api::{
    FeatureModule, ItemName, ModuleId, ModuleInfo, feature_flag, register_module,
};
use kyubi_matrix::account::actor::{AccountHandle, Command, SendError};
use kyubi_matrix::account::poll_start::AnswerRef;
use kyubi_matrix::account::polls::{
    self, NewPollKind, PollCommand, PollError, PollNames, PollReply,
};
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::SettingGroup;
use schemars::JsonSchema;
use serde::Deserialize;

/// The module's ID: it names `features.polls` and the `polls::` action
/// namespace.
pub const ID: ModuleId = ModuleId::new("polls");

/// The module.
#[derive(Clone, Copy, Debug)]
pub struct Polls;

// `features.polls`: on by default, as MSC3381 passed FCP (Maturity
// `Accepted`) and D49 ships it on in the first release; configuration.md
// registers it as room scope, `replace`.
feature_flag! {
    pub static POLLS_FLAG: polls {
        title: "Polls",
        description: "Create, answer and end polls (MSC3381). When off, a poll somebody sends shows as text, without its results or a way to vote.",
        default: true,
        merge: Replace,
        restricted: false,
        tags: [],
    }
}

static INFO: ModuleInfo = ModuleInfo {
    title: "Polls",
    description: "Show polls with their results, vote in them, end them and start new ones.",
    mscs: &[3381],
    docs: "roadmap",
};

/// The gate. Poll events are client-side: the server need not know them,
/// and no spec version has them yet, so the tier is `Unstable` and the
/// module sends the unstable names (GT-2, `identifier_use`). No room
/// predicate: reading a poll needs no power, and the server refuses a send
/// the user may not make. `/relations`, which the back-fill reads, is a spec
/// endpoint the gate does not require (the version it arrived in was not
/// checked); a server without it leaves a poll's older responses missing,
/// which the view says.
static GATE: Gate = Gate {
    maturity: Maturity::Accepted,
    server: ServerRequirement::ClientOnly { stable_since: None },
    capability: None,
    transport: TransportNeeds::HttpOnly,
    egress: &[EgressNeed {
        destination: DestinationClass::Homeserver,
        transport: Transport::Tcp,
        switch: None,
    }],
    room: None,
};

/// Every event type of MSC3381 under both names (identifiers as
/// ruma-events 0.36.0's `poll` module names them, read 2026-12-03 in the
/// cargo registry; the MSC's own text was not re-read for this).
/// The start is an item; responses and ends are aggregations, never
/// items.
static EVENT_TYPES: [EventTypeSpec; 3] = [
    EventTypeSpec {
        kind: EventKind::MessageLike,
        stable: "m.poll.start",
        unstable: &["org.matrix.msc3381.poll.start"],
        role: EventRole::Item,
    },
    EventTypeSpec {
        kind: EventKind::MessageLike,
        stable: "m.poll.response",
        unstable: &["org.matrix.msc3381.poll.response"],
        role: EventRole::Aggregation,
    },
    EventTypeSpec {
        kind: EventKind::MessageLike,
        stable: "m.poll.end",
        unstable: &["org.matrix.msc3381.poll.end"],
        role: EventRole::Aggregation,
    },
];

static SETTINGS: [&SettingGroup; 1] = [&POLLS_FLAG];

/// Vote in a poll: toggle one answer of the poll in row `row` of the
/// panel's timeline or thread, or of its selected row. The ballot sent is
/// the core's (`next_ballot`): the answer taken out when the account holds
/// it, else put in, beside the others or, where one answer may be selected,
/// in place of the old one.
#[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
#[expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
)]
#[action(namespace = polls)]
pub struct Vote {
    /// The poll's row, by its interned key; the panel's selected row when
    /// absent.
    #[serde(default)]
    pub row: Option<u64>,
    /// The answer's ID, as the poll lists it.
    #[serde(default)]
    pub answer: Option<String>,
    /// The answer's number, from 1, in the poll's list, where no ID is
    /// given.
    #[serde(default)]
    pub number: Option<u64>,
}

/// End the poll in row `row` of the panel's timeline or thread, or its
/// selected row. The account actor sends it only when the core's
/// `may_end` allows the account.
#[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
#[expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
)]
#[action(namespace = polls)]
pub struct End {
    /// The poll's row, by its interned key; the panel's selected row when
    /// absent.
    #[serde(default)]
    pub row: Option<u64>,
}

fn one() -> u64 {
    1
}

/// Start a poll in the panel's room with a question and 1 to 20 answers.
/// Given no question, it opens the dialog that drafts one.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
)]
#[action(namespace = polls)]
pub struct Create {
    /// The question.
    #[serde(default)]
    pub question: String,
    /// The answers, in order.
    #[serde(default)]
    pub answers: Vec<String>,
    /// Whether results stay hidden until the poll ends.
    #[serde(default)]
    pub undisclosed: bool,
    /// How many answers one user may select.
    #[serde(default = "one")]
    pub max_selections: u64,
}

/// The names a send uses: the core's `identifier_use` answer for the
/// module's resolution in the panel's context. `None` where it sends
/// nothing.
pub fn names(resolution: Resolution) -> Option<PollNames> {
    match identifier_use(resolution).sends {
        Some(NameSet::Stable) => Some(PollNames::Stable),
        Some(NameSet::Unstable) => Some(PollNames::Unstable),
        None => None,
    }
}

/// A command and the receiver of the actor's answer to it.
pub type Sent = (PollCommand, PollReply);

/// The command an action becomes in the context of a panel of `acct`, or
/// `None` where the panel has no room, the action names no row and none is
/// selected, a vote names no answer, or the core sends nothing. It is sent
/// as `acct`, and a response's or end's row as one selected in that panel,
/// so the actor's send-as check applies (SA-4, SA-5). The reply is dropped;
/// the action handlers use [`vote_send`], which keeps it.
pub fn vote_command(
    action: &Vote,
    acct: AcctId,
    room: Option<RoomKey>,
    resolution: Resolution,
) -> Option<PollCommand> {
    vote_send(
        action,
        SendAs::new(acct),
        room,
        PanelPlace::default(),
        resolution,
    )
    .map(|(command, _reply)| command)
}

/// The answer a vote names: its ID, or else its number.
fn answer_ref(action: &Vote) -> Option<AnswerRef> {
    match (&action.answer, action.number) {
        (Some(id), _) => Some(AnswerRef::Id(id.clone())),
        (None, Some(number)) => Some(AnswerRef::Number(number)),
        (None, None) => None,
    }
}

/// As [`vote_command`], sent as `send_as`, which may carry the user's
/// confirmation, in the panel `place` describes, with the receiver of the
/// actor's answer.
pub fn vote_send(
    action: &Vote,
    send_as: SendAs,
    room: Option<RoomKey>,
    place: PanelPlace,
    resolution: Resolution,
) -> Option<Sent> {
    let (done, reply) = polls::reply();
    let room = room?;
    let row = action.row.map(RowKey).or(place.selected)?;
    let command = PollCommand::Respond {
        send_as,
        target: Target {
            acct: send_as.acct,
            room,
        },
        room,
        thread: place.thread,
        row,
        names: names(resolution)?,
        answer: answer_ref(action)?,
        done,
    };
    Some((command, reply))
}

/// As [`vote_command`], for `polls::End`.
pub fn end_command(
    action: &End,
    acct: AcctId,
    room: Option<RoomKey>,
    resolution: Resolution,
) -> Option<PollCommand> {
    end_send(
        action,
        SendAs::new(acct),
        room,
        PanelPlace::default(),
        resolution,
    )
    .map(|(command, _reply)| command)
}

/// As [`vote_send`], for `polls::End`.
pub fn end_send(
    action: &End,
    send_as: SendAs,
    room: Option<RoomKey>,
    place: PanelPlace,
    resolution: Resolution,
) -> Option<Sent> {
    let (done, reply) = polls::reply();
    let room = room?;
    let row = action.row.map(RowKey).or(place.selected)?;
    let command = PollCommand::End {
        send_as,
        target: Target {
            acct: send_as.acct,
            room,
        },
        room,
        thread: place.thread,
        row,
        names: names(resolution)?,
        done,
    };
    Some((command, reply))
}

/// As [`vote_command`], for `polls::Create`.
pub fn create_command(
    action: &Create,
    acct: AcctId,
    room: Option<RoomKey>,
    resolution: Resolution,
) -> Option<PollCommand> {
    create_send(
        action,
        SendAs::new(acct),
        room,
        PanelPlace::default(),
        resolution,
    )
    .map(|(command, _reply)| command)
}

/// As [`vote_send`], for `polls::Create`. A poll is started in the room's
/// timeline, whatever the panel's place.
pub fn create_send(
    action: &Create,
    send_as: SendAs,
    room: Option<RoomKey>,
    _place: PanelPlace,
    resolution: Resolution,
) -> Option<Sent> {
    let (done, reply) = polls::reply();
    let command = PollCommand::Create {
        send_as,
        room: room?,
        names: names(resolution)?,
        question: action.question.clone(),
        answers: action.answers.clone(),
        kind: if action.undisclosed {
            NewPollKind::Undisclosed
        } else {
            NewPollKind::Disclosed
        },
        max_selections: action.max_selections,
        done,
    };
    Some((command, reply))
}

/// How many answers one person may choose where `/poll` does not say.
const ONE: u64 = 1;

/// `/poll [--undisclosed] [--select <number>] <question> | <answer> | ...`:
/// the text behind the flags, split at each `|` with the spaces around each
/// part trimmed, is the question and then the answers, in order. Without
/// flags the poll takes one selection and shows its results as they come.
/// With nothing behind the flags it is `polls::Create` with no question,
/// which opens the dialog that drafts one.
///
/// # Errors
///
/// A draft the core's `check_poll_draft` refuses (PL-17), with the
/// actor's sentence for the fault, so the composer keeps it: the check is
/// asked here, before the action is dispatched, as the dialog asks it.
fn parse_poll(given: &Parsed) -> Result<Box<dyn Action>, ArgError> {
    let undisclosed = given.has(UNDISCLOSED);
    let max_selections = match given.text(SELECT) {
        None => ONE,
        Some(number) => number
            .parse()
            .map_err(|_none| ArgError("--select needs a whole number"))?,
    };
    let rest = given.rest.text.trim();
    if rest.is_empty() {
        return Ok(Box::new(Create {
            question: String::new(),
            answers: Vec::new(),
            undisclosed,
            max_selections,
        }));
    }
    let mut parts = rest.split('|').map(str::trim);
    let question = parts.next().unwrap_or_default().to_owned();
    let answers: Vec<String> = parts.map(str::to_owned).collect();
    check_poll_draft(&question, &answers, max_selections)
        .map_err(|fault| ArgError(polls::draft_text(&fault)))?;
    Ok(Box::new(Create {
        question,
        answers,
        undisclosed,
        max_selections,
    }))
}

const UNDISCLOSED: &str = "undisclosed";
const SELECT: &str = "select";

/// The module's composer commands.
static COMMANDS: [SlashCommand; 1] = [SlashCommand {
    spec: CommandSpec {
        name: "poll",
        aliases: &[],
        summary: "Start a poll; with nothing after it, open the poll dialog",
        flags: &[
            FlagSpec {
                long: UNDISCLOSED,
                short: Some('u'),
                takes: FlagTakes::Nothing,
                help: "Hide the results until the poll ends",
            },
            FlagSpec {
                long: SELECT,
                short: Some('s'),
                takes: FlagTakes::One(ValueKind::Text, "number"),
                help: "How many answers one person may choose",
            },
        ],
        arguments: Arguments::None,
        patterns: false,
        follows: Follows::Message { needed: false },
        rest: "<question> | <answer> | ...",
    },
    keeps_draft: false,
    parse: parse_poll,
}];

/// What builds an action's command, sent as a given `SendAs`.
type Make<A> = fn(&A, SendAs, Option<RoomKey>, PanelPlace, Resolution) -> Option<Sent>;

/// Sends the command `make` builds for `action` in the panel `cx` names,
/// as the panel's account; with `confirmed`, carrying the user's
/// confirmation for it. The panel's selection and thread come from the view
/// host, for an action that names no row. When the actor answers that
/// `composer.confirm_send` asks the user first, the send is handed to the
/// view host to wait in the panel behind the confirmation dialog, whose
/// `send_as::Confirm` sends it again confirmed (`HeldSend`). Any other
/// refusal is logged by the actor (`account.poll_sent`) and shown in the
/// status line.
fn send<A: Clone + 'static>(
    action: A,
    cx: ActionCx,
    make: Make<A>,
    kind: &'static str,
    confirmed: bool,
    window: &mut Window,
    app: &mut App,
) {
    let acct = cx.account.acct();
    let send_as = SendAs {
        acct,
        confirmed_for: confirmed.then_some(acct),
    };
    let place = host::place(&cx, window, app).unwrap_or_default();
    let Some((command, reply)) = make(&action, send_as, cx.room, place, cx.resolution) else {
        let _told = host::tell(NOTHING_SELECTED.to_owned(), &cx, window, app);
        return;
    };
    if cx.account.command(Command::Polls(command)).is_err() {
        return;
    }
    window
        .spawn(app, async move |wcx| {
            let refusal = match reply.await {
                Ok(Err(PollError::SendAs(SendError::ConfirmSend))) if !confirmed => None,
                Ok(Err(e)) => Some(e),
                _ => return,
            };
            if let Some(e) = refusal {
                let _told = wcx.update(|window, app| {
                    host::tell(format!("Poll not sent: {e}"), &cx, window, app)
                });
                return;
            }
            let _held = wcx.update(|window, app| {
                let held = HeldSend {
                    kind,
                    resend: Box::new({
                        let cx = cx.clone();
                        move |window: &mut Window, app: &mut App| {
                            send(action, cx, make, kind, true, window, app);
                        }
                    }),
                };
                host::hold_send(held, &cx, window, app)
            });
        })
        .detach();
}

/// What the status line says when an action finds no poll to act on.
const NOTHING_SELECTED: &str = "Select a poll first";

/// Registers an action whose handler sends the command `make` builds.
fn register<A: Action + Clone>(
    reg: &mut ActionRegistry,
    entry: PaletteEntry,
    make: Make<A>,
    kind: &'static str,
) {
    reg.register::<A>(
        entry,
        move |action: &A, cx: &ActionCx, window: &mut Window, app: &mut App| {
            send(action.clone(), cx.clone(), make, kind, false, window, app);
        },
    );
}

/// Where the bindings hold: a timeline or thread panel, outside its
/// composer.
const BOUND_IN: &str = "(Timeline || ThreadPanel) && !Input";

/// The keys of a poll after each lead, in the keymaps that have the lead:
/// `1` to `9` for its answers and `e` to end it.
macro_rules! poll_keys {
    ($($layer:ident $lead:literal),+ $(,)?) => {
        [$(
            vote_key(Layer::$layer, concat!($lead, " 1"), r#"{"number":1}"#),
            vote_key(Layer::$layer, concat!($lead, " 2"), r#"{"number":2}"#),
            vote_key(Layer::$layer, concat!($lead, " 3"), r#"{"number":3}"#),
            vote_key(Layer::$layer, concat!($lead, " 4"), r#"{"number":4}"#),
            vote_key(Layer::$layer, concat!($lead, " 5"), r#"{"number":5}"#),
            vote_key(Layer::$layer, concat!($lead, " 6"), r#"{"number":6}"#),
            vote_key(Layer::$layer, concat!($lead, " 7"), r#"{"number":7}"#),
            vote_key(Layer::$layer, concat!($lead, " 8"), r#"{"number":8}"#),
            vote_key(Layer::$layer, concat!($lead, " 9"), r#"{"number":9}"#),
            KeyBindingSpec {
                layer: Layer::$layer,
                context: BOUND_IN,
                keystrokes: concat!($lead, " e"),
                action: "polls::End",
                args: None,
            },
        )+]
    };
}

/// The default bindings (ui-and-keyboard.md, `TimelineEvent`), on the
/// selected row of a timeline or thread panel: `v 1` to `v 9` toggle that
/// answer of the selected poll, and `v e` ends it. The `standard` preset
/// has no bare letter, so a chord leads there, and with Vim's keys, where
/// `v` selects text, `space v` does (D564). Answer IDs are random, so a
/// binding names an answer by its number; a poll's later answers take their
/// buttons, the palette or `kyubi-ctl do`.
static BINDINGS: [KeyBindingSpec; 30] = poll_keys![
    Kyubi "v",
    Standard "secondary-shift-v",
    Vim "space v",
];

/// Their leads, for the which-key overlay.
static KEY_GROUPS: [KeyGroupSpec; 3] = [
    KeyGroupSpec {
        keystrokes: "v",
        name: "Vote",
    },
    KeyGroupSpec {
        keystrokes: "secondary-shift-v",
        name: "Vote",
    },
    KeyGroupSpec {
        keystrokes: "space v",
        name: "Vote",
    },
];

const fn vote_key(layer: Layer, keystrokes: &'static str, args: &'static str) -> KeyBindingSpec {
    KeyBindingSpec {
        layer,
        context: BOUND_IN,
        keystrokes,
        action: "polls::Vote",
        args: Some(args),
    }
}

/// The account hook: tells the actor, per room, whether to keep the
/// relations of its polls, from the module's resolution there.
struct Hooks;

static HOOKS: Hooks = Hooks;

impl AccountHooks for Hooks {
    fn on_gate_changed(
        &self,
        acct: &dyn AccountHandle,
        room: Option<RoomKey>,
        now: Resolution,
        _cx: &mut App,
    ) {
        if let Some(room) = room {
            let _sent = acct.command(Command::Polls(PollCommand::Room {
                room,
                active: now.active,
            }));
        }
    }
}

impl FeatureModule for Polls {
    fn id(&self) -> ModuleId {
        ID
    }

    fn info(&self) -> &ModuleInfo {
        &INFO
    }

    fn gate(&self) -> &Gate {
        &GATE
    }

    fn event_types(&self) -> &'static [EventTypeSpec] {
        &EVENT_TYPES
    }

    fn item_name(&self) -> Option<ItemName> {
        Some(ItemName {
            one: "a poll",
            many: "Polls",
        })
    }

    fn renderers(&self, reg: &mut RendererRegistry) {
        reg.register_labelled(
            RendererKey::Content(ContentKind::Poll),
            render::render,
            render::label,
        );
        reg.register_labelled(
            RendererKey::EventType("m.poll.start"),
            render::render,
            render::label,
        );
    }

    fn actions(&self, reg: &mut ActionRegistry) {
        register::<Vote>(
            reg,
            PaletteEntry {
                title: "Vote in poll",
                description: "Select or deselect an answer of the selected poll",
                category: "Polls",
                when: "Timeline || ThreadPanel",
            },
            vote_send,
            "poll_response",
        );
        register::<End>(
            reg,
            PaletteEntry {
                title: "End poll",
                description: "End a poll you started or may moderate",
                category: "Polls",
                when: "Timeline || ThreadPanel",
            },
            end_send,
            "poll_end",
        );
        reg.register::<Create>(
            PaletteEntry {
                title: "Create poll",
                description: "Start a poll in this room",
                category: "Polls",
                when: "Composer || Timeline",
            },
            |action: &Create, cx: &ActionCx, window: &mut Window, app: &mut App| {
                // The palette dispatches it with no question: the view host
                // opens the dialog that drafts one, which dispatches the
                // action again with the draft.
                if action.question.is_empty() && action.answers.is_empty() {
                    let _opened = host::request(HostRequest::OpenPollDialog, cx, window, app);
                    return;
                }
                send(
                    action.clone(),
                    cx.clone(),
                    create_send,
                    "poll",
                    false,
                    window,
                    app,
                );
            },
        );
    }

    fn keybindings(&self) -> &'static [KeyBindingSpec] {
        &BINDINGS
    }

    fn key_groups(&self) -> &'static [KeyGroupSpec] {
        &KEY_GROUPS
    }

    fn composer_commands(&self) -> &'static [SlashCommand] {
        &COMMANDS
    }

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS
    }

    fn account_hooks(&self) -> Option<&dyn AccountHooks> {
        Some(&HOOKS)
    }
}

register_module!(Polls);
