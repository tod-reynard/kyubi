// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Editing and deleting messages in a timeline or thread panel
//! ([D250](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#the-composer)).
//!
//! An edit is written in the panel's composer. The draft that was there,
//! with its reply target, waits in the core's [`Mode`] and comes back when
//! the edit is sent or cancelled (ME-5, ME-6). Which message may be edited,
//! which one `up` takes, what `enter` does with the edit, and whether a
//! message is redacted or taken back from the send queue are the core's
//! too (`kyubi_core::message_edit`); the actor asks it again with the
//! message as the SDK has it.
//!
//! Deleting asks first, in a dialog that names the account the redaction
//! goes out as. So the send-as check needs no second question
//! (`writing.composer.confirm_send`), and for a row another account's key
//! decrypted the dialog carries that warning (KS-24, D46).

use std::collections::HashMap;

use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement as _, KeyContext, ParentElement as _, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Window, div,
};
use gpui_base::input::{Input, InputAccessibility, InputState, TextareaState};
use kyubi_core::key_pool::{RowAction, needs_confirmation};
use kyubi_core::layout::PanelId;
use kyubi_core::message_edit::{
    Deletion, MessageKind, Mode, Standing, Submit, begin_edit, deletion, end_edit, last_editable,
    may_edit, submit_edit,
};
use kyubi_matrix::account::actor::{Command, SendError};
use kyubi_matrix::account::edits::{Change, ChangeMessage, Place, Replaces};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, SendState, TimelineRow, may_hold_spoiler,
};
use kyubi_matrix::account::send_as::{SendAs, Target};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::storage::AcctId;

use super::drafts::ReplyTo;
use super::messages_at::MessagesAt;
use super::read_only::REFUSED;
use super::row_actions::provenance;
use super::send_as::{PendingSend, SEND_WAITS, hold_in};
use super::send_key::ENTER_BREAKS;
use super::several_messages::MessageAct;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::unsent::NO_ROW;
use super::{Step, Workspace};
use crate::accounts::{Reader, Text, composer};
use crate::edit_source::starting_draft;
use crate::snapshot::DeletionSnap;
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// The actions on a message, and those of the deletion's question.
pub mod actions {
    gpui::actions!(
        timeline,
        [
            /// Edit the selected message in the composer; the draft there
            /// waits until the edit is sent or cancelled.
            EditMessage,
            /// Delete the selected message for everybody, after a question.
            DeleteMessage,
        ]
    );

    gpui::actions!(
        composer,
        [
            /// Edit the account's latest message that can be edited.
            EditLast,
        ]
    );

    gpui::actions!(
        delete_message,
        [
            /// Delete the message.
            Confirm,
            /// Keep the message.
            Cancel,
        ]
    );
}

/// What an edit puts aside: the composer's draft and its reply target.
#[derive(Clone, Debug, Default)]
struct Held {
    text: DraftText,
    reply: Option<ReplyTo>,
}

/// An edit in a panel's composer.
struct Open {
    /// The row it edits and the draft that waits.
    mode: Mode<Held>,
    /// The panel's messages, so that an edit never goes to another room.
    at: MessagesAt,
    /// What of the message it replaces.
    kind: MessageKind,
    /// What it started from.
    start: DraftText,
    /// Whether the room's composer read Markdown when the edit began.
    markdown: bool,
    /// The edit on its way to the actor: its number and what it says. The
    /// answer finds it by the number, since a sync may give the row another
    /// key meanwhile and a loaded layout the panel another number.
    sending: Option<(u64, DraftText)>,
}

/// The message a question is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum About {
    /// A row of the panel.
    Row(RowKey),
    /// The message that holds back the room's sends
    /// ([`Held::id`](kyubi_matrix::account::held::Held::id)), which may be in
    /// no row.
    Held(u64),
}

/// A deletion that waits for the user's answer.
struct Asked {
    at: MessagesAt,
    about: About,
    what: Deletion,
    /// Whether the message is the account's own.
    own: bool,
    /// Whether another account's key decrypted the message (KS-24).
    pooled: bool,
    /// That account, where the row names it.
    by: Option<AcctId>,
    /// Whether an edit emptied of its text asked.
    from_edit: bool,
    /// The field for a reason, where the homeserver deletes the message.
    reason: Option<Entity<InputState>>,
}

/// What the status line says of an edit, a deletion or a message sent again
/// that would have to be confirmed in a panel that no longer shows the room.
const CHANGE_UNCONFIRMED: &str =
    "Nothing was changed: it needed your confirmation, and its panel is gone";

/// The label of the field for a reason.
const REASON: &str = "Reason (optional; everyone in the room can read it)";

