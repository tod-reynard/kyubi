// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Asking to join a room
//! ([D740, D741](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Asking to join](../../../../docs/ui-and-keyboard.md#asking-to-join)).
//!
//! Every way into a room hands it to [`Workspace::ask_to_knock`]: the
//! account's homeserver is asked about the room, and the core's `way_in`
//! says what the account can do. Where it can ask, one question opens in the
//! panel it came from, which says who will see what, with a field for a
//! reason. `knock::Confirm` (`y`, `secondary-enter`) sends the request with
//! exactly that reason, `knock::Cancel` (`n`, `escape`) closes the question,
//! and `enter` alone never sends. Everything else is said in the status line
//! or opens the room.
//!
//! A room asked shows a page of its own until somebody answers
//! (`knocking_view.rs`), and afterwards what became of the request, as the
//! account's actor tells it ([`Answered`]).
//!
//! A room's name and a refusal's reason are other people's text and are
//! drawn as such. The user's own reason is in no snapshot, only its length,
//! and the status line names no room.

use std::collections::HashMap;

use gpui::{
    AppContext as _, Context, Entity, Focusable as _, InteractiveElement, Role, WeakEntity, Window,
};
use gpui_base::input::{InputAccessibility, InputState};
use kyubi_core::knocking::{Outcome, WayIn};
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::knocking::{
    KnockCommand, KnockError, KnockOutcome, LookOutcome, Looked, Place, knock_reply, look_reply,
};
use kyubi_matrix::account::requests::{Answered, outcome_name};
use kyubi_matrix::account::rows::{Membership, RoomKey};

use super::create_join::{Arriving, Problem};
use super::link_opener::LINK_WAITS;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::typed_in::{Stand, TypedIn};
use super::{PanelKind, Workspace};

/// The actions about asking to join (D25).
pub mod actions {
    gpui::actions!(
        room,
        [
            /// Ask to join the room shown, again where a request was turned
            /// down.
            AskToJoin,
        ]
    );

    /// The answers to the question before a request to join is sent.
    pub mod question {
        gpui::actions!(
            knock,
            [
                /// Send the request to join, with the reason in the field.
                Confirm,
                /// Close the question and send nothing.
                Cancel,
                /// Put the keys in the field for the reason.
                FocusReason,
                /// Go back from the field to the question's buttons.
                LeaveReason,
            ]
        );
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    use actions::question;
    root.on_action(cx.listener(|this, _: &actions::AskToJoin, w, cx| {
        this.ask_to_join_shown(w, cx);
    }))
    .on_action(cx.listener(|this, _: &question::Confirm, w, cx| {
        this.confirm_knock(w, cx);
    }))
    .on_action(cx.listener(|this, _: &question::Cancel, w, cx| {
        this.cancel_knock(w, cx);
    }))
    .on_action(cx.listener(|this, _: &question::FocusReason, w, cx| {
        this.focus_knock_reason(w, cx);
    }))
    .on_action(cx.listener(|this, _: &question::LeaveReason, w, cx| {
        this.sync_focus(w, cx);
        cx.notify();
    }))
}

/// Where a wish to ask comes from, which is told where nothing can be asked.
pub(super) enum From {
    /// Something pressed in a panel: the status line tells.
    Panel(Box<Stand>),
    /// The navigator's dialog, by its number: it keeps what was typed, and
    /// tells.
    Dialog(u64),
    /// A command, which stays in its composer until the question is there.
    Command {
        typed: Box<TypedIn>,
        /// Whether it came with `--yes`: nothing is asked before the request
        /// goes out.
        yes: bool,
    },
}

/// A wish to ask to join a room.
pub(super) struct Wish {
    /// The panel it comes from, where the question is drawn.
    pub(super) panel: u64,
    /// The account that asks, by its index.
    pub(super) account: usize,
    pub(super) place: Place,
    /// Whether the homeserver refused a join as forbidden just now.
    pub(super) join_refused: bool,
    /// The reason to start with.
    pub(super) reason: String,
    pub(super) from: From,
}

/// The open question.
pub(super) struct Knock {
    /// Which of the window's questions it is, so that an answer never
    /// reaches a later one.
    id: u64,
    /// The panel it is drawn in, by its `PanelId`.
    panel: u64,
    pub(super) account: usize,
    place: Place,
    /// The room the question is about: an alias may lead to another one by
    /// the time the user agrees.
    room: Option<RoomKey>,
    /// The room's name, where its homeserver gave one. Text other people
    /// wrote.
    pub(super) name: Option<String>,
    pub(super) reason: Entity<InputState>,
    /// Whether the request is out.
    pub(super) sending: bool,
    /// Whether it came from a command, whose composer gets the keys back.
    command: bool,
}

/// What the window keeps of asking to join.
#[derive(Default)]
pub(super) struct KnockUi {
    question: Option<Knock>,
    /// Counts questions, and never starts again.
    count: u64,
    /// Looks and requests that have no answer yet, for the idle signal.
    pending: usize,
    /// What became of the account's requests, for the pages of their rooms.
    answered: HashMap<(usize, RoomKey), Answered>,
}

impl KnockUi {
    pub(super) const fn pending(&self) -> usize {
        self.pending
    }

