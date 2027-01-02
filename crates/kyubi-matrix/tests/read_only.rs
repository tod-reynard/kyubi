// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! T0 tests of the gate of a read-only room or account
//! (`kyubi_matrix::account::read_only`, D350) against matrix-sdk's
//! `MatrixMockServer`: which commands it refuses, what it answers them,
//! where it reads `writing.composer.read_only` for each, and what it does when the
//! setting cannot be read. What each act may do is the core's `act_check`
//! (WA-1 to WA-4). `actor_timelines` checks that a started actor asks it.
//! Every identifier is synthetic.

use std::collections::HashMap;

use kyubi_core::attachment::NameMode;
use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::space_edit_permit;
use kyubi_matrix::account::actor::{Command, SendError, StickerSend, ToThread};
use kyubi_matrix::account::attachments::AttachmentSend;
use kyubi_matrix::account::bots::BotCommandSend;
use kyubi_matrix::account::broadcast::{BroadcastCommand, BroadcastSend};
use kyubi_matrix::account::crypto::{InviteKey, Invitee, OtherUser};
use kyubi_matrix::account::edits::{Change, ChangeMessage, Place};
use kyubi_matrix::account::image_packs::{PackImage, Stated};
use kyubi_matrix::account::links::LinkCommand;
use kyubi_matrix::account::members::MembersCommand;
use kyubi_matrix::account::membership::{ChangeMembership, MembershipAsk};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::message_acts::{MessagesAct, MessagesCommand};
use kyubi_matrix::account::moderation::stopper;
use kyubi_matrix::account::new_room::{CreateRoom, Encrypts, NewRoomKind};
use kyubi_matrix::account::pins::PinCommand;
use kyubi_matrix::account::poll_start::AnswerRef;
use kyubi_matrix::account::polls::{NewPollKind, PollCommand, PollNames};
use kyubi_matrix::account::previews::PreviewKey;
use kyubi_matrix::account::read_only::{HeldBack, READ_ONLY, ReadOnly};
use kyubi_matrix::account::room_settings::RoomSettingsLookups;
use kyubi_matrix::account::rows::{Keys, RoomKey, RowKey, UserKey};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::space_edits::{self, SpaceEdit};
use kyubi_matrix::account::spaces::SpaceRef;
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use kyubi_matrix::storage::AcctId;
use matrix_sdk::Client;
use matrix_sdk::ruma::events::AnySyncStateEvent;
use matrix_sdk::ruma::serde::Raw;
use matrix_sdk::ruma::{room_id, user_id};
use matrix_sdk::test_utils::mocks::MatrixMockServer;
use matrix_sdk_test::JoinedRoomBuilder;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};

/// A space, whose lookups as a space answer [`AS_SPACE`]'s value.
const SPACE: &str = "!space:hs.test";
/// Where [`route`] finds its answer to a lookup of a space as a space.
const AS_SPACE: &str = "as a space";
/// The room the setting is on for, in the tests of one room.
const QUIET: &str = "!quiet:hs.test";
/// A room it is off for there.
const OPEN: &str = "!open:hs.test";
/// The mock client's own user, `MockClientBuilder`'s default.
const OWN: &str = "@example:localhost";
/// The key of a failed invitation to [`QUIET`].
const INVITE: InviteKey = InviteKey(3);

struct Rooms {
    server: MatrixMockServer,
    client: Client,
    keys: Keys,
    acct: AcctId,
    quiet: RoomKey,
    open: RoomKey,
}

fn state(kind: &str, key: &str, content: &Value) -> Raw<AnySyncStateEvent> {
    serde_json::from_value(json!({
        "type": kind,
        "state_key": key,
        "event_id": format!("${kind}:hs.test"),
        "sender": "@admin:hs.test",
        "origin_server_ts": 0,
        "content": content,
    }))
    .expect("raw")
}

