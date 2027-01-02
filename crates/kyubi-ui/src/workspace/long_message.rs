// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The question about a long message
//! ([D670](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Long messages](../../../../docs/ui-and-keyboard.md#long-messages)).
//!
//! The account's actor measures each message and, where
//! `composer.long_messages` says so, answers with
//! [`SendError::Long`](kyubi_matrix::account::actor::SendError::Long)
//! instead of sending it. The panel then asks whether it goes as a file, in
//! the place of the send-as confirmation (`send_as.rs`), so one send waits a
//! panel. The answer sends the same draft again and says how; the draft
//! stays in the composer until it is queued. `send_as::Cancel` goes back to
//! it, and changes no setting whatever the box says.
//!
//! What the box writes, and where, is the core's
//! (`kyubi_core::long_message`, LM-8 and LM-9). Where the value in force
//! comes from is read from the store's report of the room, before the
//! question is shown: the box names the place, so it does not come later.

use gpui::{
    AnyElement, BorrowAppContext as _, Context, Focusable as _, IntoElement as _,
    ParentElement as _, Role, WeakEntity, Window,
};
use kyubi_core::layout::PanelId;
use kyubi_core::long_message::{Choice, Decides, KeepIn, Kept, extension_ok, keep_in, kept};
use kyubi_feature_api::command_line::Parsed;
use kyubi_matrix::account::actor::{Command, SendError};
use kyubi_matrix::account::long_messages::{AsFile, Goes, LongMessage, Loses, SEND_AS_FILE};
use kyubi_matrix::account::mentions::DraftText;
use kyubi_matrix::account::room_settings::RoomChange;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::edit::EditOp;
use kyubi_settings::rooms::RoomSetting;
use kyubi_settings::store::{Origin, Role as LayerRole};
use kyubi_settings::write::{Edit, Target};
use serde_json::Value;

use super::command_table;
use super::paste_check::held;
use super::questions::Answer;
use super::send_as::PendingSend;
use super::status::StatusLine;
use super::{PanelKind, Workspace};
use crate::accounts::{Text, long_message as actions, send_as};
use crate::settings::{RoomReports, SettingsGlobal};
use crate::snapshot::LongMessageSnap;

/// What the status line says to `/paste` where there is nothing to send.
const NO_TEXT: &str = "Refused: /paste: there is no text behind it, and none on the clipboard";

/// What it says where the text would write over another.
const HOLDS_DRAFT: &str =
    "Refused: /paste: the clipboard's text goes into the composer, which holds a draft";

/// What it says once the clipboard's text stands behind `/paste`.
const PASTED: &str = "The clipboard's text is in the message field. Send it to send it as a file";

/// The question about one long message.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct LongAsk {
    /// What is asked about.
    message: LongMessage,
    /// Where the answer can be remembered, if anywhere.
    keep: Option<KeepPlace>,
    /// Whether it will be.
    remember: bool,
}

/// Where a remembered answer is written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum KeepPlace {
    Profile,
    Account,
    Room,
}

impl KeepPlace {
    const fn name(self) -> &'static str {
        match self {
            Self::Profile => "profile",
            Self::Account => "account",
            Self::Room => "room",
        }
    }

    /// What the box beside the answers says.
    const fn label(self) -> &'static str {
        match self {
            Self::Profile => "Remember my choice for this profile",
            Self::Account => "Remember my choice for this account",
            Self::Room => "Remember my choice for this room",
        }
    }
}

impl LongAsk {
    /// The question about `message` in a room whose settings `setting`
    /// reports.
    fn new(message: LongMessage, setting: Option<&RoomSetting>) -> Self {
        // A message that a file would change asks under `automatic` too, so
        // an answer to it is no rule for the others.
        let keep = setting
            .filter(|_| message.loses.is_none())
            .and_then(|setting| keep_in(decides(setting)))
            .map(|place| match place {
                KeepIn::Profile => KeepPlace::Profile,
                KeepIn::Account => KeepPlace::Account,
                KeepIn::Room => KeepPlace::Room,
            });
        Self {
            message,
            keep,
            remember: false,
        }
    }

