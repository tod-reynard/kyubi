// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The independent test of the question before text copied as one account is
//! pasted as another (component 102;
//! [verification.md, Property tests in the shell](../../../../../docs/verification.md#property-tests-in-the-shell)),
//! written from [D351](../../../../../docs/architecture.md#decision-records)
//! and [accounts-and-crypto.md](../../../../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account)
//! alone. A table drives `paste_check` with every paste between three
//! accounts of two profiles. The view tests then look, in a drawn window,
//! for ways the text on the clipboard gets into a field of a panel without
//! the question, and for copies that are not noted as their account's.
//!
//! What brings the clipboard into a field, looked for on 2026-12-23 in
//! `kyubi-ui` and in gpui-base and gpui-component 1.0.0: the fields' own
//! `Paste` action alone, from its key or from a caller of the action. No
//! field reads the primary selection, takes dropped text or has a menu, the
//! composer's own menu has no paste, and what the automation endpoint types
//! is typed.

use std::sync::{Arc, Mutex};

use gpui::{
    Entity, FocusHandle, Focusable as _, Modifiers, MouseButton, TestAppContext, VisualTestContext,
    px, size,
};
use gpui_base::input;
use kyubi_core::gate::{GateReason, Resolution, ServerTier};
use kyubi_core::knocking::WayIn;
use kyubi_core::layout::OpenKind;
use kyubi_core::membership::{LeaveNotice, Return};
use kyubi_core::moderation::Act;
use kyubi_feature_api::ModuleId;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::edits::RedactRights;
use kyubi_matrix::account::knocking::{KnockCommand, Looked};
use kyubi_matrix::account::membership::MembershipChange;
use kyubi_matrix::account::moderation::ModerationCommand;
use kyubi_matrix::account::polls::PollCommand;
use kyubi_matrix::account::reporting::Subject;
use kyubi_matrix::account::room_info::RoomInfoEvent;
use kyubi_matrix::account::room_settings::RoomSettingValues;
use kyubi_matrix::account::rows::{Membership, RoomKey, RowKey, TimelineRow, UserKey};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use kyubi_matrix::storage::AcctId;
use serde_json::{Value, json};

use super::super::acting::{Target, Wanted};
use super::super::context_menu_tests::right_click;
use super::super::members::actions as members;
use super::super::membership::actions as room;
use super::super::room_info::actions as info;
use super::super::server_page::{PagePlace, ServerPage};
use super::super::{Workspace, message_edit_actions};
use super::attaching::picture;
use super::search::details;
use super::source::{message, reset};
use super::workspace_of;
use super::{bot_buttons, click, moderation, room_preview};
use crate::a11y::Pressables;
use crate::accounts;
use crate::paste_check::{self, Origin, PASTE_CHECK};
use crate::snapshot::ModelSnap;

/// The three accounts: two of one profile, and one of another.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Who {
    One,
    Two,
    Elsewhere,
}

impl Who {
    const ALL: [Self; 3] = [Self::One, Self::Two, Self::Elsewhere];

    fn profile(self) -> &'static str {
        match self {
            Self::One | Self::Two => "home",
            Self::Elsewhere => "work",
        }
    }
}

/// What reading `writing.composer.paste_check` can give.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    OtherAccount,
    OtherProfile,
    Never,
    /// A value that is none of the setting's.
    Unknown,
    WrongType,
    Nothing,
}

impl Read {
    fn next(self) -> Option<Self> {
        Some(match self {
            Self::OtherAccount => Self::OtherProfile,
            Self::OtherProfile => Self::Never,
            Self::Never => Self::Unknown,
            Self::Unknown => Self::WrongType,
            Self::WrongType => Self::Nothing,
            Self::Nothing => return None,
        })
    }

    fn all() -> impl Iterator<Item = Self> {
        std::iter::successors(Some(Self::OtherAccount), |read| read.next())
    }

    fn value(self) -> Option<Value> {
        match self {
            Self::OtherAccount => Some(json!("other-account")),
            Self::OtherProfile => Some(json!("other-profile")),
            Self::Never => Some(json!("never")),
            Self::Unknown => Some(json!("Never")),
            Self::WrongType => Some(json!(false)),
            Self::Nothing => None,
        }
    }

    /// D351: whether the setting covers a paste as `into` of what was copied
    /// as `from`. "A value that cannot be read counts as `other-account`."
    fn covers(self, from: Who, into: Who) -> bool {
        match self {
            Self::OtherAccount | Self::Unknown | Self::WrongType | Self::Nothing => from != into,
            Self::OtherProfile => from.profile() != into.profile(),
            Self::Never => false,
        }
    }
}