/// Names `field`, for a reason, by the panel of `at`.
fn name_reason(field: &Entity<InputState>, at: MessagesAt, cx: &mut App) {
    let id = format!("kyubi.panel.{}.{}.delete.reason", at.view(), at.panel.raw());
    field.update(cx, |field, _| {
        // No value is exposed: it is the user's text.
        field.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(REASON.into()))
                .with_accessibility_id(Some(id.into())),
        );
    });
}

/// A panel's edit and question on their way to another panel.
pub(super) struct Carried {
    edit: Option<Open>,
    asked: Option<Asked>,
}

/// The panels' open edits and deletions, by `PanelId`.
#[derive(Default)]
pub(super) struct EditsUi {
    edits: HashMap<u64, Open>,
    asked: HashMap<u64, Asked>,
    /// The edits of panels that made way for another, by the room or the
    /// thread they are in: the next panel of it goes on with one (D960).
    aside: HashMap<Of, Aside>,
    /// The number of the edit sent last.
    sent: u64,
}

/// Whose messages an edit is among: an account's index, a room, and in it
/// the room's own or a thread's.
pub(super) type Of = (usize, RoomKey, Option<ThreadKey>);

/// An edit no panel shows, with the composer that holds its text.
struct Aside {
    open: Open,
    composer: Entity<TextareaState>,
}

impl EditsUi {
    /// Takes panel `panel`'s edit and question out, for the panel a loaded
    /// layout carries it into.
    pub(super) fn take(&mut self, panel: u64) -> Carried {
        Carried {
            edit: self.edits.remove(&panel),
            asked: self.asked.remove(&panel),
        }
    }

    /// Gives `panel` what another panel had.
    pub(super) fn put(&mut self, panel: PanelId, carried: Carried, cx: &mut App) {
        if let Some(mut open) = carried.edit {
            open.at.panel = panel;
            self.edits.insert(panel.raw(), open);
        }
        if let Some(mut asked) = carried.asked {
            asked.at.panel = panel;
            if let Some(field) = &asked.reason {
                name_reason(field, asked.at, cx);
            }
            self.asked.insert(panel.raw(), asked);
        }
    }

    /// Keeps the edit in panel `panel`, which made way for another panel,
    /// with `composer`, which holds its text.
    pub(super) fn set_aside(&mut self, panel: u64, composer: Entity<TextareaState>) {
        if let Some(open) = self.edits.remove(&panel) {
            let of = (open.at.account, open.at.room, open.at.thread);
            self.aside.insert(of, Aside { open, composer });
        }
    }

    /// Gives `panel`, one that shows the messages of `of`, the edit that was
    /// set aside there, and answers the composer that holds its text.
    pub(super) fn bring_back(&mut self, of: Of, panel: PanelId) -> Option<Entity<TextareaState>> {
        let Aside { mut open, composer } = self.aside.remove(&of)?;
        open.at.panel = panel;
        self.edits.insert(panel.raw(), open);
        Some(composer)
    }

    /// Whether an edit of a message in (`account`, `room`) itself is set
    /// aside.
    #[cfg(test)]
    pub(super) fn waits_in(&self, account: usize, room: RoomKey) -> bool {
        self.aside.contains_key(&(account, room, None))
    }