    /// The question drawn in panel `panel`.
    pub(super) fn question(&self, panel: u64) -> Option<&Knock> {
        self.question.as_ref().filter(|q| q.panel == panel)
    }

    /// What became of the request to join `at`, until the account asks
    /// again or is in the room.
    pub(super) fn answered(&self, at: (usize, RoomKey)) -> Option<&Answered> {
        self.answered.get(&at)
    }

    /// Forgets the question of a panel that is gone. `live` lists the open
    /// panels' raw IDs.
    pub(super) fn keep(&mut self, live: &[u64]) {
        self.question.take_if(|q| !live.contains(&q.panel));
    }

    /// Forgets what became of the requests of `account` to join the rooms it
    /// is in by now, of which `joined` tells: an invitation that comes after
    /// it left such a room again answers no request.
    pub(super) fn over(&mut self, account: usize, joined: impl Fn(RoomKey) -> bool) {
        self.answered
            .retain(|(a, room), _| *a != account || !joined(*room));
    }

    /// Forgets the removed account `account`.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.question.take_if(|q| q.account == account);
        self.answered.retain(|(a, _), _| *a != account);
    }

    /// The panels the state names, for the workspace walk's check.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![(
            "knocking.question",
            self.question.iter().map(|q| q.panel).collect(),
        )]
    }
}

/// The view model of the question before a request to join.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KnockSnap {
    /// The panel it stands in.
    pub panel: u64,
    /// Whether it names the room.
    pub named: bool,
    /// Whether the request is out.
    pub sending: bool,
    /// How many characters the reason has.
    pub reason_chars: usize,
}

/// What the status line says where the question would break into what the
/// user does by now.
const GONE_ON: &str = "Refused: you went on to something else before the homeserver answered; ask \
                       to join again";

/// What the status line says where there is nothing to ask; `None` where the
/// room opens instead.
const fn no_question(way: WayIn) -> Option<&'static str> {
    match way {
        WayIn::Ask | WayIn::Open | WayIn::Invitation | WayIn::Waiting => None,
        WayIn::Barred => Some("this account is banned from the room"),
        WayIn::Join => Some("this room can be joined without asking"),
        WayIn::Closed => Some("the room does not let this account join; it may need an invitation"),
    }
}

/// What the status bar says of an outcome; `None` for what the user did
/// themselves.
const fn outcome_text(outcome: Outcome) -> Option<&'static str> {
    match outcome {
        Outcome::LetIn => Some("You were let in to a room you asked to join: accept to join it"),
        Outcome::Joined => Some("You are in a room you asked to join"),
        Outcome::TurnedDown => Some("Your request to join a room was turned down"),
        Outcome::Banned => {
            Some("Your request to join a room was turned down, and this account was banned from it")
        }
        Outcome::Ended => Some("A request to join a room does not wait any more"),
        Outcome::Withdrawn => None,
    }
}