/// D351, every case: who copied and who pastes, whether the clipboard still
/// holds the copy, what the setting read, and for which accounts the user
/// said yes to this copy before. It asks exactly where the setting covers
/// the paste, the text is that of the copy, and no yes was given for that
/// account. The same text copied anew asks as if nothing had been allowed.
#[gpui::test]
fn every_paste_between_three_accounts(cx: &mut TestAppContext) {
    let ids = Who::ALL.map(|_| AcctId::new_random());
    let origin = |who: Who| Origin {
        acct: ids[Who::ALL
            .iter()
            .position(|w| *w == who)
            .expect("one of them")],
        profile: who.profile().to_owned(),
    };
    let every = json!("other-account");
    let mut cases = 0;
    cx.update(|cx| {
        for from in Who::ALL {
            for allowed in 0..8_usize {
                let allowed: Vec<Who> = (0..3)
                    .filter(|at| allowed >> at & 1 == 1)
                    .map(|at| Who::ALL[at])
                    .collect();
                paste_check::note("a plan", Some(&origin(from)), cx);
                let another = Who::ALL.into_iter().find(|who| *who != from);
                let another = origin(another.expect("there are three"));
                let asked = paste_check::check("a plan", &another, Some(&every), cx);
                let asked = asked.expect("nothing is allowed yet");
                for who in &allowed {
                    assert!(paste_check::allow("a plan", asked, &origin(*who), cx));
                }
                for (into, read) in Who::ALL
                    .into_iter()
                    .flat_map(|who| Read::all().map(move |read| (who, read)))
                {
                    let case = format!("{from:?} to {into:?}, {read:?}, allowed {allowed:?}");
                    let setting = read.value();
                    let asks = |text: &str, cx: &mut gpui::App| {
                        paste_check::check(text, &origin(into), setting.as_ref(), cx)
                    };
                    let covered = read.covers(from, into);
                    let held = asks("a plan", cx);
                    assert_eq!(
                        held.is_some(),
                        covered && !allowed.contains(&into),
                        "{case}"
                    );
                    if let Some(held) = held {
                        for who in Who::ALL {
                            assert_eq!(held.is_from(origin(who).acct), who == from, "{case}");
                        }
                    }
                    assert_eq!(asks("another text", cx), None, "{case}: it is gone");
                    cases += 2;
                }
                // The same text copied anew, and then by no account.
                paste_check::note("a plan", Some(&origin(from)), cx);
                assert!(
                    !paste_check::allow("a plan", asked, &another, cx),
                    "an old yes"
                );
                for (into, read) in Who::ALL
                    .into_iter()
                    .flat_map(|who| Read::all().map(move |read| (who, read)))
                {
                    let asks =
                        paste_check::check("a plan", &origin(into), read.value().as_ref(), cx);
                    assert_eq!(
                        asks.is_some(),
                        read.covers(from, into),
                        "{from:?} {into:?} {read:?}"
                    );
                }
                paste_check::note("a plan", None, cx);
                let asks = paste_check::check("a plan", &another, Some(&every), cx);
                assert_eq!(asks, None, "no account made it");
            }
        }
    });
    assert_eq!(cases, 3 * 8 * 3 * 6 * 2);
}

/// What the accounts were asked to send.
type Sent = Arc<Mutex<Vec<&'static str>>>;

/// An actor that has every file ready at once, and notes what it is asked to
/// send.
struct Ready {
    acct: AcctId,
    sent: Sent,
}

impl AccountHandle for Ready {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let sends = match command {
            Command::PrepareAttachment { done, .. } => {
                let _answered = done.send(Ok(picture(1, "fox.jpg", false)));
                return Ok(());
            }
            Command::ChangeMembership(change) if !change.confirmed => {
                let notice = LeaveNotice {
                    again: Return::Freely,
                    empties: false,
                    last_manager: false,
                };
                let _answered = change.done.send(Ok(MembershipChange::Asks {
                    notice,
                    members_known: true,
                }));
                return Ok(());
            }
            Command::ChangeMembership(_) => "a leave",
            Command::Knock(KnockCommand::Look { done, .. }) => {
                let _answered = done.send(Ok(Looked {
                    room: Some(RoomKey(2)),
                    name: None,
                    way: WayIn::Ask,
                }));
                return Ok(());
            }
            Command::Knock(KnockCommand::Ask { .. }) => "a request to join",
            Command::SendToBot(_) => "a button's command",
            Command::Moderation(ModerationCommand::DeleteMessages { .. }) => "deletions",
            Command::SendText { .. } => "a message",
            Command::Threads(ThreadCommand::Send { .. }) => "a thread's reply",
            Command::SendAttachment { .. } => "a file",
            Command::ChangeMessage(_) => "an edit or a deletion",
            Command::Polls(PollCommand::Create { .. }) => "a poll",
            Command::Report(_) => "a report",
            Command::Moderation(ModerationCommand::Act { .. }) => "an act on a member",
            Command::Invite { .. } => "an invitation",
            _ => return Ok(()),
        };
        if let Ok(mut sent) = self.sent.lock() {
            sent.push(sends);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The accounts of the window: the first two are of one profile.
const PASTES: usize = 0;
const BESIDE: usize = 1;
const COPIES: usize = 2;

/// A window with three accounts that each joined room 1, whose setting asks
/// before a paste as another account.
fn window(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, Sent) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let sent = Sent::default();
    let handle = || -> Arc<dyn AccountHandle> {
        Arc::new(Ready {
            acct: AcctId::new_random(),
            sent: Arc::clone(&sent),
        })
    };
    let (workspace, cx) = workspace_of(cx, vec![handle(), handle(), handle()]);
    workspace.update(cx, |ws, _| {
        "elsewhere".clone_into(&mut ws.accounts[COPIES].profile);
        let all = RedactRights {
            own: true,
            others: true,
        };
        ws.accounts[PASTES].redact_rights.insert(RoomKey(1), all);
    });
    (workspace, cx, sent)
}

/// Shows room 1 through account `account`, and gives the panel.
fn open(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, account: usize) -> u64 {
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(account, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    workspace.update_in(cx, |ws, _, cx| {
        let handle = Arc::clone(&ws.accounts[account].handle);
        let value =
            || RoomSettingValues(vec![(PASTE_CHECK.to_owned(), Some(json!("other-account")))]);
        let event = AccountEvent::RoomSettings {
            room: RoomKey(1),
            values: value(),
            in_thread: value(),
        };
        let syncing = AccountState::Syncing;
        ws.features
            .before_event(account, "acct-test", &handle, syncing, &event, cx);
        cx.notify();
    });
    cx.run_until_parked();
    panel(workspace, cx)
}

fn panel(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> u64 {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw())
}

fn act(cx: &mut VisualTestContext, action: impl gpui::Action) {
    cx.dispatch_action(action);
    cx.run_until_parked();
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

/// The question the focused panel asks, if it does.
fn question(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { paste, .. } | ModelSnap::Thread { paste, .. }) => paste,
            other => panic!("no timeline or thread panel: {other:?}"),
        }
    })
}