async fn rooms() -> Rooms {
    let server = MatrixMockServer::new().await;
    let client = server.client_builder().build().await;
    let (quiet, open) = (room_id!("!quiet:hs.test"), room_id!("!open:hs.test"));
    for id in [quiet, open] {
        // The account may add children to either as a space.
        let room = JoinedRoomBuilder::new(id).add_state_bulk([
            state(
                "m.room.create",
                "",
                &json!({ "room_version": "11", "creator": "@admin:hs.test" }),
            ),
            state("m.room.power_levels", "", &json!({ "users_default": 50 })),
            state("m.room.member", OWN, &json!({ "membership": "join" })),
        ]);
        server.sync_room(&client, room).await;
    }
    let keys = Keys::default();
    Rooms {
        quiet: keys.room(quiet),
        open: keys.room(open),
        server,
        client,
        keys,
        acct: AcctId::new_random(),
    }
}

/// What the settings route answers for `writing.composer.read_only`: by the room
/// asked about, `""` for a lookup outside any room.
type Values = HashMap<&'static str, Value>;

/// [`QUIET`] is read-only; the account and [`OPEN`] are not.
fn one_room() -> Values {
    HashMap::from([
        (QUIET, json!(true)),
        (OPEN, json!(false)),
        ("", json!(false)),
    ])
}

/// The account is read-only, and so each of its rooms.
fn whole_account() -> Values {
    HashMap::from([(QUIET, json!(true)), (OPEN, json!(true)), ("", json!(true))])
}

fn route(values: Values) -> RoomSettingsLookups {
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let place = match &lookup.room_id {
                Some(_) if lookup.as_space => AS_SPACE,
                Some(id) => id.as_str(),
                None => "",
            };
            let answer = lookup
                .keys
                .iter()
                .map(|k| {
                    (k == READ_ONLY)
                        .then(|| values.get(place).cloned())
                        .flatten()
                })
                .collect();
            let _answered = lookup.reply.send(answer);
        }
    });
    route
}

impl Rooms {
    /// Ends a test: drops the mock homeserver in a fresh poll. Its drop
    /// waits for a lock inside one poll, and never gets it once the test has
    /// used that poll's tokio budget up.
    async fn end(self) {
        tokio::task::yield_now().await;
        drop(self);
    }

    fn gate(&self, values: Option<Values>) -> ReadOnly {
        ReadOnly::new(
            self.client.clone(),
            self.keys.clone(),
            self.acct,
            values.map(route),
        )
    }

    fn space(&self, room: RoomKey) -> SpaceRef {
        SpaceRef::of(&self.keys, room).expect("interned")
    }

    /// The room of the one failed invitation.
    fn invited_to(&self) -> impl Fn(u64) -> Option<RoomKey> + use<> {
        let quiet = self.quiet;
        move |key| (key == INVITE.0).then_some(quiet)
    }

    /// The requests that write in a room.
    async fn writes(&self) -> usize {
        self.server
            .server()
            .received_requests()
            .await
            .unwrap_or_default()
            .iter()
            .filter(|r| r.method.as_str() != "GET" && r.url.path().contains("/rooms/"))
            .count()
    }
}

/// Puts a command to the gate: `Ok` when it may go on, else the text of the
/// error its caller was answered with.
macro_rules! put {
    ($rooms:expr, $gate:expr, |$done:ident| $command:expr) => {{
        let ($done, answer) = oneshot::channel();
        match $gate.admit($command, $rooms.invited_to()).await {
            Some(_) => Ok(()),
            None => Err(answer
                .await
                .expect("a refused command is answered")
                .err()
                .expect("with an error")
                .to_string()),
        }
    }};
}

/// The command that sends a sticker to `room`, or to its `thread`.
fn sticker(
    r: &Rooms,
    room: RoomKey,
    thread: Option<ThreadKey>,
    done: oneshot::Sender<Result<(), SendError>>,
) -> Command {
    Command::SendSticker(StickerSend {
        send_as: SendAs::new(r.acct),
        room,
        target: Target { acct: r.acct, room },
        thread: thread.map(|thread| ToThread {
            thread,
            confirmed: true,
        }),
        answers: None,
        image: Box::new(PackImage {
            uri: "mxc://hs.test/nap".into(),
            picture: PreviewKey(1),
            shortcode: "nap".into(),
            description: "a nap".into(),
            emoji: false,
            sticker: true,
            stated: Stated::default(),
        }),
        notify: true,
        confirmed: true,
        done,
    })
}