    /// Drops the edits set aside in `account`'s rooms.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.aside.retain(|(of, ..), _| *of != account);
    }

    /// The panels with an open edit.
    pub(super) fn open(&self) -> Vec<u64> {
        self.edits.keys().copied().collect()
    }

    /// Forgets every panel's edit and question.
    pub(super) fn clear(&mut self) {
        self.edits.clear();
        self.asked.clear();
    }

    /// The row panel `panel` edits.
    pub(super) fn editing(&self, panel: u64) -> Option<RowKey> {
        match self.edits.get(&panel)?.mode {
            Mode::Edit { row, .. } => Some(RowKey(row)),
            Mode::Message => None,
        }
    }

    /// The draft that waits behind panel `panel`'s edit, and the message it
    /// answers.
    pub(super) fn held(&self, panel: u64) -> Option<(&DraftText, Option<ReplyTo>)> {
        match &self.edits.get(&panel)?.mode {
            Mode::Edit { held, .. } => Some((&held.text, held.reply)),
            Mode::Message => None,
        }
    }

    /// Has the draft that waits behind panel `panel`'s edit be `text`,
    /// answering `reply`.
    pub(super) fn hold(&mut self, panel: u64, text: &DraftText, reply: Option<ReplyTo>) {
        if let Some(Open {
            mode: Mode::Edit { held, .. },
            ..
        }) = self.edits.get_mut(&panel)
            && (&held.text, held.reply) != (text, reply)
        {
            *held = Held {
                text: text.clone(),
                reply,
            };
        }
    }

    /// Whether panel `panel` asks before a deletion.
    pub(super) fn is_asking(&self, panel: u64) -> bool {
        self.asked.contains_key(&panel)
    }

    /// The focus of the field for a reason in panel `panel`'s question.
    pub(super) fn reason_focus(&self, panel: u64, cx: &App) -> Option<FocusHandle> {
        Some(self.reason_field(panel)?.read(cx).focus_handle(cx))
    }

    /// The field for a reason in panel `panel`'s question.
    pub(super) fn reason_field(&self, panel: u64) -> Option<&Entity<InputState>> {
        self.asked.get(&panel)?.reason.as_ref()
    }

    /// Moves what names a row of (`account`, `room`)'s timeline to the row
    /// that now stands for its event, where `carried` names one.
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        let here = |at: MessagesAt| (at.account, at.room) == (account, room) && at.thread.is_none();
        let moved = |key: &mut RowKey| {
            if let Some(to) = carried.get(&key.0) {
                *key = RowKey(*to);
            }
        };
        let aside = self.aside.values_mut().map(|aside| &mut aside.open);
        for open in self.edits.values_mut().chain(aside) {
            if !here(open.at) {
                continue;
            }
            if let Mode::Edit { row, held } = &mut open.mode {
                if let Some(to) = carried.get(row) {
                    *row = *to;
                }
                if let Some(reply) = &mut held.reply {
                    moved(&mut reply.row);
                }
            }
        }
        for asked in self.asked.values_mut().filter(|asked| here(asked.at)) {
            if let About::Row(row) = &mut asked.about {
                moved(row);
            }
        }
    }

    /// [`Self::reason_focus`] where the question opens with the keys in the
    /// field: for somebody else's message. The question about an own message
    /// keeps them, since a reason is seldom wanted there (D463).
    pub(super) fn keys_in_reason(&self, panel: u64, cx: &App) -> Option<FocusHandle> {
        self.asked.get(&panel).filter(|asked| !asked.own)?;
        self.reason_focus(panel, cx)
    }

    /// The panels this keeps state for, by what it keeps, for the workspace
    /// walk's check that each names a live panel.
    #[cfg(test)]
    pub(super) fn panel_keys(&self) -> Vec<(&'static str, Vec<u64>)> {
        vec![
            ("EditsUi.edits", self.edits.keys().copied().collect()),
            ("EditsUi.asked", self.asked.keys().copied().collect()),
        ]
    }
}

/// Where a row's message stands with the homeserver, as the core reads it.
fn standing(row: &TimelineRow) -> Standing {
    match row.send_state {
        SendState::Remote | SendState::Sent => Standing::Held,
        SendState::Sending => Standing::Sending,
        SendState::Failed(_) => Standing::Failed,
    }
}

/// What an edit of a row replaces.
fn replaces(row: &TimelineRow) -> Replaces {
    row.source
        .as_ref()
        .map_or(Replaces::Nothing, |source| source.replaces)
}

/// Whether a row's message may be edited (ME-1). A row the key pool
/// decrypted is not one the account's own client reads.
pub(super) fn editable(row: &TimelineRow) -> bool {
    let readable = matches!(row.content, RowContent::Message { .. }) && row.pool.is_none();
    may_edit(row.own, readable, replaces(row).kind(), standing(row))
}

/// Whether a row shows a message, which a deleted one no longer does.
fn deletable(row: &TimelineRow) -> bool {
    match row.content {
        RowContent::Message { .. }
        | RowContent::Undecryptable
        | RowContent::Typed { .. }
        | RowContent::OtherMessageLike { .. }
        | RowContent::UnknownMsgType { .. } => true,
        RowContent::Other | RowContent::Virtual(_) | RowContent::Change(_) => false,
    }
}

/// The question before a deletion: who deletes what, for whom, and what it
/// tells the room where another account's key decrypted the message.
fn question(asked: &Asked, account: &str, by: Option<&str>) -> String {
    let mut text = match (asked.what, asked.own) {
        (Deletion::Discard, _) => {
            format!("Take back this message of {account}? It has not been sent yet.")
        }
        (_, true) => format!(
            "Delete this message as {account}? The homeserver removes it for everybody in the \
             room, and it cannot be brought back."
        ),
        (_, false) => format!(
            "Delete another member's message as {account}? The homeserver removes it for \
             everybody in the room, and it cannot be brought back. A reason is not encrypted: \
             the room's members and servers can read it."
        ),
    };
    if let Some(by) = by {
        text = format!(
            "{text} It was decrypted with keys from {by}: the room's members and servers will \
             see {account} delete a message it had no key for, which can link the two accounts."
        );
    }
    text
}