/// Whether the focused panel draws the question's two answers.
fn question_drawn(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    let ends = [".paste.confirm", ".paste.cancel"].map(|end| {
        let p = panel(workspace, cx);
        format!(".{p}{end}")
    });
    cx.update(|window, cx| {
        let drawn = Pressables::drawn(window, cx);
        ends.iter()
            .all(|end| drawn.iter().any(|p| p.id.ends_with(end.as_str())))
    })
}

/// Has `account` copy `text` from its composer.
fn copy_as(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    text: &'static str,
    action: impl gpui::Action,
) {
    open(workspace, cx, account);
    focus(workspace, cx, Field::Composer);
    let composer = Field::Composer.state(workspace, cx);
    composer.clear(cx);
    cx.simulate_input(text);
    act(cx, input::SelectAll);
    act(cx, action);
    composer.clear(cx);
}

/// A field of a timeline or thread panel that takes the user's text: D351,
/// "in the composer, a caption or another of the panel's fields".
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    Composer,
    /// The composer while it holds an edit of a message.
    Edit,
    ThreadComposer,
    Caption,
    PollQuestion,
    PollAnswer,
    ReportReason,
    DeletionReason,
    /// The reason in the question before somebody is banned.
    BanReason,
    /// The power level in the question before somebody is given one.
    PowerLevel,
    InvitedUser,
    /// The reason beside it.
    InviteReason,
    /// The reason in the question before the room is left.
    LeaveReason,
    /// The reason in the question before an invitation is declined, on the
    /// page that stands for the room until it is joined.
    DeclineReason,
    /// The reason in the question before several messages are deleted.
    DeletionsReason,
    /// The reason in the question before a room is asked to let one in.
    KnockReason,
    /// A value that a bot's button asks for (D921).
    ButtonValue,
    /// The filter of the member list beside the messages.
    MemberFilter,
    /// The same in a panel too narrow for both, which draws the list over
    /// the messages and only while it has the keys.
    NarrowMemberFilter,
    EmojiFilter,
}

impl Field {
    fn next(self) -> Option<Self> {
        Some(match self {
            Self::Composer => Self::Edit,
            Self::Edit => Self::ThreadComposer,
            Self::ThreadComposer => Self::Caption,
            Self::Caption => Self::PollQuestion,
            Self::PollQuestion => Self::PollAnswer,
            Self::PollAnswer => Self::ReportReason,
            Self::ReportReason => Self::DeletionReason,
            Self::DeletionReason => Self::BanReason,
            Self::BanReason => Self::PowerLevel,
            Self::PowerLevel => Self::InvitedUser,
            Self::InvitedUser => Self::InviteReason,
            Self::InviteReason => Self::LeaveReason,
            Self::LeaveReason => Self::DeclineReason,
            Self::DeclineReason => Self::DeletionsReason,
            Self::DeletionsReason => Self::KnockReason,
            Self::KnockReason => Self::ButtonValue,
            Self::ButtonValue => Self::MemberFilter,
            Self::MemberFilter => Self::NarrowMemberFilter,
            Self::NarrowMemberFilter => Self::EmojiFilter,
            Self::EmojiFilter => return None,
        })
    }

    fn all() -> impl Iterator<Item = Self> {
        std::iter::successors(Some(Self::Composer), |field| field.next())
    }