/// The command that sends a bot's command to `room`, or to its `thread`,
/// without a message.
fn bot_command(
    r: &Rooms,
    room: RoomKey,
    thread: Option<ThreadKey>,
    done: oneshot::Sender<Result<(), SendError>>,
) -> Command {
    Command::SendToBot(BotCommandSend {
        send_as: SendAs::new(r.acct),
        room,
        target: Target { acct: r.acct, room },
        thread,
        bot: UserKey(1),
        name: "nap".into(),
        parameters: [].into(),
        arguments: Vec::new(),
        body: String::new(),
        hidden: true,
        confirmed: true,
        button: None,
        done,
    })
}

/// Every command that writes in `room`, by a name for the test's messages,
/// and what the gate did with it.
async fn writes_in(r: &Rooms, gate: &ReadOnly, room: RoomKey) -> Vec<(&'static str, Answer)> {
    let send_as = SendAs::new(r.acct);
    let target = Target { acct: r.acct, room };
    let row = RowKey(1);
    let thread = ThreadKey(1);
    let names = PollNames::Unstable;
    let body = || DraftText::from("hello");
    vec![
        (
            "text",
            put!(r, gate, |done| Command::SendText {
                send_as,
                room,
                body: body(),
                done
            }),
        ),
        (
            "attachment",
            put!(r, gate, |done| Command::SendAttachment {
                send_as,
                room,
                target,
                thread: None,
                answers: None,
                send: AttachmentSend {
                    item: 1,
                    caption: None,
                    name: NameMode::Neutral,
                    confirmed: Vec::new(),
                },
                notify: true,
                confirmed: false,
                done
            }),
        ),
        (
            "reply",
            put!(r, gate, |done| Command::SendReply {
                send_as,
                room,
                thread: None,
                row,
                target,
                body: body(),
                notify: true,
                confirmed: true,
                done
            }),
        ),
        (
            "reply to a thread's message",
            put!(r, gate, |done| Command::SendReply {
                send_as,
                room,
                thread: Some(ToThread {
                    thread,
                    confirmed: true,
                }),
                row,
                target,
                body: body(),
                notify: true,
                confirmed: true,
                done
            }),
        ),
        (
            "thread reply",
            put!(r, gate, |done| Command::Threads(ThreadCommand::Send {
                send_as,
                target,
                room,
                thread,
                body: body(),
                confirmed: true,
                done
            })),
        ),
        (
            "sticker",
            put!(r, gate, |done| sticker(r, room, None, done)),
        ),
        (
            "sticker in a thread",
            put!(r, gate, |done| sticker(r, room, Some(thread), done)),
        ),
        (
            "bot's command",
            put!(r, gate, |done| bot_command(r, room, None, done)),
        ),
        (
            "bot's command in a thread",
            put!(r, gate, |done| bot_command(r, room, Some(thread), done)),
        ),
        ("edit", change(r, gate, room, None, edit()).await),
        (
            "deletion",
            change(r, gate, room, None, deletion(false)).await,
        ),
        (
            "sending again",
            change(r, gate, room, None, Change::SendAgain { held: 1 }).await,
        ),
        (
            "message to several rooms",
            put!(r, gate, |done| Command::Broadcast(BroadcastCommand::Send(
                BroadcastSend {
                    send_as,
                    room,
                    thread: None,
                    body: body(),
                    again: false,
                    file: None,
                    done
                }
            ))),
        ),
        (
            "message to several threads",
            put!(r, gate, |done| Command::Broadcast(BroadcastCommand::Send(
                BroadcastSend {
                    send_as,
                    room,
                    thread: Some(thread),
                    body: body(),
                    again: false,
                    file: None,
                    done
                }
            ))),
        ),
        (
            "reaction",
            put!(r, gate, |done| Command::React {
                send_as,
                room,
                thread: None,
                row,
                target,
                key: "+".to_owned(),
                confirmed: true,
                done
            }),
        ),
        (
            "reaction in a thread",
            put!(r, gate, |done| Command::React {
                send_as,
                room,
                thread: Some(thread),
                row,
                target,
                key: "+".to_owned(),
                confirmed: true,
                done
            }),
        ),
        (
            "a reaction to several messages",
            put!(r, gate, |done| {
                Command::Messages(MessagesCommand {
                    room,
                    rows: vec![row],
                    act: MessagesAct::React {
                        key: "+".to_owned(),
                        adds: true,
                        send_as,
                        target,
                    },
                    confirmed: true,
                    stop: stopper().1,
                    answers: mpsc::unbounded_channel().0,
                    done,
                })
            }),
        ),
        (
            "poll",
            put!(r, gate, |done| Command::Polls(PollCommand::Create {
                send_as,
                room,
                names,
                question: body().text,
                answers: vec![body().text],
                kind: NewPollKind::Disclosed,
                max_selections: 1,
                done
            })),
        ),
        (
            "vote",
            put!(r, gate, |done| Command::Polls(PollCommand::Respond {
                send_as,
                target,
                room,
                thread: None,
                row,
                names,
                answer: AnswerRef::Number(1),
                done
            })),
        ),
        (
            "end of a poll",
            put!(r, gate, |done| Command::Polls(PollCommand::End {
                send_as,
                target,
                room,
                thread: None,
                row,
                names,
                done
            })),
        ),
        (
            "pin",
            put!(r, gate, |done| Command::Pins(PinCommand::Pin {
                room,
                rows: vec![row],
                confirmed: true,
                done
            })),
        ),
        (
            "unpin",
            put!(r, gate, |done| Command::Pins(PinCommand::Unpin {
                room,
                rows: vec![row],
                confirmed: true,
                done
            })),
        ),
        (
            "invitation",
            put!(r, gate, |done| Command::Invite {
                room,
                user: Invitee(user_id!("@bob:hs.test").to_owned()),
                reason: None,
                own: None,
                done
            }),
        ),
    ]
}

