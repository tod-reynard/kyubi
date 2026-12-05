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
use kyubi_core::egress::Transport;
use kyubi_core::gate::{NameSet, Resolution, identifier_use};
use kyubi_feature_api::actions::{ActionCx, ActionRegistry, PaletteEntry};
use kyubi_feature_api::events::{EventKind, EventRole, EventTypeSpec};
use kyubi_feature_api::gate::{
    DestinationClass, EgressNeed, Gate, Maturity, ServerRequirement, TransportNeeds,
};
use kyubi_feature_api::hooks::AccountHooks;
use kyubi_feature_api::host::{self, HeldSend};
use kyubi_feature_api::render::{ContentKind, RendererKey, RendererRegistry};
use kyubi_feature_api::{FeatureModule, ModuleId, ModuleInfo, feature_flag, register_module};
use kyubi_matrix::account::actor::{AccountHandle, Command, SendError};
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
        description: "Create, answer and end polls (MSC3381).",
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

/// Vote in a poll: select exactly the answer `answer` of the poll in row
/// `row` of the panel's timeline, replacing the account's earlier vote.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
)]
#[action(namespace = polls)]
pub struct Vote {
    /// The poll's row, by its interned key.
    pub row: u64,
    /// The answer's ID, as the poll lists it.
    pub answer: String,
}

/// End the poll in row `row` of the panel's timeline. The account actor
/// sends it only when the core's `may_end` allows the account.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; the arguments are plain values"
)]
#[action(namespace = polls)]
pub struct End {
    /// The poll's row, by its interned key.
    pub row: u64,
}

fn one() -> u64 {
    1
}

/// Start a poll in the panel's room with a question and 1 to 20 answers.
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
/// `None` where the panel has no room or the core sends nothing. It is sent
/// as `acct`, and a response's or end's row as one selected in that panel,
/// so the actor's send-as check applies (SA-4, SA-5). The reply is dropped;
/// the action handlers use [`vote_send`], which keeps it.
pub fn vote_command(
    action: &Vote,
    acct: AcctId,
    room: Option<RoomKey>,
    resolution: Resolution,
) -> Option<PollCommand> {
    vote_send(action, SendAs::new(acct), room, resolution).map(|(command, _reply)| command)
}

/// As [`vote_command`], sent as `send_as`, which may carry the user's
/// confirmation, with the receiver of the actor's answer.
pub fn vote_send(
    action: &Vote,
    send_as: SendAs,
    room: Option<RoomKey>,
    resolution: Resolution,
) -> Option<Sent> {
    let (done, reply) = polls::reply();
    let room = room?;
    let command = PollCommand::Respond {
        send_as,
        target: Target {
            acct: send_as.acct,
            room,
        },
        room,
        row: RowKey(action.row),
        names: names(resolution)?,
        answers: vec![action.answer.clone()],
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
    end_send(action, SendAs::new(acct), room, resolution).map(|(command, _reply)| command)
}

/// As [`vote_send`], for `polls::End`.
pub fn end_send(
    action: &End,
    send_as: SendAs,
    room: Option<RoomKey>,
    resolution: Resolution,
) -> Option<Sent> {
    let (done, reply) = polls::reply();
    let room = room?;
    let command = PollCommand::End {
        send_as,
        target: Target {
            acct: send_as.acct,
            room,
        },
        room,
        row: RowKey(action.row),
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
    create_send(action, SendAs::new(acct), room, resolution).map(|(command, _reply)| command)
}

/// As [`vote_send`], for `polls::Create`.
pub fn create_send(
    action: &Create,
    send_as: SendAs,
    room: Option<RoomKey>,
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

/// What builds an action's command, sent as a given `SendAs`.
type Make<A> = fn(&A, SendAs, Option<RoomKey>, Resolution) -> Option<Sent>;

/// Sends the command `make` builds for `action` in the panel `cx` names,
/// as the panel's account; with `confirmed`, carrying the user's
/// confirmation for it. When the actor answers that `composer.confirm_send`
/// asks the user first, the send is handed to the view host to wait in the
/// panel behind the confirmation dialog, whose `send_as::Confirm` sends it
/// again confirmed (`HeldSend`). Any other refusal is the actor's to log
/// (`account.poll_sent`).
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
    let Some((command, reply)) = make(&action, send_as, cx.room, cx.resolution) else {
        return;
    };
    if cx.account.command(Command::Polls(command)).is_err() {
        return;
    }
    if confirmed {
        return;
    }
    window
        .spawn(app, async move |wcx| {
            let Ok(Err(PollError::SendAs(SendError::ConfirmSend))) = reply.await else {
                return;
            };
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

    fn renderers(&self, reg: &mut RendererRegistry) {
        reg.register(RendererKey::Content(ContentKind::Poll), render::render);
        reg.register(RendererKey::EventType("m.poll.start"), render::render);
    }

    fn actions(&self, reg: &mut ActionRegistry) {
        register::<Vote>(
            reg,
            PaletteEntry {
                title: "Vote in poll",
                description: "Select one answer of a poll in this room",
                category: "Polls",
                when: "Timeline",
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
                when: "Timeline",
            },
            end_send,
            "poll_end",
        );
        register::<Create>(
            reg,
            PaletteEntry {
                title: "Create poll",
                description: "Start a poll in this room",
                category: "Polls",
                when: "Composer || Timeline",
            },
            create_send,
            "poll",
        );
    }

    fn settings(&self) -> &'static [&'static SettingGroup] {
        &SETTINGS
    }

    fn account_hooks(&self) -> Option<&dyn AccountHooks> {
        Some(&HOOKS)
    }
}

register_module!(Polls);