    /// The field's state in the focused panel, once it is open.
    fn state(self, workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> State {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let at = ws.layout.focused_panel();
            let p = at.raw();
            match self {
                Self::Composer | Self::Edit => State::Area(ws.composers[&p].clone()),
                Self::ThreadComposer => State::Area(ws.thread_composer(at).expect("a thread")),
                Self::Caption => State::Area(ws.review_dialogs.dialogs[&p].caption.clone()),
                Self::PollQuestion => {
                    let mut fields = ws.poll_dialogs.dialogs[&p].inputs();
                    State::Line(fields.next().expect("a question").clone())
                }
                Self::PollAnswer => {
                    let mut fields = ws.poll_dialogs.dialogs[&p].inputs();
                    State::Line(fields.nth(1).expect("an answer").clone())
                }
                Self::ReportReason => State::Line(ws.reason_input(p).expect("a report")),
                Self::DeletionReason => State::Reason(
                    workspace.clone(),
                    ws.edits.reason_focus(p, cx).expect("a deletion's reason"),
                ),
                Self::BanReason => State::Line(ws.acting_reason().expect("a question")),
                Self::PowerLevel => {
                    State::Line(ws.acting.question(p).expect("a question").level.clone())
                }
                Self::InvitedUser => State::Line(ws.invite_input(p).expect("an invite")),
                Self::InviteReason => State::Line(ws.invite_reason(p).expect("an invite")),
                Self::LeaveReason | Self::DeclineReason | Self::DeletionsReason => {
                    State::Line(ws.shown_reason(at).expect("a question").clone())
                }
                Self::KnockReason => {
                    State::Line(ws.knocking.question(p).expect("a question").reason.clone())
                }
                Self::ButtonValue => {
                    let mut fields = ws.buttons.forms[&p].inputs();
                    State::Line(fields.next().expect("a form").clone())
                }
                Self::MemberFilter | Self::NarrowMemberFilter => {
                    State::Line(ws.member_filter(p).expect("a member list"))
                }
                Self::EmojiFilter => State::Line(ws.emoji_filter(cx).expect("an emoji picker")),
            }
        })
    }

    /// Opens the field in the focused timeline panel of [`PASTES`].
    fn open(self, workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
        let p = panel(workspace, cx);
        let by = |user: u64, row: TimelineRow| TimelineRow {
            sender: Some(UserKey(user)),
            ..row
        };
        let own = TimelineRow {
            own: true,
            ..by(1, message(6))
        };
        reset(workspace, cx, vec![by(2, message(5)), own]);
        let select = |cx: &mut VisualTestContext, row: u64| {
            workspace.update(cx, |ws, _| {
                ws.timeline_ui.entry(p).or_default().selected = Some(RowKey(row));
            });
        };
        match self {
            Self::Composer => {}
            Self::Edit => {
                select(cx, 6);
                act(cx, message_edit_actions::EditMessage);
            }
            Self::ThreadComposer => workspace.update_in(cx, |ws, window, cx| {
                let timeline = ws.layout.focused_panel();
                ws.open_thread(timeline, PASTES, RoomKey(1), ThreadKey(7), window, cx);
            }),
            Self::Caption => workspace.update_in(cx, |ws, window, cx| {
                ws.open_review(p, vec![1], "fox.jpg".to_owned(), window, cx);
            }),
            Self::PollQuestion | Self::PollAnswer => {
                workspace.update_in(cx, |ws, window, cx| ws.open_poll_dialog(p, window, cx));
            }
            Self::ReportReason => workspace.update_in(cx, |ws, window, cx| {
                let room = Subject::Room;
                ws.open_report_dialog(room, p, PASTES, RoomKey(1), false, window, cx);
            }),
            Self::DeletionReason => {
                select(cx, 5);
                act(cx, message_edit_actions::DeleteMessage);
            }
            Self::BanReason => choose_act(workspace, cx, Act::Ban),
            Self::PowerLevel => choose_act(workspace, cx, Act::SetLevel(50)),
            Self::InvitedUser | Self::InviteReason => {
                workspace.update_in(cx, Workspace::open_invite);
            }
            Self::LeaveReason => act(cx, room::Leave),
            Self::DeclineReason => {
                room_preview::list(
                    workspace,
                    cx,
                    vec![room_preview::entry(RoomKey(1), Membership::Invited)],
                );
                act(cx, room::DeclineWithReason);
            }
            Self::DeletionsReason => {
                workspace.update_in(cx, |ws, window, cx| {
                    let own = ws.handle_for(ws.layout.focused_panel(), cx);
                    window.focus(&own, cx);
                });
                select(cx, 6);
                press(cx, "x k x");
                act(cx, message_edit_actions::DeleteMessage);
            }
            Self::KnockReason => {
                focus(workspace, cx, Self::Composer);
                cx.simulate_input("/knock #garden:example.org");
                press(cx, "enter");
            }
            Self::ButtonValue => open_form(workspace, cx),
            Self::MemberFilter | Self::NarrowMemberFilter => {
                if self == Self::NarrowMemberFilter {
                    cx.simulate_resize(size(px(480.), px(900.)));
                    cx.run_until_parked();
                }
                act(cx, members::FocusMembers);
                act(cx, members::FocusFilter);
            }
            Self::EmojiFilter => {
                workspace.update_in(cx, Workspace::pick_emoji);
            }
        }
        cx.run_until_parked();
    }
}