impl Workspace {
    /// Asks to join a room, after a question, or says why that is not
    /// possible or not needed. For every way into a room.
    pub(super) fn ask_to_knock(
        &mut self,
        wish: Wish,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.notify();
        // The answer to a join may have come late already.
        if let From::Panel(stand) = &wish.from
            && !self.stands(stand, window, cx)
        {
            self.status = Some(StatusLine::refused(GONE_ON));
            return;
        }
        let (done, answer) = look_reply();
        let command = Command::Knock(KnockCommand::Look {
            place: wish.place.clone(),
            join_refused: wish.join_refused,
            done,
        });
        if !self.send_knock(wish.account, command) {
            self.tell_no_knock(&wish.from, "the account is not connected");
            return;
        }
        self.status = Some("Asking the homeserver about the room…".into());
        self.knocking.pending += 1;
        self.data_revision += 1;
        cx.spawn_in(window, async move |this, cx| {
            let looked = answer.await.ok();
            let _updated = this.in_place(cx, |this, window, cx| {
                this.knocking.pending = this.knocking.pending.saturating_sub(1);
                this.status = None;
                this.data_revision += 1;
                cx.notify();
                this.looked_at_room(wish, looked, window, cx);
            });
        })
        .detach();
    }

    /// Sends `command` to `account`'s actor. Whether it went out.
    fn send_knock(&self, account: usize, command: Command) -> bool {
        self.accounts
            .get(account)
            .filter(|model| !model.removed)
            .is_some_and(|model| model.handle.command(command).is_ok())
    }

    /// Says where `from` is looked at that nothing is asked, and why.
    fn tell_no_knock(&mut self, from: &From, why: &str) {
        match from {
            From::Dialog(id) => {
                let text = super::create_join::sentence(why);
                self.create_failed(*id, Problem::Link(text));
            }
            From::Command { .. } => {
                self.status = Some(StatusLine::failed(format!("/knock: {why}")));
            }
            From::Panel(_) => {
                self.status = Some(StatusLine::failed(super::create_join::sentence(why)));
            }
        }
    }

    /// The homeserver answered about the room of `wish`; `None` where the
    /// account stopped before that.
    fn looked_at_room(
        &mut self,
        wish: Wish,
        looked: Option<LookOutcome>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let looked = match looked {
            Some(Ok(looked)) => looked,
            Some(Err(error)) => return self.tell_no_knock(&wish.from, &error.to_string()),
            None => return self.tell_no_knock(&wish.from, "the account is not connected"),
        };
        if let Some(why) = no_question(looked.way) {
            return self.tell_no_knock(&wish.from, why);
        }
        // The account's panel may be another one's by now, and the user may
        // have gone on to something else, which the question would cover.
        let stays = match &wish.from {
            From::Command { typed, .. } => self.goes_on(typed, window, cx),
            From::Dialog(id) => self
                .navigator
                .create
                .as_ref()
                .is_some_and(|dialog| dialog.id == *id),
            From::Panel(stand) => self.stands(stand, window, cx),
        };
        if !stays {
            self.status = Some(StatusLine::refused(GONE_ON));
            return;
        }
        if looked.way == WayIn::Ask {
            return self.open_knock(wish, looked, window, cx);
        }
        // The room's own panel has the invitation, the request or the room.
        self.knock_over(wish.from, window, cx);
        if let Some(room) = looked.room {
            self.open_room(wish.account, room, OpenKind::Target, window, cx);
        }
    }