/// The text an edit of `row` starts from (ME-4) where the room's composer
/// reads Markdown or not, or `None` where it would show what the message
/// hides.
fn edit_draft_of(row: &TimelineRow, markdown: bool) -> Option<DraftText> {
    let RowContent::Message { body, .. } = &row.content else {
        return None;
    };
    if replaces(row) == (Replaces::Caption { given: false }) {
        return Some(DraftText::default());
    }
    let html = row.rich_html();
    let hides = html.is_some_and(|html| may_hold_spoiler(html));
    starting_draft(body, html.map(|html| &**html), hides, markdown)
}

impl Workspace {
    /// What deleting `row` of `at` does (ME-8).
    fn deletion_of(&self, at: MessagesAt, row: &TimelineRow) -> Deletion {
        self.deletion_in(at.account, at.room, row)
    }

    fn deletion_in(&self, account: usize, room: RoomKey, row: &TimelineRow) -> Deletion {
        let rights = self
            .accounts
            .get(account)
            .and_then(|model| model.redact_rights.get(&room))
            .copied()
            .unwrap_or_default();
        deletion(
            row.own,
            deletable(row),
            standing(row),
            rights.own,
            rights.others,
        )
    }

    /// Whether account `account` may have `row` of `room`, which its
    /// homeserver has, deleted.
    pub(super) fn may_delete(&self, account: usize, room: RoomKey, row: &TimelineRow) -> bool {
        matches!(self.deletion_in(account, room, row), Deletion::Redact)
    }

    /// Whether the message's menu offers to delete `row` of `at`.
    pub(super) fn offers_deletion(&self, at: MessagesAt, row: &TimelineRow) -> bool {
        !matches!(self.deletion_of(at, row), Deletion::No)
    }

    /// Whether the palette offers to edit and to delete the selected
    /// message.
    pub(super) fn message_changes_offered(&self) -> (bool, bool) {
        self.focused_message().map_or((false, false), |(at, row)| {
            (editable(row), self.offers_deletion(at, row))
        })
    }

    /// Whether the focused panel has a message `composer::EditLast` edits.
    pub(super) fn has_editable(&self) -> bool {
        self.messages_at(self.layout.focused_panel())
            .and_then(|at| self.rows_at(at))
            .is_some_and(|rows| rows.iter().any(editable))
    }

    /// `timeline::EditMessage`: edits the focused panel's selected message.
    pub(super) fn edit_selected(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((at, row)) = self.focused_message() else {
            return self.refuse("Refused: select a message first", cx);
        };
        let row = row.clone();
        self.start_edit(at, &row, window, cx);
    }

    /// `composer::EditLast`: edits the latest message of the focused panel
    /// that may be edited (ME-3).
    pub(super) fn edit_last(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(at) = self.messages_at(self.layout.focused_panel()) else {
            return self.refuse("Refused: go to a room first", cx);
        };
        let row = self.rows_at(at).and_then(|rows| {
            let flags: Vec<bool> = rows.iter().map(editable).collect();
            last_editable(&flags).and_then(|n| rows.get(n)).cloned()
        });
        let Some(row) = row else {
            // There `up` is a way to the messages too (D568).
            if Self::composer_ends_messages(cx) {
                return self.leave_composer(at.panel, Step::Prev, window, cx);
            }
            return self.refuse("Refused: no message of yours here can be edited", cx);
        };
        self.choose_message(at, row.key, cx);
        self.start_edit(at, &row, window, cx);
    }