type Answer = Result<(), String>;

fn all(answers: &[(&'static str, Answer)], want: &Answer) {
    for (name, got) in answers {
        assert_eq!(got, want, "{name}");
    }
}

/// In a read-only room every write is refused and answered with the reason,
/// also one the user confirmed, and nothing is sent; another room of the
/// account keeps all of them (WA-1).
#[tokio::test(flavor = "multi_thread")]
async fn a_read_only_room_refuses_every_write_and_its_neighbour_none() {
    let r = rooms().await;
    let gate = r.gate(Some(one_room()));
    let refused = Err(HeldBack::ReadOnly.to_string());
    all(&writes_in(&r, &gate, r.quiet).await, &refused);
    all(&writes_in(&r, &gate, r.open).await, &Ok(()));
    // A failed invitation's second try is asked for its room, which only
    // the core's record of it names.
    let retry = put!(r, gate, |done| Command::RetryInvite {
        invite: INVITE,
        done
    });
    let without = put!(r, gate, |done| Command::InviteWithoutHistory {
        invite: INVITE,
        done
    });
    assert_eq!((retry, without), (refused.clone(), refused));
    assert_eq!(r.writes().await, 0, "the gate itself sends nothing");
    r.end().await;
}

/// A `[thread]` block that turns the setting on holds a reply in a thread
/// and a vote there, and not what is sent in the room itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_block_refuses_in_threads_alone() {
    let r = rooms().await;
    let (route, mut asked) = RoomSettingsLookups::channel();
    tokio::spawn(async move {
        while let Some(request) = asked.recv().await {
            let Some(lookup) = request.into_lookup() else {
                continue;
            };
            let _answered = lookup.reply.send(vec![Some(json!(lookup.facts.thread))]);
        }
    });
    let gate = ReadOnly::new(r.client.clone(), r.keys.clone(), r.acct, Some(route));
    let refused: Answer = Err(HeldBack::ReadOnly.to_string());
    for (name, got) in writes_in(&r, &gate, r.open).await {
        let want = if name.contains("thread") {
            &refused
        } else {
            &Ok(())
        };
        assert_eq!(&got, want, "{name}");
    }
    let vote = put!(r, gate, |done| Command::Polls(PollCommand::Respond {
        send_as: SendAs::new(r.acct),
        target: Target {
            acct: r.acct,
            room: r.open
        },
        room: r.open,
        thread: Some(ThreadKey(1)),
        row: RowKey(1),
        names: PollNames::Unstable,
        answer: AnswerRef::Number(1),
        done
    }));
    assert_eq!(vote, refused);
    let thread = Some(ThreadKey(1));
    assert_eq!(change(&r, &gate, r.open, thread, edit()).await, refused);
}

fn edit() -> Change {
    Change::Edit {
        text: "hello".into(),
        markdown: true,
    }
}

fn deletion(unsent: bool) -> Change {
    Change::Delete {
        confirmed: true,
        unsent,
        reason: None,
    }
}

/// What the gate does with `change` of a message of `room`, or of a thread
/// of it.
async fn change(
    r: &Rooms,
    gate: &ReadOnly,
    room: RoomKey,
    thread: Option<ThreadKey>,
    change: Change,
) -> Answer {
    put!(r, gate, |done| Command::ChangeMessage(ChangeMessage {
        send_as: SendAs::new(r.acct),
        target: Target { acct: r.acct, room },
        place: Place {
            room,
            thread,
            row: RowKey(1),
        },
        change,
        done,
    }))
}

/// A message that was never sent may be taken back in a read-only room,
/// and what failed given up: nobody else hears of either.
#[tokio::test(flavor = "multi_thread")]
async fn what_was_never_sent_is_taken_back() {
    let r = rooms().await;
    let gate = r.gate(Some(one_room()));
    for dropped in [deletion(true), Change::GiveUp { held: 1 }] {
        assert_eq!(change(&r, &gate, r.quiet, None, dropped).await, Ok(()));
    }
    r.end().await;
}

/// The setting's default is off: an actor with no settings store refuses
/// nothing. A setting that nothing answers for, or whose value is no
/// boolean, refuses every write (WA-3).
#[tokio::test(flavor = "multi_thread")]
async fn an_unreadable_setting_refuses_and_no_store_means_off() {
    let r = rooms().await;
    all(&writes_in(&r, &r.gate(None), r.quiet).await, &Ok(()));
    let unread = Err(HeldBack::Unread.to_string());
    let wrong = HashMap::from([(QUIET, json!("yes"))]);
    for values in [HashMap::new(), wrong] {
        let gate = r.gate(Some(values));
        all(&writes_in(&r, &gate, r.quiet).await, &unread);
    }
    let (gone, _) = RoomSettingsLookups::channel();
    let gate = ReadOnly::new(r.client.clone(), r.keys.clone(), r.acct, Some(gone));
    all(&writes_in(&r, &gate, r.quiet).await, &unread);
    r.end().await;
}

/// An edit of a space writes in the space and in the child, so either being
/// read-only refuses it.
#[tokio::test(flavor = "multi_thread")]
async fn a_space_edit_asks_for_both_rooms() {
    let r = rooms().await;
    let account = AcctRef::new(1);
    for (space, child, values, want) in [
        (r.quiet, r.open, one_room(), false),
        (r.open, r.quiet, one_room(), false),
        (r.open, r.open, one_room(), true),
    ] {
        let gate = r.gate(Some(values));
        let (space, child) = (r.space(space), r.space(child));
        let candidates = [space_edits::editor(&r.client, &space).await.facts(account)];
        let permit = space_edit_permit(1, &candidates, account).expect("a permit");
        let answer = put!(r, gate, |done| Command::EditSpaceChild {
            space,
            child,
            edit: SpaceEdit::Remove(permit),
            done
        });
        assert_eq!(answer.is_ok(), want);
    }
    r.end().await;
}

/// A space the user set read-only as a space is read-only itself, not only
/// the rooms in it: its own list of rooms, and invitations to it. A lookup
/// of it as a room does not say so (D350).
#[tokio::test(flavor = "multi_thread")]
async fn a_space_is_asked_about_as_a_space_too() {
    let r = rooms().await;
    let id = room_id!("!space:hs.test");
    let space = JoinedRoomBuilder::new(id).add_state_bulk([
        state(
            "m.room.create",
            "",
            &json!({ "room_version": "11", "creator": "@admin:hs.test", "type": "m.space" }),
        ),
        state("m.room.member", OWN, &json!({ "membership": "join" })),
    ]);
    r.server.sync_room(&r.client, space).await;
    let space = r.keys.room(id);
    let read_only = Err(HeldBack::ReadOnly.to_string());
    let unread = Err(HeldBack::Unread.to_string());
    for (as_room, as_space, want) in [
        (json!(false), json!(true), &read_only),
        (json!(true), json!(false), &read_only),
        (json!(false), Value::Null, &unread),
        (json!(false), json!(false), &Ok(())),
    ] {
        let gate = r.gate(Some(HashMap::from([
            (SPACE, as_room),
            (AS_SPACE, as_space),
        ])));
        all(&writes_in(&r, &gate, space).await, want);
    }
    r.end().await;
}

/// A new room and a new direct chat have no room to ask about: the
/// account's own value counts, and one read-only room does not refuse them.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_room_asks_for_the_account() {
    let r = rooms().await;
    let refused = Err(HeldBack::ReadOnly.to_string());
    for (values, want) in [(one_room(), Ok(())), (whole_account(), refused)] {
        let gate = r.gate(Some(values));
        let room = put!(r, gate, |done| Command::CreateRoom(CreateRoom {
            name: "Tea".to_owned(),
            kind: NewRoomKind::Room {
                encrypts: Encrypts::Messages
            },
            done,
        }));
        let chat = put!(r, gate, |done| Command::Members(
            MembersCommand::StartChat {
                member: UserKey(1),
                own: None,
                done
            }
        ));
        assert_eq!((room, chat), (want.clone(), want));
    }
    r.end().await;
}