    /// Closes what the wish came from: the dialog, or the command in its
    /// composer. Whether that was a command, and whether it said `--yes`.
    fn knock_over(
        &mut self,
        from: From,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> (bool, bool) {
        match from {
            From::Panel(_) => (false, false),
            From::Dialog(_) => {
                self.navigator.create = None;
                (false, false)
            }
            From::Command { typed, yes } => {
                self.take_command(*typed, window, cx);
                (true, yes)
            }
        }
    }

    /// Opens the question.
    fn open_knock(
        &mut self,
        wish: Wish,
        looked: Looked,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (command, yes) = self.knock_over(wish.from, window, cx);
        let view = self.panel_view_name(self.layout.focused_panel());
        let id = format!("kyubi.panel.{view}.{}.knock.reason", wish.panel);
        let reason = cx.new(|cx| {
            let mut state = InputState::new(window, cx).placeholder("Who you are, or why");
            state.set_value(wish.reason, window, cx);
            state.set_accessibility(
                InputAccessibility::new(Some(Role::TextInput))
                    .with_label(Some("Reason".into()))
                    .with_accessibility_id(Some(id.into()))
                    .with_value_exposed(false),
            );
            state
        });
        self.knocking.count += 1;
        self.knocking.question = Some(Knock {
            id: self.knocking.count,
            panel: wish.panel,
            account: wish.account,
            place: wish.place,
            room: looked.room,
            name: looked.name,
            reason,
            sending: false,
            command,
        });
        self.data_revision += 1;
        // The question takes the keys from the composer, the filter or the
        // member list.
        self.activate_sidebar(wish.panel, false);
        self.sync_focus(window, cx);
        cx.notify();
        if yes {
            self.confirm_knock(window, cx);
        }
    }

    /// `room::AskToJoin`: about the room the focused panel shows.
    fn ask_to_join_shown(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(panel) else {
            return self.refuse(
                "Refused: this asks about the room shown; for another one there is /knock",
                cx,
            );
        };
        if self.holds_the_keys() || self.question_waits(panel.raw()) {
            return self.refuse(LINK_WAITS, cx);
        }
        let wish = Wish {
            panel: panel.raw(),
            account,
            place: Place::Room(room),
            join_refused: true,
            reason: String::new(),
            from: From::Panel(Box::new(self.stand(panel, window, cx))),
        };
        self.ask_to_knock(wish, window, cx);
    }

    /// Whether a panel of `room` shows a request that came to an end and
    /// can be made again.
    pub(super) fn request_ended(&self, account: usize, room: RoomKey) -> bool {
        self.invitation_gone(account, room)
            && self
                .knocking
                .answered((account, room))
                .is_some_and(|answered| {
                    matches!(
                        answered.outcome,
                        Outcome::TurnedDown | Outcome::Withdrawn | Outcome::Ended
                    )
                })
    }

    /// Whether `room::AskToJoin` can do something in the focused panel.
    pub(super) fn may_ask_again(&self) -> bool {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Timeline(account, room) => self.request_ended(account, room),
            _ => false,
        }
    }

    /// The question in the focused panel, or word that there is none.
    fn focused_knock(&mut self, cx: &mut Context<'_, Self>) -> Option<&mut Knock> {
        let panel = self.layout.focused_panel().raw();
        if self.knocking.question(panel).is_none() {
            self.refuse(
                StatusLine::refused("Refused: no request to join is asked about"),
                cx,
            );
            return None;
        }
        self.knocking.question.as_mut()
    }

    /// `knock::FocusReason`.
    fn focus_knock_reason(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_knock(cx) else {
            return;
        };
        let handle = question.reason.clone().read(cx).focus_handle(cx);
        window.focus(&handle, cx);
        cx.notify();
    }

    /// `knock::Cancel`. A request that is out goes on, and the status bar
    /// says how it went.
    fn cancel_knock(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.focused_knock(cx).is_some() {
            self.close_knock(window, cx);
        }
    }

    fn close_knock(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.knocking.question.take() else {
            return;
        };
        self.data_revision += 1;
        if question.command {
            self.keys_to_composer(question.panel, window, cx);
        } else if self.layout.focused_panel().raw() == question.panel {
            self.sync_focus(window, cx);
        }
        cx.notify();
    }