/// Opens the form of a bot's button, which asks for a word.
fn open_form(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    let asks = json!([{
        "id": "form",
        "label": "Paint",
        "action": {
            "type": "command",
            "command": "paint",
            "parameters": [{
                "key": "color",
                "schema": { "schema_type": "primitive", "type": "string" },
            }],
        },
    }]);
    reset(workspace, cx, vec![bot_buttons::message(5, &asks)]);
    workspace.update(cx, |ws, cx| {
        let active = Resolution {
            active: true,
            tier: ServerTier::Unstable,
            reason: GateReason::Active(ServerTier::Unstable),
        };
        let module = (ModuleId::new("bots"), active);
        ws.features
            .set_room_resolutions(PASTES, RoomKey(1), vec![module]);
        cx.notify();
    });
    cx.run_until_parked();
    act(cx, accounts::SelectRow { row: 5 });
    press(cx, "b 1");
}

/// Has the focused panel ask before `act` on a member of room 1.
fn choose_act(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, act: Act) {
    let wanted = Wanted {
        account: PASTES,
        act,
        targets: vec![Target {
            room: RoomKey(1),
            user: UserKey(3),
            name: None,
            id: None,
        }],
        reason: String::new(),
        answers: false,
        pattern: false,
        yes: false,
        choose: true,
        dry: false,
        delete: None,
        joined: None,
        typed: None,
    };
    workspace.update_in(cx, |ws, window, cx| ws.act_on_people(wanted, window, cx));
}

/// A field's state: one of several lines, or of one, or the reason of a
/// deletion, whose text its module shows nobody but for its length.
enum State {
    Area(Entity<input::TextareaState>),
    Line(Entity<input::InputState>),
    Reason(Entity<Workspace>, FocusHandle),
}

impl State {
    /// How long the field's text is.
    fn chars(&self, cx: &mut VisualTestContext) -> usize {
        cx.update(|_, cx| match self {
            Self::Area(state) => state.read(cx).value().chars().count(),
            Self::Line(state) => state.read(cx).value().chars().count(),
            Self::Reason(workspace, _) => {
                let ws = workspace.read(cx);
                let asked = ws.deletion_snap(ws.layout.focused_panel().raw(), cx);
                asked.and_then(|asked| asked.reason_chars).unwrap_or(0)
            }
        })
    }

    /// Empties the field.
    fn clear(&self, cx: &mut VisualTestContext) {
        let handle = self.handle(cx);
        cx.update(|window, cx| window.focus(&handle, cx));
        cx.run_until_parked();
        act(cx, input::SelectAll);
        press(cx, "backspace");
    }

    fn handle(&self, cx: &mut VisualTestContext) -> FocusHandle {
        cx.update(|_, cx| match self {
            Self::Area(state) => state.read(cx).focus_handle(cx),
            Self::Line(state) => state.read(cx).focus_handle(cx),
            Self::Reason(_, handle) => handle.clone(),
        })
    }
}

fn focus(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, field: Field) {
    let handle = field.state(workspace, cx).handle(cx);
    cx.update(|window, cx| window.focus(&handle, cx));
    cx.run_until_parked();
}

/// The key that pastes in a text field.
const PASTE_KEY: &str = if cfg!(target_os = "macos") {
    "cmd-v"
} else {
    "ctrl-v"
};