    fn start_edit(
        &mut self,
        at: MessagesAt,
        row: &TimelineRow,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !editable(row) {
            let why = if row.own {
                "Refused: this message cannot be edited"
            } else {
                "Refused: only your own messages can be edited"
            };
            return self.refuse(why, cx);
        }
        if self.refuse_read_only(at.panel, cx) {
            return;
        }
        let panel = at.panel.raw();
        let open = self.edits.edits.get(&panel);
        // Until the actor answers, the draft in the composer is still the
        // one being sent.
        if self.sending_at(at) || open.is_some_and(|open| open.sending.is_some()) {
            return self.refuse("Refused: a message is still being sent", cx);
        }
        // So is one that waits for the user's confirmation.
        if self.send_waits_at(at) {
            return self.refuse(SEND_WAITS, cx);
        }
        let Some(composer) = self.composer_at(at) else {
            return;
        };
        let target = LookupFor::of(at.thread.as_ref());
        let markdown = self.features.composer_markdown(at.account, at.room, target);
        let Some(start) = edit_draft_of(row, markdown) else {
            return self.refuse(
                "Refused: this message hides text in a way the composer cannot write",
                cx,
            );
        };
        // An edit goes straight to another: the first draft stays aside
        // (ME-5).
        let mode = if let Some(open) = self.edits.edits.remove(&panel) {
            begin_edit(open.mode, row.key.0, Held::default())
        } else {
            let reply = self
                .timeline_ui
                .get_mut(&panel)
                .and_then(|u| u.reply_to.take());
            let text = self.draft_in(&composer, at.account, cx);
            begin_edit(Mode::Message, row.key.0, Held { text, reply })
        };
        self.edits.asked.remove(&panel);
        self.edits.edits.insert(
            panel,
            Open {
                mode,
                at,
                kind: replaces(row).kind(),
                start: start.clone(),
                markdown,
                sending: None,
            },
        );
        self.put_draft(&composer, at.account, &start, window, cx);
        // An edit keeps the panel, as a draft does (D99).
        self.keep_used(panel, cx);
        self.focus_composer_at(at, window, cx);
        self.vim_writes(at.panel, window, cx);
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Focuses the composer of `at`.
    pub(super) fn focus_composer_at(
        &mut self,
        at: MessagesAt,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if at.thread.is_none() {
            self.activate_sidebar(at.panel.raw(), false);
        }
        if let Some(composer) = self.composer_at(at) {
            let handle = gpui::Focusable::focus_handle(composer.read(cx), cx);
            window.focus(&handle, cx);
        }
    }

    /// Whether `panel`'s composer holds an edit.
    pub(super) fn is_editing(&self, panel: u64) -> bool {
        self.edits.editing(panel).is_some()
    }

    /// Whether a send waits for the user's confirmation in the panel of
    /// `at`.
    fn send_waits_at(&self, at: MessagesAt) -> bool {
        let panel = at.panel.raw();
        match at.thread {
            None => self
                .timeline_ui
                .get(&panel)
                .is_some_and(|u| u.send_confirm.is_some()),
            Some(_) => self.threads.waits(panel),
        }
    }

    /// Ends `panel`'s edit and puts the earlier draft and its reply target
    /// back (ME-6). A question about the edit goes with it, so that a
    /// cancelled edit is never sent.
    pub(super) fn end_edit(&mut self, panel: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(open) = self.edits.edits.remove(&panel) else {
            return;
        };
        if let Some(ui) = self.timeline_ui.get_mut(&panel)
            && ui.send_confirm.as_ref().is_some_and(PendingSend::is_edit)
        {
            ui.send_confirm = None;
        }
        self.threads.drop_waiting_edit(panel);
        if self.edits.asked.get(&panel).is_some_and(|a| a.from_edit) {
            self.edits.asked.remove(&panel);
        }
        if let (_, Some(held)) = end_edit(open.mode) {
            if let Some(composer) = self.composer_at(open.at) {
                self.put_draft(&composer, open.at.account, &held.text, window, cx);
            }
            if held.reply.is_some() {
                self.timeline_ui.entry(panel).or_default().reply_to = held.reply;
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Carries out `enter` in the composer of a panel that edits a message
    /// (ME-7), and says whether the panel does.
    pub(super) fn send_edit(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(row) = self.edits.editing(panel) else {
            return false;
        };
        let Some(open) = self.edits.edits.get(&panel) else {
            return false;
        };
        let (at, markdown) = (open.at, open.markdown);
        if open.sending.is_some() {
            return true;
        }
        let Some(composer) = self.composer_at(at) else {
            return true;
        };
        let text = self.draft_in(&composer, at.account, cx);
        match submit_edit(open.kind, text.text.trim().is_empty(), text == open.start) {
            Submit::Leave => self.end_edit(panel, window, cx),
            Submit::AskDelete => self.ask_deletion(at, row, true, window, cx),
            Submit::Send => {
                let change = Change::Edit { text, markdown };
                self.send_change(at, row, change, false, window, cx);
            }
        }
        true
    }

    /// `timeline::DeleteMessage`: asks before deleting the focused panel's
    /// selected message, or its ticked ones.
    pub(super) fn delete_selected(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.act_on_ticked(MessageAct::Delete, window, cx) {
            return;
        }
        let Some((at, row)) = self.focused_message() else {
            return self.refuse("Refused: select a message first", cx);
        };
        let key = row.key;
        self.ask_deletion(at, key, false, window, cx);
    }

    pub(super) fn ask_deletion(
        &mut self,
        at: MessagesAt,
        key: RowKey,
        from_edit: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(row) = self.row_of(at, key) else {
            return self.refuse("Refused: the message is not here any more", cx);
        };
        let what = self.deletion_of(at, row);
        if matches!(what, Deletion::No) {
            return self.refuse("Refused: this account may not delete this message", cx);
        }
        // Taking back what was not sent tells nobody.
        if matches!(what, Deletion::Redact) && self.reads_only(at.panel) {
            return self.refuse(REFUSED, cx);
        }
        let (standing, by) = provenance(row);
        let own = row.own;
        // Taking back what was not sent has nobody to tell.
        let reason = matches!(what, Deletion::Redact).then(|| {
            let field = cx.new(|cx| InputState::new(window, cx).placeholder(REASON));
            name_reason(&field, at, cx);
            field
        });
        let asked = Asked {
            at,
            about: About::Row(key),
            what,
            own,
            pooled: needs_confirmation(RowAction::Delete, standing),
            by: by.map(|(by, _)| by),
            from_edit,
            reason,
        };
        self.put_deletion(asked, window, cx);
    }

    /// Asks before the message `held`, which was not sent and holds back the
    /// room of `at`, is taken back.
    pub(super) fn ask_take_back(
        &mut self,
        at: MessagesAt,
        held: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let asked = Asked {
            at,
            about: About::Held(held),
            what: Deletion::Discard,
            own: true,
            pooled: false,
            by: None,
            from_edit: false,
            reason: None,
        };
        self.put_deletion(asked, window, cx);
    }

    fn put_deletion(&mut self, asked: Asked, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.edits.asked.insert(asked.at.panel.raw(), asked);
        self.status = None;
        // The question takes the keys: focus leaves the composer.
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `delete_message::Confirm`: deletes the message the focused panel asks
    /// about.
    pub(super) fn delete_confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(asked) = self.edits.asked.remove(&panel) else {
            return;
        };
        let reason = asked.reason.and_then(|field| {
            let reason = field.read(cx).value().trim().to_owned();
            (!reason.is_empty()).then_some(reason)
        });
        let (row, change) = match asked.about {
            About::Held(held) => (NO_ROW, Change::GiveUp { held }),
            About::Row(row) => {
                let change = Change::Delete {
                    confirmed: asked.pooled,
                    unsent: matches!(asked.what, Deletion::Discard),
                    reason,
                };
                (row, change)
            }
        };
        // The keys go back to the messages, from the reason's field too.
        self.sync_focus(window, cx);
        // The question named the account, which is what the send-as check
        // asks for.
        self.send_change(asked.at, row, change, true, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `delete_message::Cancel`: keeps the message. An edit that asked goes
    /// on.
    pub(super) fn delete_cancel(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(asked) = self.edits.asked.remove(&panel) else {
            return;
        };
        if asked.from_edit {
            self.focus_composer_at(asked.at, window, cx);
        } else {
            self.sync_focus(window, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Sends `change` of row `row` of `at` to the panel's account; with
    /// `confirmed`, carrying the user's confirmation for that account.
    pub(super) fn send_change(
        &mut self,
        at: MessagesAt,
        row: RowKey,
        change: Change,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = at.panel.raw();
        let Some(model) = self.accounts.get(at.account) else {
            return;
        };
        let acct = model.acct;
        let (done, answer) = kyubi_matrix::account::actor::send_reply();
        let command = Command::ChangeMessage(ChangeMessage {
            send_as: SendAs {
                acct,
                confirmed_for: confirmed.then_some(acct),
            },
            target: Target {
                acct,
                room: at.room,
            },
            place: Place {
                room: at.room,
                thread: at.thread,
                row,
            },
            change: change.clone(),
            done,
        });
        if model.handle.command(command).is_err() {
            return self.refuse("Refused: the account is not connected", cx);
        }
        let mut number = None;
        if let Change::Edit { text, .. } = &change
            && self.edits.editing(panel) == Some(row)
            && let Some(open) = self.edits.edits.get_mut(&panel)
        {
            self.edits.sent += 1;
            number = Some(self.edits.sent);
            open.sending = Some((self.edits.sent, text.clone()));
        }
        self.keep_used(panel, cx);
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(SendError::Gone));
            let _updated = this.in_place(cx, |this, window, cx| match change {
                Change::Edit { .. } => this.edit_answered(number, change, outcome, window, cx),
                Change::Delete { .. } => {
                    this.deletion_answered(at, row, change, outcome, window, cx);
                }
                Change::SendAgain { .. } | Change::GiveUp { .. } => {
                    this.held_answered(at, change, outcome, window, cx);
                }
            });
        })
        .detach();
    }

    /// Carries out the actor's answer to edit `number`: ends the edit once
    /// it is queued, keeps it for the confirmation `writing.composer.confirm_send`
    /// asks for, and otherwise says why it failed, with the edit still open.
    /// An edit cancelled meanwhile asks for nothing more.
    fn edit_answered(
        &mut self,
        number: Option<u64>,
        change: Change,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let is_it =
            |open: &Open| number.is_some() && open.sending.as_ref().map(|(n, _)| *n) == number;
        // One set aside is done with once it is queued as it stands.
        if outcome.is_ok()
            && let Some((place, aside)) = self.edits.aside.iter().find(|(_, a)| is_it(&a.open))
        {
            let now = self.draft_in(&aside.composer, place.0, cx);
            let sent = aside.open.sending.as_ref().map(|(_, text)| text);
            if sent == Some(&now) {
                let place = *place;
                self.edits.aside.remove(&place);
            }
        }
        let aside = self.edits.aside.values_mut().map(|aside| &mut aside.open);
        let open = self
            .edits
            .edits
            .values_mut()
            .chain(aside)
            .find(|open| is_it(open));
        let sent = open.and_then(|open| {
            let Mode::Edit { row, .. } = open.mode else {
                return None;
            };
            let (_, text) = open.sending.take()?;
            if outcome.is_ok() {
                // What was typed on top of it since is the next edit.
                open.start.clone_from(&text);
            }
            Some((open.at, RowKey(row), text))
        });
        match (outcome, sent) {
            (Ok(()), Some((at, _, text))) => {
                let now = self
                    .composer_at(at)
                    .map(|composer| self.draft_in(&composer, at.account, cx));
                if now == Some(text) {
                    self.end_edit(at.panel.raw(), window, cx);
                }
            }
            (Err(SendError::ConfirmSend), Some((at, row, _))) => {
                self.hold_change(at, row, change, window, cx);
            }
            (Ok(()) | Err(SendError::ConfirmSend), None) => {}
            (Err(e), _) => {
                self.status = Some(StatusLine::failed(format!(
                    "The message was not edited: {e}"
                )));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Carries out the actor's answer to a deletion.
    fn deletion_answered(
        &mut self,
        at: MessagesAt,
        row: RowKey,
        change: Change,
        outcome: Result<(), SendError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match outcome {
            // An edit of the message that is gone has nothing left to edit.
            Ok(()) => {
                let panel = at.panel.raw();
                let gone =
                    |open: &Open| matches!(open.mode, Mode::Edit { row: of, .. } if of == row.0);
                self.edits.aside.retain(|(of, room, _), a| {
                    (*of, *room) != (at.account, at.room) || !gone(&a.open)
                });
                if self.messages_at(at.panel) == Some(at) && self.edits.editing(panel) == Some(row)
                {
                    self.end_edit(panel, window, cx);
                }
            }
            Err(SendError::ConfirmSend) => self.hold_change(at, row, change, window, cx),
            Err(e) => {
                self.status = Some(StatusLine::failed(format!(
                    "The message was not deleted: {e}"
                )));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// Keeps `change` behind the panel's confirmation, which takes the keys.
    pub(super) fn hold_change(
        &mut self,
        at: MessagesAt,
        row: RowKey,
        change: Change,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Another layout may have been opened since, whose panel of the same
        // number shows something else.
        if self.messages_at(at.panel) != Some(at) {
            self.status = Some(StatusLine::failed(CHANGE_UNCONFIRMED));
            return;
        }
        if self.hold_send_at(at, PendingSend::Change { at, row, change }) {
            self.status = Some(SEND_WAITS.into());
        }
        self.sync_focus_from(at.panel.raw(), window, cx);
    }

    /// Puts `pending` behind the confirmation of the panel of `at`. Whether
    /// another send waits there, which stays (D70).
    pub(super) fn hold_send_at(&mut self, at: MessagesAt, pending: PendingSend) -> bool {
        let panel = at.panel.raw();
        match at.thread {
            None => {
                let slot = &mut self.timeline_ui.entry(panel).or_default().send_confirm;
                hold_in(slot, pending).is_some()
            }
            Some(_) => self.threads.hold(panel, pending),
        }
    }

    /// The key context of `composer`, panel `panel`'s: `empty` while `up`
    /// there edits the latest message, `completing` while the menu is open,
    /// `enter_breaks` while `enter` starts a new line,
    /// and what Vim's modes add.
    pub(super) fn composer_context(
        &self,
        panel: u64,
        composer: &Entity<TextareaState>,
        cx: &App,
    ) -> KeyContext {
        let mut context = KeyContext::default();
        context.add("Composer");
        if self.completion.open_in(panel).is_some() {
            context.add("completing");
        } else if composer.read(cx).value().is_empty() && !self.is_editing(panel) {
            context.add("empty");
        }
        if self.enter_breaks(panel, cx) {
            context.add(ENTER_BREAKS);
        }
        self.vim_context(composer, &mut context);
        context
    }

    /// Forgets the edits and deletions of panels that are gone or show
    /// something else by now.
    pub(super) fn keep_edits(&mut self) {
        let shown: Vec<MessagesAt> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|panel| self.messages_at(panel))
            .collect();
        self.edits.edits.retain(|_, open| shown.contains(&open.at));
        self.edits
            .asked
            .retain(|_, asked| shown.contains(&asked.at));
    }

    /// The bar over a composer that edits a message, with a button that
    /// cancels the edit.
    pub(super) fn render_edit_bar(&self, p: u64) -> Option<AnyElement> {
        let at = self.edits.edits.get(&p)?.at;
        let t = &self.tokens;
        let text = "Editing a message";
        let base = format!("kyubi.panel.{}.{p}.edit", at.view());
        Some(
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(8.))
                .child(
                    div()
                        .id(SharedString::from(format!("edit-{p}")))
                        .role(Role::Status)
                        .aria_label(text)
                        .accessibility_id(base.clone())
                        .flex_1()
                        .min_w_0()
                        .pl(scaled(8.))
                        .border_l_2()
                        .border_color(t.link)
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child(text),
                )
                .child(self.text_button(
                    p,
                    format!("{base}.cancel"),
                    "Cancel",
                    false,
                    Box::new(composer::Leave),
                ))
                .into_any_element(),
        )
    }

    /// The question's text, as `reader` knows the accounts.
    fn deletion_text(&self, reader: Reader, asked: &Asked) -> String {
        let account = self
            .accounts
            .get(asked.at.account)
            .map_or("", |model| model.name(reader));
        let by = asked.pooled.then(|| match asked.by {
            Some(by) => self.decrypter(reader, by).1,
            None => "another account".to_owned(),
        });
        question(asked, account, by.as_deref())
    }

    /// Panel `p`'s question before a deletion, while it waits.
    pub(super) fn render_deletion(&self, p: u64) -> Option<AnyElement> {
        let asked = self.edits.asked.get(&p)?;
        let t = &self.tokens;
        let text = Text::new(|reader| self.deletion_text(reader, asked));
        let base = format!("kyubi.panel.{}.{p}.delete", asked.at.view());
        let ids: Vec<&str> = self
            .accounts
            .get(asked.at.account)
            .and_then(|model| model.drawn_id())
            .into_iter()
            .collect();
        let confirm = match asked.what {
            Deletion::Discard => "Take back",
            Deletion::Redact | Deletion::No => "Delete",
        };
        Some(
            div()
                .id(SharedString::from(format!("delete-{p}")))
                .role(Role::AlertDialog)
                .aria_label(text.label)
                .accessibility_id(base.clone())
                .my(scaled(5.))
                .px(scaled(11.))
                .py(spaced(8.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(t.border)
                .bg(t.overlay)
                .flex()
                .flex_col()
                .gap(scaled(8.))
                .child(super::navigator_view::id_wrap(
                    &text.drawn,
                    &ids,
                    &format!("delete-{p}-text"),
                ))
                .children(asked.reason.as_ref().map(|field| {
                    div()
                        .key_context("DeleteReason")
                        .text_size(scaled(12.5))
                        .child(Input::new(field))
                }))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .gap(scaled(8.))
                        .child(self.text_button(
                            p,
                            format!("{base}.confirm"),
                            confirm,
                            true,
                            Box::new(actions::Confirm),
                        ))
                        .child(self.text_button(
                            p,
                            format!("{base}.cancel"),
                            "Cancel",
                            false,
                            Box::new(actions::Cancel),
                        )),
                )
                .into_any_element(),
        )
    }

    /// Panel `p`'s question before a deletion, for its snapshot.
    pub(super) fn deletion_snap(&self, p: u64, cx: &App) -> Option<Box<DeletionSnap>> {
        let asked = self.edits.asked.get(&p)?;
        Some(Box::new(DeletionSnap {
            row: match asked.about {
                About::Row(row) => Some(row.0),
                About::Held(_) => None,
            },
            unsent: matches!(asked.what, Deletion::Discard),
            text: self.deletion_text(Reader::Tree, asked),
            reason_chars: asked
                .reason
                .as_ref()
                .map(|field| field.read(cx).value().chars().count()),
        }))
    }
}