    /// `knock::Confirm`: sends the request the question names, with the
    /// reason it shows.
    fn confirm_knock(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(question) = self.focused_knock(cx) else {
            return;
        };
        if question.sending {
            return self.refuse(
                StatusLine::refused("Refused: the homeserver has not answered yet"),
                cx,
            );
        }
        let (id, account) = (question.id, question.account);
        let (done, answer) = knock_reply();
        let command = Command::Knock(KnockCommand::Ask {
            place: question.place.clone(),
            named: question.room,
            reason: question.reason.clone().read(cx).value().trim().to_owned(),
            confirmed: true,
            done,
        });
        if !self.send_knock(account, command) {
            return self.refuse(StatusLine::failed("The account is not connected"), cx);
        }
        if let Some(question) = self.knocking.question.as_mut() {
            question.sending = true;
        }
        self.status = None;
        self.notice = None;
        self.knocking.pending += 1;
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this: WeakEntity<Self>, cx| {
            let outcome = answer.await.ok();
            let _updated = this.in_place(cx, |this, window, cx| {
                this.knocking.pending = this.knocking.pending.saturating_sub(1);
                this.data_revision += 1;
                cx.notify();
                this.knocked(id, account, outcome, window, cx);
            });
        })
        .detach();
    }

    /// What came of the request of question `id`; `None` where the account
    /// stopped before it answered.
    fn knocked(
        &mut self,
        id: u64,
        account: usize,
        outcome: Option<KnockOutcome>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let focused = self.layout.focused_panel().raw();
        let open = self.knocking.question.as_mut().filter(|q| q.id == id);
        let stays = open.as_ref().is_some_and(|q| q.panel == focused);
        let room = match outcome {
            Some(Ok(room)) => room,
            failed => {
                // The question stays with its reason, for another try.
                if let Some(question) = open {
                    question.sending = false;
                }
                let why = match failed {
                    Some(Err(KnockError::Unclear)) => {
                        "No answer came back: the request may have been sent".to_owned()
                    }
                    Some(Err(error)) => format!("The request was not sent: {error}"),
                    _ => "The account is not connected".to_owned(),
                };
                self.status = Some(StatusLine::failed(why));
                return;
            }
        };
        self.knocking.answered.remove(&(account, room));
        if open.is_some() {
            self.close_knock(window, cx);
        }
        self.navigator.arriving = Some(Arriving::new(account, room, false));
        // Focus moves only on what the user does (D11): not once they have
        // gone on to something else.
        if stays {
            self.open_room(account, room, OpenKind::Target, window, cx);
        }
        // Said last: a room that opens takes the line of the one before it.
        self.notice = Some("Asked to join the room".into());
    }

    /// A request of `account` came to an end, or was made again.
    pub(super) fn request_answered(
        &mut self,
        account: usize,
        answered: Answered,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(text) = outcome_text(answered.outcome) {
            self.notice = Some(text.into());
        }
        self.knocking
            .answered
            .insert((account, answered.room), answered);
        self.data_revision += 1;
        cx.notify();
    }

    /// After a change of `account`'s list of rooms.
    pub(super) fn forget_answers_of_joined(&mut self, account: usize) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        self.knocking.over(account, |room| {
            Self::timeline_entry(model, room).is_some_and(|e| e.membership == Membership::Joined)
        });
    }

    /// Whether `account` asked to join `room` and was let in, for the page
    /// of the invitation that this is.
    pub(super) fn was_let_in(&self, account: usize, room: RoomKey) -> bool {
        self.knocking
            .answered((account, room))
            .is_some_and(|answered| answered.outcome == Outcome::LetIn)
    }

    /// The open question, for the snapshot.
    pub(super) fn knock_snap(&self, cx: &gpui::App) -> Option<KnockSnap> {
        let question = self.knocking.question.as_ref()?;
        Some(KnockSnap {
            panel: question.panel,
            named: question.name.is_some(),
            sending: question.sending,
            reason_chars: question.reason.read(cx).value().chars().count(),
        })
    }

    /// What became of the request to join `room`, by its name in a snapshot.
    pub(super) fn answered_name(&self, account: usize, room: RoomKey) -> Option<&'static str> {
        let answered = self.knocking.answered((account, room))?;
        Some(outcome_name(answered.outcome))
    }
}