/// Pastes into `field` what an account of another profile copied, by the
/// key and by the action that the palette or the automation endpoint
/// dispatches, answers the question with a no and with a yes, and gives
/// what went wrong.
fn pastes_into(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    sent: &Sent,
    field: Field,
) -> Vec<String> {
    let mut wrong = Vec::new();
    // How it is pasted has nothing to do with the answer: two rounds do.
    for (by_key, yes) in [(true, true), (false, false)] {
        let text = if by_key { "a plan" } else { "a word" };
        let paste = |cx: &mut VisualTestContext| {
            if by_key {
                press(cx, PASTE_KEY);
            } else {
                act(cx, input::Paste);
            }
        };
        let mut check = |what: &str, right: bool| {
            if !right {
                wrong.push(format!("{field:?}, by key {by_key}: {what}"));
            }
        };
        // Copying what the clipboard holds already has tests of its own.
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("elsewhere".to_owned()));
        copy_as(workspace, cx, COPIES, text, input::Copy);
        open(workspace, cx, PASTES);
        field.open(workspace, cx);
        let state = field.state(workspace, cx);
        state.clear(cx);
        paste(cx);
        check("it asks", question(workspace, cx).is_some());
        check("the question is drawn", question_drawn(workspace, cx));
        check("nothing is pasted yet", state.chars(cx) == 0);
        press(cx, if yes { "enter" } else { "escape" });
        // A field that was not drawn meanwhile gets the paste once it is.
        for _ in 0..2 {
            cx.update(|window, cx| {
                window.simulate_next_frame(cx);
                window.draw(cx).clear(cx);
            });
            cx.run_until_parked();
        }
        check(
            "the answer ends the question",
            question(workspace, cx).is_none(),
        );
        let wanted = if yes { text.len() } else { 0 };
        check("only a yes pastes", state.chars(cx) == wanted);
        let handle = state.handle(cx);
        let has_keys = cx.update(|window, _| handle.is_focused(window));
        check("the field has its keys again", has_keys);
        state.clear(cx);
        paste(cx);
        check(
            "only a no is asked again",
            question(workspace, cx).is_none() == yes,
        );
        let filters = matches!(
            field,
            Field::MemberFilter | Field::NarrowMemberFilter | Field::EmojiFilter
        );
        if yes && !filters {
            // The clipboard holds these words already, as another's copy.
            let noted = cx.update(|_, cx| paste_check::noted(cx));
            act(cx, input::SelectAll);
            act(cx, input::Copy);
            let copied = cx.update(|_, cx| paste_check::noted(cx)) != noted;
            check("a copy from it is this account's", copied);
        }
        press(cx, "escape");
        let sent = std::mem::take(&mut *sent.lock().expect("lock"));
        check("nothing is sent", sent.is_empty());
        // Leaves no dialog and no edit to the next round.
        press(cx, "escape");
    }
    wrong
}

/// A test of its own for each field, since the landing runs each fifty
/// times: text copied as an account of another profile asks before it goes
/// into any field of a timeline or thread panel. `escape` leaves the field
/// as it was, `enter` pastes into that field and does nothing else there,
/// and the next paste of the copy is asked about after a no and not after a
/// yes. A field whose own `enter` does something, such as the reason of a
/// deletion, must not get the one that answers the question.
macro_rules! each_field_asks {
    ($($test:ident: $field:ident;)*) => {
        $(
            #[gpui::test]
            fn $test(cx: &mut TestAppContext) {
                let (workspace, cx, sent) = window(cx);
                let wrong = pastes_into(&workspace, cx, &sent, Field::$field);
                assert!(wrong.is_empty(), "{wrong:#?}");
            }
        )*

        #[test]
        fn every_field_has_its_test() {
            let tested = [$(Field::$field),*];
            assert!(Field::all().eq(tested), "in the order of the enum");
        }
    };
}

each_field_asks! {
    a_composer_asks: Composer;
    an_edit_asks: Edit;
    a_thread_composer_asks: ThreadComposer;
    a_caption_asks: Caption;
    a_polls_question_asks: PollQuestion;
    a_polls_answer_asks: PollAnswer;
    a_reports_reason_asks: ReportReason;
    a_deletions_reason_asks: DeletionReason;
    a_bans_reason_asks: BanReason;
    a_power_level_asks: PowerLevel;
    an_invited_user_asks: InvitedUser;
    an_invitations_reason_asks: InviteReason;
    a_leavings_reason_asks: LeaveReason;
    a_declines_reason_asks: DeclineReason;
    a_deletion_of_severals_reason_asks: DeletionsReason;
    a_knocks_reason_asks: KnockReason;
    a_buttons_value_asks: ButtonValue;
    a_member_filter_asks: MemberFilter;
    a_narrow_panels_member_filter_asks: NarrowMemberFilter;
    an_emoji_filter_asks: EmojiFilter;
}

/// The other gestures that paste in some programs bring nothing into the
/// composer, and the one entry of its menu that pastes asks. An entry or a
/// key added later that pastes has to be driven here or through
/// [`each_field_asks`].
#[gpui::test]
fn no_other_gesture_pastes_unasked(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    copy_as(&workspace, cx, COPIES, "a plan", input::Copy);
    #[cfg(target_os = "linux")]
    cx.update(|_, cx| {
        cx.write_to_primary(gpui::ClipboardItem::new_string("a plan".to_owned()));
    });
    let p = open(&workspace, cx, PASTES);
    focus(&workspace, cx, Field::Composer);
    let composer = Field::Composer.state(&workspace, cx);
    let at = cx
        .debug_bounds(format!("composer-input-{p}").leak())
        .expect("the composer is drawn")
        .center();
    cx.simulate_mouse_down(at, MouseButton::Middle, Modifiers::default());
    cx.simulate_mouse_up(at, MouseButton::Middle, Modifiers::default());
    cx.run_until_parked();
    assert_eq!(composer.chars(cx), 0, "the middle button");
    press(cx, "shift-insert");
    assert_eq!(composer.chars(cx), 0, "shift-insert");

    right_click(cx, at);
    let entries: Vec<String> = cx.update(|window, cx| {
        let drawn = Pressables::drawn(window, cx).into_iter();
        let ids = drawn.map(|p| p.id.to_string());
        ids.filter(|id| id.starts_with("kyubi.menu.item."))
            .collect()
    });
    assert!(!entries.is_empty(), "the composer has a menu");
    let pastes = |id: &&String| id.to_lowercase().contains("paste");
    let pastes: Vec<&String> = entries.iter().filter(pastes).collect();
    assert_eq!(pastes, ["kyubi.menu.item.paste_plain"], "{entries:?}");
    click(cx, "kyubi.menu.item.paste_plain");
    cx.run_until_parked();
    assert!(question(&workspace, cx).is_some(), "the menu's plain paste");
    assert_eq!(composer.chars(cx), 0, "not before the answer");
}