    /// What it asks.
    pub(super) fn text(&self) -> String {
        let LongMessage {
            characters,
            lines,
            message,
            ..
        } = self.message;
        let lines = match lines {
            1 => String::new(),
            lines => format!(" in {lines} lines"),
        };
        if message {
            format!("This message is long: {characters} characters{lines}. Send it as a file?")
        } else {
            format!(
                "This text is too long for one message: {characters} characters{lines}. \
                 Send it as a file?"
            )
        }
    }

    /// What the message would lose as a file.
    fn note(&self) -> Option<&'static str> {
        Some(match self.message.loses? {
            Loses::Hidden => "In a file, everyone can read the text that the message hides.",
            Loses::Emote => "A file does not say it as something you do.",
            Loses::Notice => "A file is not marked as a notice.",
        })
    }

    /// The question, for a snapshot.
    pub(super) fn snap(&self) -> LongMessageSnap {
        LongMessageSnap {
            text: self.text(),
            note: self.note(),
            message: self.message.message,
            remember_in: self.keep.map(KeepPlace::name),
            remember: self.remember,
        }
    }
}

/// The message `/paste` makes of what it was `given` in `draft`: the text
/// behind it, as a file.
///
/// # Errors
///
/// What is wrong with the file's type, as a refusal says it.
pub(super) fn as_file(given: Parsed, draft: &DraftText) -> Result<DraftText, &'static str> {
    let extension = given
        .text(command_table::AS)
        .map(|typed| typed.trim_start_matches('.').to_ascii_lowercase());
    let fits = |ext: &String| extension_ok(&ext.chars().collect::<Vec<char>>());
    if !extension.as_ref().is_none_or(fits) {
        return Err("--as takes a file extension of up to 8 letters and digits, such as txt");
    }
    let caption = given.text(command_table::CAPTION).map(str::to_owned);
    let mut message = given.rest;
    // The reader starts a text at its first word. What indents that word on
    // a line of its own is part of a program or a log.
    let before = draft.text.strip_suffix(&message.text).unwrap_or_default();
    if let Some((_, indent)) = before.rsplit_once('\n')
        && indent.chars().all(char::is_whitespace)
    {
        message.text.insert_str(0, indent);
        for mention in &mut message.mentions {
            mention.range.start += indent.len();
            mention.range.end += indent.len();
        }
    }
    message.goes = Goes::File(Box::new(AsFile { extension, caption }));
    Ok(message)
}

/// Where the value in force of a setting comes from, for the core.
fn decides(setting: &RoomSetting) -> Decides {
    let inspection = &setting.inspection;
    if inspection.locked || inspection.stands_in() {
        return Decides::Stronger;
    }
    let mut layers = inspection.layers.iter();
    let Some(layer) = layers.find(|layer| layer.role == LayerRole::Winner) else {
        return Decides::Default;
    };
    match (&layer.origin, layer.conditions.is_empty()) {
        (Origin::Application, true) => Decides::Application,
        (Origin::Profile(_), true) => Decides::Profile,
        (Origin::Account(_), true) => Decides::Account,
        (Origin::Room(_), true)
        | (Origin::Space(_), _)
        | (Origin::Application | Origin::Profile(_) | Origin::Account(_), false) => {
            Decides::Narrower
        }
        (Origin::Room(_), false)
        | (
            Origin::Session
            | Origin::CommandLine
            | Origin::UserPolicy
            | Origin::MachinePolicy
            | Origin::Derived
            | Origin::LostBase,
            _,
        ) => Decides::Stronger,
    }
}