/// Joining, leaving, verifying, and what only the account itself sees are
/// never refused, not even when the setting cannot be read (WA-1): a
/// read-only account must be able to get into a room and out of it.
#[tokio::test(flavor = "multi_thread")]
async fn joining_leaving_and_verifying_go_on() {
    let r = rooms().await;
    let room = r.quiet;
    for values in [whole_account(), HashMap::new()] {
        let gate = r.gate(Some(values));
        let answers = [
            put!(r, gate, |done| Command::Join { room, done }),
            put!(r, gate, |done| Command::ChangeMembership(
                ChangeMembership {
                    room,
                    ask: MembershipAsk::Leave,
                    confirmed: true,
                    reason: None,
                    stop: None,
                    done
                }
            )),
            put!(r, gate, |done| Command::RequestVerification {
                user: OtherUser(user_id!("@bob:hs.test").to_owned()),
                done
            }),
            put!(r, gate, |done| Command::Links(LinkCommand::Open {
                href: "https://matrix.to/#/!elsewhere:hs.test".into(),
                confirmed: false,
                reason: None,
                own: None,
                done
            })),
            put!(r, gate, |done| Command::Threads(
                ThreadCommand::SetSubscription {
                    room,
                    thread: ThreadKey(1),
                    subscribed: true,
                    done
                }
            )),
        ];
        assert!(answers.iter().all(Result::is_ok), "{answers:?}");
    }
    r.end().await;
}