/// Pastes as account `into` with an empty composer, and says whether it
/// asked first.
fn asks_as(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, into: usize) -> bool {
    open(workspace, cx, into);
    focus(workspace, cx, Field::Composer);
    act(cx, input::Paste);
    let asks = question(workspace, cx).is_some();
    let composer = Field::Composer.state(workspace, cx);
    assert_eq!(composer.chars(cx) == 0, asks, "pasted, or asked about");
    if asks {
        press(cx, "escape");
    }
    composer.clear(cx);
    asks
}

/// What is cut is a copy too, and a message copied by its own action.
#[gpui::test]
fn a_cut_and_a_copied_message_are_their_accounts(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    copy_as(&workspace, cx, COPIES, "a plan", input::Cut);
    assert!(asks_as(&workspace, cx, PASTES));
    assert!(!asks_as(&workspace, cx, COPIES), "its own account");

    let p = open(&workspace, cx, PASTES);
    reset(&workspace, cx, vec![message(5)]);
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(p).or_default().selected = Some(RowKey(5));
    });
    act(cx, accounts::CopyText);
    assert!(asks_as(&workspace, cx, COPIES));
    assert!(asks_as(&workspace, cx, BESIDE), "the setting covers it");
    assert!(!asks_as(&workspace, cx, PASTES), "its own account");
}

/// D351: "Yes pastes it, and the same copy is then not asked about for that
/// account again", and what is remembered is remembered "until the next
/// copy". Copying the same words again is a next copy.
#[gpui::test]
fn the_same_text_copied_again_asks_again(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    copy_as(&workspace, cx, COPIES, "a plan", input::Copy);
    open(&workspace, cx, PASTES);
    focus(&workspace, cx, Field::Composer);
    act(cx, input::Paste);
    press(cx, "enter");
    Field::Composer.state(&workspace, cx).clear(cx);
    assert!(!asks_as(&workspace, cx, PASTES), "the user said yes");
    copy_as(&workspace, cx, COPIES, "a plan", input::Copy);
    assert!(asks_as(&workspace, cx, PASTES), "it is a new copy");
}

/// D351: "Kyubi remembers which account a copy was made as": the last one,
/// though another account copied the same words before.
#[gpui::test]
fn the_same_text_copied_by_another_account_is_that_accounts(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    copy_as(&workspace, cx, PASTES, "a plan", input::Copy);
    copy_as(&workspace, cx, COPIES, "a plan", input::Copy);
    assert!(asks_as(&workspace, cx, PASTES), "it was copied elsewhere");
    assert!(!asks_as(&workspace, cx, COPIES), "its own account");
}

/// The same where another program had put these words on the clipboard
/// before the account copied them.
#[gpui::test]
fn a_text_another_program_had_copied_is_the_accounts_once_it_copies_it(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("a plan".to_owned()));
    copy_as(&workspace, cx, COPIES, "a plan", input::Copy);
    assert!(asks_as(&workspace, cx, PASTES));
}

/// D351: "Kyubi remembers which account a copy was made as". The address
/// and the ID of a room, copied from the room info of an account, name a
/// room that this account knows.
#[gpui::test]
fn a_copied_room_address_is_its_accounts(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    let mut unasked = Vec::new();
    for (what, action) in [
        (
            "the address",
            Box::new(info::CopyAddress) as Box<dyn gpui::Action>,
        ),
        ("the ID", Box::new(info::CopyId)),
    ] {
        open(&workspace, cx, COPIES);
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room_info(window, cx);
        });
        cx.run_until_parked();
        workspace.update(cx, |ws, cx| {
            let read = RoomInfoEvent::Read {
                room: RoomKey(1),
                details: Some(Box::new(details())),
            };
            ws.room_info_event(COPIES, read, cx);
        });
        cx.run_until_parked();
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.run_until_parked();
        let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
        assert!(
            copied.is_some_and(|text| text.contains("general")),
            "{what}"
        );
        if !asks_as(&workspace, cx, PASTES) {
            unasked.push(what);
        }
    }
    assert!(unasked.is_empty(), "pasted unasked: {unasked:?}");
}