/// The question that a send to (`account`, `room`) asks if `refused`, once
/// the store said where its setting comes from; `in_thread` for a send to a
/// thread. `None` for every other refusal.
pub(super) async fn asked(
    workspace: &WeakEntity<Workspace>,
    cx: &mut gpui::AsyncWindowContext,
    (account, room, in_thread): (usize, RoomKey, bool),
    refused: Option<&SendError>,
) -> Option<LongAsk> {
    let Some(SendError::Long(message)) = refused else {
        return None;
    };
    let message = *message;
    let report = workspace.update(cx, |ws, _| {
        ws.ask_room(account, |done| Command::ReportRoomSettings { room, done })
    });
    // An account that has stopped drops the sender, so this ends.
    let reported = match report {
        Ok(report) => matches!(report.await, Ok(Ok(()))),
        Err(_) => false,
    };
    let ask = workspace.update(cx, |ws, cx| {
        let acct = ws.accounts.get(account)?.acct.to_string();
        // A block for threads alone would win over what is written, and the
        // report is the room's.
        if !reported || in_thread && thread_block(cx) {
            return None;
        }
        let report = cx.try_global::<RoomReports>()?.get(&acct, room)?;
        Some(LongAsk::new(message, report.settings.get(SEND_AS_FILE)))
    });
    Some(ask.ok().flatten().unwrap_or(LongAsk::new(message, None)))
}

/// Whether any file sets the setting for threads.
fn thread_block(cx: &gpui::App) -> bool {
    cx.try_global::<SettingsGlobal>().is_none_or(|settings| {
        let sections = settings.0.occurrences(SEND_AS_FILE);
        sections.iter().any(|(_, section)| {
            let conditions = section.condition.as_ref();
            conditions.is_some_and(|all| all.iter().any(|name| name == "thread"))
        })
    })
}

impl Workspace {
    /// The question panel `panel` asks about a long message.
    pub(super) fn long_ask(&self, panel: u64) -> Option<&LongAsk> {
        let here = self.timeline_ui.get(&panel);
        match here.and_then(|ui| ui.send_confirm.as_ref()) {
            Some(PendingSend::Long { ask, .. }) => Some(ask),
            _ => self.threads.long_ask(panel),
        }
    }

    fn long_ask_mut(&mut self, panel: u64) -> Option<&mut LongAsk> {
        let here = self.timeline_ui.get_mut(&panel);
        match here.and_then(|ui| ui.send_confirm.as_mut()) {
            Some(PendingSend::Long { ask, .. }) => Some(ask),
            _ => self.threads.long_ask_mut(panel),
        }
    }

    /// `long_message::ToggleRemember`: ticks the box of the focused panel's
    /// question, or takes the tick away.
    pub(super) fn long_remember(&mut self, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let Some(ask) = self.long_ask_mut(panel).filter(|ask| ask.keep.is_some()) else {
            return;
        };
        ask.remember = !ask.remember;
        self.data_revision += 1;
        cx.notify();
    }