/// The address of a homeserver's own account page names the server of the
/// account it was asked for.
#[gpui::test]
fn a_copied_account_page_is_its_accounts(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    open(&workspace, cx, PASTES);
    workspace.update_in(cx, |ws, window, cx| {
        let p = ws.open_devices(Some(COPIES + 1), None, window, cx);
        let p = p.expect("the account's page opens");
        let sheet = ws.account_page.devices.get_mut(&p).expect("its devices");
        sheet.page = ServerPage::At {
            address: "https://account.example.org/devices".to_owned(),
        };
        ws.copy_server_page(p, PagePlace::Devices, cx);
    });
    cx.run_until_parked();
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|c| c.text()));
    assert!(copied.is_some_and(|text| text.contains("account.example.org")));
    assert!(asks_as(&workspace, cx, PASTES));
    assert!(!asks_as(&workspace, cx, COPIES), "its own account");
}

/// The same words copied again from a field of the Manage view are that
/// account's from then on.
#[gpui::test]
fn the_same_text_copied_in_the_manage_view_is_its_accounts(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    copy_as(&workspace, cx, COPIES, "a plan", input::Copy);
    open(&workspace, cx, PASTES);
    moderation::open_manage(&workspace, cx, 100);
    let p = panel(&workspace, cx);
    let fields = cx.update(|_, cx| {
        let manage = workspace.read(cx).manage.panel(p).expect("a Manage view");
        (manage.name.clone(), manage.topic.clone())
    });
    for field in [State::Line(fields.0), State::Area(fields.1)] {
        let noted = cx.update(|_, cx| paste_check::noted(cx));
        field.clear(cx);
        cx.simulate_input("a plan");
        act(cx, input::SelectAll);
        act(cx, input::Copy);
        assert_ne!(cx.update(|_, cx| paste_check::noted(cx)), noted);
    }
    assert!(asks_as(&workspace, cx, COPIES), "the last copy was not its");
}

/// A copy or a cut that takes nothing, since nothing is selected or since the
/// field is only to be read, leaves the clipboard whose it was.
#[gpui::test]
fn a_copy_of_nothing_is_nobodys(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    copy_as(&workspace, cx, COPIES, "a plan", input::Copy);
    open(&workspace, cx, PASTES);
    let composer = Field::Composer.state(&workspace, cx);
    for selected in [false, true] {
        focus(&workspace, cx, Field::Composer);
        composer.clear(cx);
        if selected {
            // Other words than those on the clipboard.
            cx.simulate_input("a word");
        }
        act(cx, input::Copy);
        act(cx, input::Cut);
        composer.clear(cx);
        assert!(asks_as(&workspace, cx, PASTES), "it was copied elsewhere");
        assert!(!asks_as(&workspace, cx, COPIES), "its own account");
        open(&workspace, cx, PASTES);
    }
}

/// The dialog a message's text is read in gives a copy and no cut, also
/// where the text is what the clipboard holds.
#[gpui::test]
fn a_text_only_read_is_copied_and_not_cut(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    copy_as(&workspace, cx, COPIES, "hello", input::Copy);
    for (action, copies) in [
        (Box::new(input::Cut) as Box<dyn gpui::Action>, false),
        (Box::new(input::Copy), true),
    ] {
        let p = open(&workspace, cx, PASTES);
        reset(&workspace, cx, vec![message(5)]);
        workspace.update(cx, |ws, _| {
            ws.timeline_ui.entry(p).or_default().selected = Some(RowKey(5));
        });
        act(cx, accounts::SelectText);
        let field = cx.update(|_, cx| workspace.read(cx).text_dialogs.field(p).cloned());
        let field = State::Area(field.expect("the dialog is open"));
        let handle = field.handle(cx);
        cx.update(|window, cx| window.focus(&handle, cx));
        act(cx, input::SelectAll);
        cx.update(|window, cx| window.dispatch_action(action, cx));
        cx.run_until_parked();
        press(cx, "escape");
        assert_eq!(!asks_as(&workspace, cx, PASTES), copies, "its own copy");
    }
}

/// A yes once the field has gone pastes nothing, says so and leaves the copy
/// asked about; the keys stay with the panel.
#[gpui::test]
fn a_yes_for_a_field_that_went_pastes_nothing(cx: &mut TestAppContext) {
    let (workspace, cx, _) = window(cx);
    copy_as(&workspace, cx, COPIES, "a plan", input::Copy);
    let p = open(&workspace, cx, PASTES);
    Field::Caption.open(&workspace, cx);
    focus(&workspace, cx, Field::Caption);
    act(cx, input::Paste);
    assert!(question(&workspace, cx).is_some());
    workspace.update(cx, |ws, cx| {
        ws.review_dialogs.dialogs.remove(&p);
        cx.notify();
    });
    cx.run_until_parked();
    press(cx, "enter");
    assert!(question(&workspace, cx).is_none());
    assert_eq!(Field::Composer.state(&workspace, cx).chars(cx), 0);
    let panel = workspace.update_in(cx, |ws, window, cx| {
        let own = ws.handle_for(ws.layout.focused_panel(), cx);
        own.contains_focused(window, cx)
    });
    assert!(panel, "the keys are the panel's");
    assert!(asks_as(&workspace, cx, PASTES), "nothing was allowed");
}