    /// `long_message::SendAsFile` and `long_message::SendAsMessage`: sends
    /// what the focused panel asks about, and remembers the answer if the
    /// box is ticked. What does not fit into a message is not sent as one.
    pub(super) fn long_answer(
        &mut self,
        choice: Choice,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let goes = match choice {
            Choice::File => Goes::File(Box::default()),
            Choice::Message => Goes::Message,
            Choice::Unsaid => return,
        };
        let Some(ask) = self.long_ask(panel.raw()).copied() else {
            return;
        };
        if goes == Goes::Message && !ask.message.message {
            return;
        }
        let (PanelKind::Timeline(account, room) | PanelKind::Thread(account, room, _)) =
            self.panel_kind(panel)
        else {
            return;
        };
        self.status = None;
        if ask.remember
            && let Some(place) = ask.keep
            && let Some(kept) = kept(choice, ask.message.message)
        {
            self.keep_long(account, room, place, kept, window, cx);
        }
        let ui = self.timeline_ui.get_mut(&panel.raw());
        if let Some(PendingSend::Long {
            mut body, reply, ..
        }) = ui.and_then(|ui| ui.send_confirm.take())
        {
            body.goes = goes;
            let pending = PendingSend::Text { body, reply };
            self.dispatch_send(panel.raw(), account, room, pending, false, window, cx);
        } else {
            self.thread_long_answer(panel, goes, window, cx);
        }
        self.write_again(panel, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Gives the composer of `panel` the keys back, which the question took.
    pub(super) fn write_again(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(at) = self.messages_at(panel) {
            self.focus_composer_at(at, window, cx);
        }
    }

    /// Writes a remembered answer to `composer.long_messages.send_as_file`.
    /// The message goes out as the user said whether or not this is saved.
    fn keep_long(
        &mut self,
        account: usize,
        room: RoomKey,
        place: KeepPlace,
        kept: Kept,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (value, now) = match kept {
            Kept::Automatic => ("automatic", "now go as files"),
            Kept::Off => ("off", "are no longer sent as files"),
        };
        let said = format!(
            "Long messages {now}, by the settings of this {}",
            place.name()
        );
        let unsaved = |why: String| StatusLine::failed(format!("Your choice was not saved: {why}"));
        let Some(model) = self.accounts.get(account).filter(|m| !m.removed) else {
            return;
        };
        let target = match place {
            KeepPlace::Profile => Target::Profile(self.window_profile().to_owned()),
            KeepPlace::Account => Target::Account(model.acct.to_string()),
            KeepPlace::Room => {
                let changes = vec![RoomChange {
                    key: SEND_AS_FILE.to_owned(),
                    value: Some(Value::from(value)),
                }];
                let changed = self.ask_room(account, |done| Command::ChangeRoomSettings {
                    room,
                    changes,
                    done,
                });
                cx.spawn_in(window, async move |this, cx| {
                    let answer = super::room_settings::in_words(changed.await);
                    let _gone = this.update(cx, |ws, cx| {
                        ws.status = Some(answer.map_or_else(unsaved, |()| said.into()));
                        cx.notify();
                    });
                })
                .detach();
                return;
            }
        };
        if !cx.has_global::<SettingsGlobal>() {
            return;
        }
        let edit = Edit {
            target,
            condition: None,
            key: SEND_AS_FILE.to_owned(),
            op: EditOp::Set(Value::from(value)),
        };
        let written = cx.update_global::<SettingsGlobal, _>(|settings, _| settings.0.write(&edit));
        self.status = Some(match written {
            Ok(()) => said.into(),
            Err(why) => unsaved(why.to_string()),
        });
        self.refresh_markers(cx);
    }

    /// `/paste` with no text behind it: puts the clipboard's there, by the
    /// field's own paste, which asks before a text copied as another account
    /// (D351). The user sees what would be sent, and sends it. `body` is the
    /// command, which stands in the composer already or was run by an
    /// action; a draft or an edit is not written over.
    pub(super) fn paste_behind(
        &mut self,
        account: usize,
        body: &DraftText,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        if self.refuse_read_only(panel, cx) {
            return;
        }
        let composer = self.composers.get(&panel.raw()).cloned();
        let Some(composer) = composer.or_else(|| self.thread_composer(panel)) else {
            return;
        };
        let holds = self.draft_in(&composer, account, cx);
        if self.is_editing(panel.raw()) || !holds.text.is_empty() && holds != *body {
            return self.refuse(HOLDS_DRAFT, cx);
        }
        let text = held(cx).filter(|text| !text.trim().is_empty());
        let Some(text) = text else {
            return self.refuse(NO_TEXT, cx);
        };
        let mut draft = body.clone();
        draft.text.truncate(body.text.trim_end().len());
        // A text that starts with a dash is not a flag.
        if text.trim_start().starts_with('-') && !draft.text.ends_with(" --") {
            draft.text.push_str(" --");
        }
        draft.text.push('\n');
        self.put_draft(&composer, account, &draft, window, cx);
        let field = composer.read(cx).focus_handle(cx);
        window.focus(&field, cx);
        self.status = Some(PASTED.into());
        // It is a file's text, and a command's.
        self.field_paste(true, window, cx);
        cx.notify();
    }

    /// Takes back what the status line said of the clipboard's text, once it
    /// is sent.
    pub(super) fn pasted_behind_sent(&mut self) {
        if self.status.as_deref() == Some(PASTED) {
            self.status = None;
        }
    }

    /// The question of panel `p`, whose confirmations are named `id`.
    pub(super) fn render_long_ask(&self, p: u64, id: &str) -> Option<AnyElement> {
        let ask = self.long_ask(p)?;
        let mut answers = vec![Answer::strong(
            "file",
            "Send as a file".to_owned(),
            actions::SendAsFile,
        )];
        if ask.message.message {
            answers.push(Answer::plain(
                "message",
                "Send as a message".to_owned(),
                actions::SendAsMessage,
            ));
        }
        answers.push(Answer::cancel(send_as::Cancel));
        let text = Text::from(ask.text());
        let remember = ask.keep.map(|place| {
            self.tick(
                p,
                format!("{id}.remember"),
                place.label(),
                ask.remember,
                actions::ToggleRemember,
            )
        });
        Some(
            self.question(Role::AlertDialog, id, text.label)
                .child(gpui::SharedString::from(text.drawn))
                .children(ask.note().map(|note| self.question_note(note)))
                .children(remember)
                .child(self.answers(p, id, answers, &[]))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use kyubi_settings::store::{Inspection, LayerReport};

    use super::*;

    fn layer(origin: Origin, conditions: Vec<&'static str>, role: LayerRole) -> LayerReport {
        LayerReport {
            origin,
            conditions,
            trusted: true,
            role,
            value: Some(Value::from("ask")),
            unread: false,
        }
    }

    fn setting(layers: Vec<LayerReport>, locked: bool) -> RoomSetting {
        RoomSetting {
            inspection: Inspection {
                value: Value::from("ask"),
                locked,
                default: Value::from("ask"),
                layers,
            },
            layer: None,
            own: None,
        }
    }

    /// Whose settings the box names for a value that `origin` gave, over one
    /// of the application's.
    fn kept_in(origin: Origin, conditions: Vec<&'static str>) -> Option<KeepPlace> {
        let layers = vec![
            layer(Origin::Application, Vec::new(), LayerRole::Overridden),
            layer(origin, conditions, LayerRole::Winner),
        ];
        keep(&setting(layers, false))
    }

    fn keep(setting: &RoomSetting) -> Option<KeepPlace> {
        let long = LongMessage {
            characters: 5000,
            lines: 1,
            message: true,
            loses: None,
        };
        LongAsk::new(long, Some(setting)).keep
    }

    #[test]
    fn the_box_names_whose_value_it_changes() {
        let name = || "name".to_owned();
        assert_eq!(keep(&setting(Vec::new(), false)), Some(KeepPlace::Profile));
        for (origin, place) in [
            (Origin::Application, KeepPlace::Profile),
            (Origin::Profile(name()), KeepPlace::Profile),
            (Origin::Account(name()), KeepPlace::Account),
            (Origin::Room(name()), KeepPlace::Room),
        ] {
            assert_eq!(kept_in(origin, Vec::new()), Some(place));
        }
    }

    /// A narrower value is written over for the room alone, which wins over
    /// a space's and over a block of a wider file.
    #[test]
    fn a_value_for_some_rooms_is_changed_in_this_one() {
        let name = || "name".to_owned();
        for (origin, conditions) in [
            (Origin::Space(name()), vec![]),
            (Origin::Space(name()), vec!["direct"]),
            (Origin::Application, vec!["direct"]),
            (Origin::Profile(name()), vec!["direct"]),
            (Origin::Account(name()), vec!["direct"]),
        ] {
            assert_eq!(kept_in(origin, conditions), Some(KeepPlace::Room));
        }
    }

    /// Where no file the box could write would win, there is no box.
    #[test]
    fn nothing_is_remembered_under_a_stronger_value() {
        for origin in [
            Origin::Session,
            Origin::CommandLine,
            Origin::UserPolicy,
            Origin::MachinePolicy,
            Origin::Derived,
            Origin::LostBase,
        ] {
            assert_eq!(kept_in(origin, Vec::new()), None);
        }
        let room = Origin::Room("name".to_owned());
        assert_eq!(kept_in(room, vec!["direct"]), None);
        let own = || layer(Origin::Application, Vec::new(), LayerRole::Winner);
        assert_eq!(keep(&setting(vec![own()], true)), None, "a policy's lock");
        let unread = LayerReport {
            unread: true,
            ..own()
        };
        assert_eq!(keep(&setting(vec![unread], false)), None);
    }
}
