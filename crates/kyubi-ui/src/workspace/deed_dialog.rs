// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The questions before devices are signed out or an account is deactivated,
//! in the account manager
//! ([D543, D544](../../../../docs/architecture.md#decision-records)).
//!
//! Each runs along the core's course of a deed (`kyubi_core::account_edit`),
//! which the account's actor holds (`kyubi_matrix::account::deed`): this
//! dialog shows the stage the actor tells, and sends the user's moves.
//! Nothing goes to the homeserver before the question was answered with yes,
//! for a deactivation with the word typed (AE-8). The homeserver may then
//! want the account's password, which goes to the actor and is kept
//! nowhere. While a request is out the question cannot be taken back, and an
//! answer that does not come is told as unknown, not as a failure (AE-10).
//!
//! The dialog of a deactivation says what it does to the account itself, and
//! what it does not do on this computer: the two are easy to take for each
//! other.

use gpui::{
    AnyElement, Context, Entity, Focusable as _, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, Subscription, Window,
};
use gpui_base::input::{InputEvent, InputState};
use kyubi_core::account_edit::{DeedOutcome, DeedStage, SignOutWarnings};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::deed::{DeedAsk, DeedLine, DeedMove, NoDeed, deed_line, stage_name};
use kyubi_matrix::account::devices::DeviceKey;
use tokio::sync::mpsc;

use super::Workspace;
use super::account_page::PageUi;
use super::add_account;
use super::devices_sheet::device_name;
use super::questions::Answer;
use super::server_page::{PagePlace, ServerPage};
use super::staged::InPlace as _;
use super::status::StatusLine;
use crate::accounts::Text;

/// The questions' actions.
pub mod actions {
    gpui::actions!(
        account_deed,
        [
            /// Do what the question asks: sign the devices out, or, with
            /// the word typed, deactivate the account for good.
            Confirm,
            /// Send the account's password, which the homeserver wants
            /// before it does what was asked.
            SendPassword,
            /// Have the homeserver hide the account's messages from people
            /// who join its rooms later, or not (the default).
            ToggleErase,
            /// Open the homeserver's page in the system's browser.
            OpenPage,
            /// Copy the address of the homeserver's page, for a browser of
            /// your choice.
            CopyPage,
            /// Remove the deactivated account from Kyubi, after its own
            /// question.
            ForgetHere,
            /// Close the question. What the homeserver was asked already
            /// is not taken back.
            Cancel,
        ]
    );
}

/// One of the questions' actions, as [`Workspace::deed_step`] takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DeedAct {
    Confirm,
    SendPassword,
    ToggleErase,
    OpenPage,
    CopyPage,
    ForgetHere,
    Cancel,
}

/// What a question is about.
enum About {
    /// Signing devices out.
    SignOut {
        /// The only one, by its name; none is every other device.
        one: Option<String>,
        /// How many are signed out.
        devices: usize,
        warnings: SignOutWarnings,
    },
    /// Deactivating the account.
    Deactivate {
        /// The field for the word.
        word: Entity<InputState>,
        /// Whether the messages are to be hidden.
        erase: bool,
        /// Takes back that the word was missing, once more is typed.
        _typed: Subscription,
    },
}

/// One panel's open question.
pub(super) struct DeedDialog {
    /// The account, by its index in the window's accounts.
    pub(super) account: usize,
    /// Which of the window's questions it is.
    asked: u64,
    about: About,
    /// Takes the user's moves.
    moves: mpsc::UnboundedSender<DeedMove>,
    /// Whether the actor took it.
    begun: bool,
    stage: DeedStage,
    /// Whether the last yes did not count, as the word was not typed.
    pub(super) unanswered: bool,
    /// The field for the password, once the homeserver wants it.
    password: Entity<InputState>,
    /// The homeserver's page, for an account that is deactivated there.
    pub(super) page: ServerPage,
}

/// A deed whose request may be out, from the user's yes on: the actor says
/// that it sent it only afterwards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Out {
    /// The account, by its index in the window's accounts.
    account: usize,
    /// How many devices are signed out; none where the account is
    /// deactivated.
    devices: Option<usize>,
}

/// What the status line says of a deed that was done.
fn done_words(devices: Option<usize>) -> SharedString {
    match devices {
        None => end_words(DeedOutcome::Done, true).into(),
        Some(1) => "Device signed out".into(),
        Some(devices) => format!("{devices} devices signed out").into(),
    }
}

impl DeedDialog {
    /// Whether it ended.
    pub(super) const fn ended(&self) -> bool {
        matches!(self.stage, DeedStage::Ended(_))
    }

    /// Whether the account is edited on the homeserver's page.
    fn on_page(&self) -> bool {
        self.page != ServerPage::NotAsked
    }

    /// The field that is shown.
    fn field(&self) -> Option<&Entity<InputState>> {
        if self.on_page() || !self.begun {
            return None;
        }
        match (self.stage, &self.about) {
            (DeedStage::Asked, About::Deactivate { word, .. }) => Some(word),
            (DeedStage::Password { .. }, _) => Some(&self.password),
            _ => None,
        }
    }

    #[cfg(test)]
    pub(super) fn shown_field(&self) -> Option<Entity<InputState>> {
        self.field().cloned()
    }
}

/// An open question, without its texts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeedSnap {
    /// The account, by its position from 1.
    pub account: usize,
    /// `sign_out` or `deactivate`.
    pub kind: &'static str,
    /// How many devices are signed out.
    pub devices: usize,
    /// `beginning`, `asked`, `sent`, `password`, `wrong_password`,
    /// `sent_with_password`, `done`, `refused`, `no_way`, `unknown` or
    /// `cancelled`.
    pub stage: &'static str,
    /// Whether the homeserver is to hide the account's messages.
    pub erase: bool,
    /// What the question warns of: `keys` and `identity`.
    pub warnings: Vec<&'static str>,
    /// The homeserver's page, as for the devices.
    pub page: Option<&'static str>,
}

const WARNED_KEYS: &str = "Messages whose keys are nowhere else become unreadable: this account's \
     key backup is off, or that could not be checked.";

const KEYS_KEPT: &str = "This account's key backup is on. Kyubi cannot see whether everything was \
     saved to it from there.";

const WARNED_IDENTITY: &str = "This device is not verified, and the account has no recovery key, \
     or that could not be checked. Without another device you may have no way to verify this one.";

/// What the question about deactivating says, each with its name in the
/// accessible tree.
const DEACTIVATION: [(&str, &str); 3] = [
    (
        "for_good",
        "This ends the account itself, for every device and app, and cannot be undone. Nobody \
         can log in to it again, and it leaves all its rooms.",
    ),
    (
        "messages",
        "What it has written stays with everybody who has it, on their devices and servers.",
    ),
    (
        "not_here",
        "To take the account only off this computer, cancel and choose \"Sign out and remove\". \
         What Kyubi stored of it stays here until you do that, also after deactivating.",
    ),
];

/// The field's label. The word is the core's `DEACTIVATE_WORD`.
const WORD_LABEL: &str = "Type the word deactivate to go on";

const ERASE: &str = "Ask the server to hide its messages from people who join later";

/// What is said of a deed that ended and is still shown.
const fn end_words(outcome: DeedOutcome, deactivates: bool) -> &'static str {
    match (outcome, deactivates) {
        (DeedOutcome::Done, true) => {
            "The account is deactivated. What Kyubi stored of it is still on this computer."
        }
        (DeedOutcome::Done, false) => "Signed out.",
        (DeedOutcome::Refused, true) => "The homeserver refused. The account was not deactivated.",
        (DeedOutcome::Refused, false) => "The homeserver refused. Nothing was signed out.",
        (DeedOutcome::NoWay, true) => {
            "The homeserver wants a proof of who you are that Kyubi cannot give, so nothing was \
             done. Deactivate the account in another client, or on the server's website."
        }
        (DeedOutcome::NoWay, false) => {
            "The homeserver wants a proof of who you are that Kyubi cannot give, so nothing was \
             signed out. Use another client, or the server's website."
        }
        (DeedOutcome::Unknown, true) => {
            "No clear answer came: the account may be deactivated or not. If it still connects, \
             it is not."
        }
        (DeedOutcome::Unknown, false) => {
            "No clear answer came: the devices may be signed out or not. The list shows which \
             are left."
        }
        (DeedOutcome::Cancelled, _) => "Nothing was sent.",
    }
}

impl Workspace {
    /// Whether account manager `panel` asks about a deed: its key context
    /// then says `deciding`.
    pub(super) fn deciding(&self, panel: u64) -> bool {
        self.account_page.deeds.contains_key(&panel)
    }

    /// Whether a deed of account `index` is open and has not ended.
    pub(super) fn deed_of(&self, index: usize) -> bool {
        self.account_page
            .deeds
            .values()
            .any(|deed| deed.account == index && !deed.ended())
            || self.account_page.out.values().any(|o| o.account == index)
    }

    /// `account::Deactivate`: asks about the account selected in the focused
    /// account manager. Without one it does nothing, so that nothing else
    /// leads here.
    pub(super) fn ask_deactivation(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        if self.manager_selection(panel).is_none() {
            self.status = Some("Refused: select an account first (j, k)".into());
            cx.notify();
            return;
        }
        let Some((panel, account)) = self.open_page(None, window, cx) else {
            return;
        };
        self.account_page.devices.remove(&panel);
        let word = add_account::field(
            (WORD_LABEL, ""),
            format!("kyubi.panel.account_manager.{panel}.deed.word"),
            false,
            window,
            cx,
        );
        let typed = cx.subscribe(&word, move |this, _, event: &InputEvent, cx| {
            let deed = this.account_page.deeds.get_mut(&panel);
            if let (InputEvent::Change, Some(deed)) = (event, deed) {
                deed.unanswered = false;
                cx.notify();
            }
        });
        let about = About::Deactivate {
            word,
            erase: false,
            _typed: typed,
        };
        self.begin_deed((panel, account), DeedAsk::Deactivate, about, window, cx);
    }

    /// Asks about signing out device `one` of the list panel `panel` shows,
    /// or every other one than this.
    pub(super) fn ask_sign_out(
        &mut self,
        panel: u64,
        one: Option<DeviceKey>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(sheet) = self.account_page.devices.get(&panel) else {
            return;
        };
        let Some(list) = &sheet.list else {
            self.status = Some("Refused: the devices are not listed".into());
            cx.notify();
            return;
        };
        let listed: Vec<DeviceKey> = list.devices.iter().map(|device| device.key).collect();
        let about = About::SignOut {
            one: one
                .and_then(|key| list.devices.iter().find(|device| device.key == key))
                .map(device_name),
            devices: if one.is_some() {
                1
            } else {
                list.devices.iter().filter(|device| !device.this).count()
            },
            warnings: list.warnings,
        };
        let ask = DeedAsk::SignOut { listed, one };
        self.begin_deed((panel, sheet.account), ask, about, window, cx);
    }

    /// Opens the question of `ask` and has the account's actor hold it.
    fn begin_deed(
        &mut self,
        (panel, account): (u64, usize),
        ask: DeedAsk,
        about: About,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.account_changes(account) {
            self.status = Some("Refused: another change to this account is not finished".into());
            cx.notify();
            return;
        }
        let (
            command,
            DeedLine {
                moves,
                mut stages,
                begun,
            },
        ) = deed_line(ask);
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|model| model.handle.command(Command::Deed(command)).is_ok());
        if !sent {
            self.status = Some("Refused: the account is not connected".into());
            cx.notify();
            return;
        }
        let password = add_account::field(
            ("Password of the account", ""),
            format!("kyubi.panel.account_manager.{panel}.deed.password"),
            true,
            window,
            cx,
        );
        let asked = self.account_page.ask();
        self.account_page.deeds.insert(
            panel,
            DeedDialog {
                account,
                asked,
                about,
                moves,
                begun: false,
                stage: DeedStage::Asked,
                unanswered: false,
                password,
                page: ServerPage::default(),
            },
        );
        self.data_revision += 1;
        self.sync_focus(window, cx);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let begun = begun.await;
            let began = matches!(begun, Ok(Ok(())));
            let told = this.in_place(cx, |this, window, cx| {
                this.deed_begun((panel, asked), begun.ok(), window, cx);
            });
            if !began || told.is_err() {
                return;
            }
            loop {
                let stage = stages.recv().await;
                let told = this.in_place(cx, |this, window, cx| {
                    this.deed_at((panel, asked), stage, window, cx);
                });
                if stage.is_none() || told.is_err() {
                    return;
                }
            }
        })
        .detach();
    }

    /// The question `asked` of panel `panel`, while it is still open.
    fn deed_mut(&mut self, (panel, asked): (u64, u64)) -> Option<&mut DeedDialog> {
        let deed = self.account_page.deeds.get_mut(&panel);
        deed.filter(|deed| deed.asked == asked)
    }

    /// The actor said whether the deed begins; nothing where it has ended.
    fn deed_begun(
        &mut self,
        at: (u64, u64),
        begun: Option<Result<(), NoDeed>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(deed) = self.deed_mut(at) else {
            return;
        };
        let place = match deed.about {
            About::SignOut { .. } => PagePlace::Devices,
            About::Deactivate { .. } => PagePlace::Deed,
        };
        match begun {
            Some(Ok(())) => {
                deed.begun = true;
                self.focus_deed(at, window, cx);
            }
            Some(Err(NoDeed::ByPage)) => {
                if place == PagePlace::Devices {
                    self.close_deed(at, window, cx);
                }
                self.ask_server_page(at.0, place, window, cx);
            }
            refused => {
                let why = refused.and_then(Result::err).map_or_else(
                    || "Refused: the account is not connected".to_owned(),
                    |why| format!("Refused: {why}"),
                );
                self.close_deed(at, window, cx);
                self.status = Some(why.into());
            }
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The deed is at `stage`; nothing says that its actor has ended.
    fn deed_at(
        &mut self,
        at: (u64, u64),
        stage: Option<DeedStage>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let out = match stage {
            Some(DeedStage::Sent | DeedStage::SentWithPassword) => None,
            _ => self.account_page.out.remove(&at.1),
        };
        let stage = match stage {
            Some(stage) => stage,
            // The request may have arrived.
            None if out.is_some() => DeedStage::Ended(DeedOutcome::Unknown),
            None => DeedStage::Ended(DeedOutcome::Cancelled),
        };
        let Some(deed) = self.deed_mut(at) else {
            if let Some(out) = out {
                self.deed_ended_unseen(out, stage);
                self.data_revision += 1;
                cx.notify();
            }
            return;
        };
        if deed.ended() {
            return;
        }
        // The question stands as it stood: the yes was none.
        deed.unanswered = stage == DeedStage::Asked;
        deed.stage = stage;
        let devices = match deed.about {
            About::SignOut { devices, .. } => Some(devices),
            About::Deactivate { .. } => None,
        };
        match (stage, devices) {
            (DeedStage::Ended(DeedOutcome::Done), Some(devices)) => {
                self.close_deed(at, window, cx);
                self.notice = Some(done_words(Some(devices)).into());
                self.ask_devices(at.0, window, cx);
            }
            (DeedStage::Ended(DeedOutcome::Cancelled), _) => {
                self.close_deed(at, window, cx);
                self.status = Some("The question was closed: the account was stopped".into());
            }
            (DeedStage::Ended(outcome), _) => {
                if outcome != DeedOutcome::Done {
                    self.status = Some(StatusLine::failed(end_words(outcome, devices.is_none())));
                }
                self.focus_deed(at, window, cx);
            }
            _ => self.focus_deed(at, window, cx),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// What the status line says of a deed whose question is gone, with its
    /// panel or the layout it stood in, once its request was answered or
    /// can be no more.
    fn deed_ended_unseen(&mut self, out: Out, stage: DeedStage) {
        match stage {
            DeedStage::Ended(DeedOutcome::Done) => {
                self.notice = Some(done_words(out.devices).into());
            }
            // The homeserver wants the password, and nobody is there to
            // type it; the actor lets go by itself.
            DeedStage::Password { .. } => {
                self.status = Some(StatusLine::failed(
                    "Nothing was done: the homeserver wants the account's password, and its \
                     question was closed",
                ));
            }
            DeedStage::Ended(outcome) => {
                let words = end_words(outcome, out.devices.is_none());
                self.status = Some(StatusLine::failed(words));
            }
            // The yes did not count.
            DeedStage::Asked | DeedStage::Sent | DeedStage::SentWithPassword => {}
        }
    }

    /// Puts the keys into the field the question shows, or on the panel,
    /// where the panel has them.
    fn focus_deed(&mut self, at: (u64, u64), window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.holds_focus(at.0, window, cx) {
            return;
        }
        let field = self
            .account_page
            .deeds
            .get(&at.0)
            .and_then(|deed| deed.field().cloned());
        if let Some(field) = field {
            let handle = field.read(cx).focus_handle(cx);
            window.focus(&handle, cx);
        } else {
            self.sync_focus(window, cx);
        }
    }

    fn close_deed(&mut self, at: (u64, u64), window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.deed_mut(at).is_some() {
            self.account_page.deeds.remove(&at.0);
            self.sync_focus_from(at.0, window, cx);
        }
    }

    /// Carries out one of the question's actions on the focused panel's
    /// question.
    pub(super) fn deed_step(
        &mut self,
        act: DeedAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(panel) = self.focused_manager() else {
            return;
        };
        let PageUi { deeds, out, .. } = &mut self.account_page;
        let Some(deed) = deeds.get_mut(&panel) else {
            return;
        };
        let is_out = out.contains_key(&deed.asked);
        let sends = Out {
            account: deed.account,
            devices: match deed.about {
                About::SignOut { devices, .. } => Some(devices),
                About::Deactivate { .. } => None,
            },
        };
        match act {
            DeedAct::Confirm if deed.begun && !is_out && deed.stage == DeedStage::Asked => {
                let (typed, erase) = match &deed.about {
                    About::SignOut { .. } => (String::new(), false),
                    About::Deactivate { word, erase, .. } => {
                        (word.read(cx).value().to_string(), *erase)
                    }
                };
                // A line without an end tells of it by itself.
                if deed.moves.send(DeedMove::Confirm { typed, erase }).is_ok() {
                    out.insert(deed.asked, sends);
                }
            }
            DeedAct::SendPassword
                if !is_out && matches!(deed.stage, DeedStage::Password { .. }) =>
            {
                let field = deed.password.clone();
                let password = field.read(cx).value().to_string();
                if password.is_empty() {
                    self.status = Some("Refused: type the account's password first".into());
                } else {
                    if deed.moves.send(DeedMove::password(password)).is_ok() {
                        out.insert(deed.asked, sends);
                    }
                    field.update(cx, |state, cx| state.set_value("", window, cx));
                }
            }
            DeedAct::ToggleErase if deed.stage == DeedStage::Asked => {
                if let About::Deactivate { erase, .. } = &mut deed.about {
                    *erase = !*erase;
                }
            }
            DeedAct::OpenPage => self.open_server_page(panel, PagePlace::Deed, cx),
            DeedAct::CopyPage => self.copy_server_page(panel, PagePlace::Deed, cx),
            DeedAct::ForgetHere
                if deed.stage == DeedStage::Ended(DeedOutcome::Done)
                    && matches!(deed.about, About::Deactivate { .. }) =>
            {
                let account = deed.account;
                self.account_page.deeds.remove(&panel);
                self.select_in_manager(panel, account);
                self.sync_focus(window, cx);
                // Its device is signed out with it: there is nothing left
                // to tell the homeserver.
                self.open_removal(kyubi_core::storage::RemovalKind::ForgetLocally, cx);
            }
            DeedAct::Cancel if is_out => {
                self.status =
                    Some("Refused: the homeserver was asked already; wait for its answer".into());
            }
            DeedAct::Cancel => {
                let lists_again = deed.ended() && matches!(deed.about, About::SignOut { .. });
                let _heard = deed.moves.send(DeedMove::Cancel);
                let field = deed.password.clone();
                field.update(cx, |state, cx| state.set_value("", window, cx));
                self.account_page.deeds.remove(&panel);
                self.sync_focus(window, cx);
                if lists_again {
                    self.ask_devices(panel, window, cx);
                }
            }
            DeedAct::Confirm
            | DeedAct::SendPassword
            | DeedAct::ToggleErase
            | DeedAct::ForgetHere => return,
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The panel's question, while it is open.
    pub(super) fn render_deed_dialog(&self, p: u64, cx: &gpui::App) -> Option<AnyElement> {
        let deed = self.account_page.deeds.get(&p)?;
        let account = self.accounts.get(deed.account)?;
        let base = format!("kyubi.panel.account_manager.{p}.deed");
        let title = Text::new(|reader| {
            let name = account.name(reader);
            match &deed.about {
                About::SignOut { one: Some(one), .. } => format!("Sign out {one} of {name}"),
                About::SignOut {
                    one: None, devices, ..
                } => {
                    format!("Sign out all other devices of {name} ({devices})")
                }
                About::Deactivate { .. } => {
                    format!("Deactivate {name} on its homeserver, for good")
                }
            }
        });
        let mut said = 0_usize;
        let mut note = |name: &str, role, text: SharedString| {
            said += 1;
            self.form_note(
                format!("{base}-note-{said}"),
                format!("{base}.{name}"),
                role,
                text,
            )
        };
        let deactivates = matches!(deed.about, About::Deactivate { .. });
        let mut lines = Vec::new();
        if !deed.ended() {
            match &deed.about {
                About::SignOut { warnings, .. } => {
                    if warnings.keys {
                        lines.push(note("keys", Role::Alert, WARNED_KEYS.into()));
                    } else {
                        lines.push(note("keys", Role::Note, KEYS_KEPT.into()));
                    }
                    if warnings.identity {
                        lines.push(note("identity", Role::Alert, WARNED_IDENTITY.into()));
                    }
                }
                About::Deactivate { .. } => lines.extend(DEACTIVATION.into_iter().enumerate().map(
                    |(at, (name, text))| {
                        let role = if at == 0 {
                            Role::Alert
                        } else {
                            Role::Paragraph
                        };
                        note(name, role, text.into())
                    },
                )),
            }
        }
        lines.extend(self.deed_field(p, &base, deed));
        let state = match deed.stage {
            _ if deed.on_page() => None,
            DeedStage::Asked if !deed.begun => {
                Some((Role::Status, "Checking how this account is edited…"))
            }
            DeedStage::Asked if deed.unanswered && deactivates => {
                Some((Role::Alert, "Nothing was sent: the word is not typed yet."))
            }
            DeedStage::Asked => None,
            DeedStage::Sent | DeedStage::SentWithPassword => {
                Some((Role::Status, "Waiting for the homeserver…"))
            }
            DeedStage::Password { wrong: false } => Some((
                Role::Paragraph,
                "The homeserver wants the account's password before it does this. Kyubi sends it \
                 and keeps it nowhere.",
            )),
            DeedStage::Password { wrong: true } => {
                Some((Role::Alert, "The homeserver did not take that password."))
            }
            DeedStage::Ended(outcome) => Some((Role::Alert, end_words(outcome, deactivates))),
        };
        let state = state.map(|(role, text)| note("state", role, text.into()));
        let page = deactivates.then(|| {
            self.render_server_page(
                p,
                &base,
                PagePlace::Deed,
                Answer::plain("open_page", "Open in browser".to_owned(), actions::OpenPage),
                Answer::plain("copy_page", "Copy link".to_owned(), actions::CopyPage),
                cx,
            )
        });
        Some(
            self.question(Role::Dialog, &base, title.label)
                .key_context("AccountDeed")
                .child(super::navigator_view::id_wrap(
                    &title.drawn,
                    account.drawn_id().as_slice(),
                    &format!("{base}-text"),
                ))
                .children(lines)
                .children(state)
                .children(page.flatten())
                .child(self.answers(p, &base, Self::deed_answers(deed), &[]))
                .into_any_element(),
        )
    }

    /// The box and the field the question shows.
    fn deed_field(&self, p: u64, base: &str, deed: &DeedDialog) -> Vec<AnyElement> {
        let Some(field) = deed.field() else {
            return Vec::new();
        };
        match (deed.stage, &deed.about) {
            (DeedStage::Asked, About::Deactivate { erase, .. }) => vec![
                self.tick(
                    p,
                    format!("{base}.erase"),
                    ERASE,
                    *erase,
                    actions::ToggleErase,
                ),
                self.add_field(WORD_LABEL, "AccountDeedWord", field)
                    .into_any_element(),
            ],
            _ => vec![
                self.add_field("Password of the account", "AccountDeedPassword", field)
                    .into_any_element(),
            ],
        }
    }

    /// The question's answers at its stage.
    fn deed_answers(deed: &DeedDialog) -> Vec<Answer> {
        let deactivates = matches!(deed.about, About::Deactivate { .. });
        let close = || Answer::plain("cancel", "Close".to_owned(), actions::Cancel);
        match deed.stage {
            _ if deed.on_page() => vec![close()],
            DeedStage::Asked if !deed.begun => vec![Answer::cancel(actions::Cancel)],
            DeedStage::Asked if deactivates => vec![
                Answer::plain(
                    "confirm",
                    "Deactivate for good".to_owned(),
                    actions::Confirm,
                ),
                Answer::cancel(actions::Cancel),
            ],
            DeedStage::Asked => vec![
                Answer::strong("confirm", "Sign out".to_owned(), actions::Confirm),
                Answer::cancel(actions::Cancel),
            ],
            DeedStage::Password { .. } => vec![
                Answer::plain(
                    "send_password",
                    if deactivates {
                        "Deactivate for good".to_owned()
                    } else {
                        "Sign out".to_owned()
                    },
                    actions::SendPassword,
                ),
                Answer::cancel(actions::Cancel),
            ],
            DeedStage::Sent | DeedStage::SentWithPassword => Vec::new(),
            DeedStage::Ended(DeedOutcome::Done) if deactivates => vec![
                Answer::plain(
                    "forget_here",
                    "Remove from Kyubi too".to_owned(),
                    actions::ForgetHere,
                ),
                close(),
            ],
            DeedStage::Ended(_) => vec![close()],
        }
    }

    /// The question of account manager `p`, for the snapshot.
    pub(super) fn deed_snap(&self, p: u64, cx: &gpui::App) -> Option<DeedSnap> {
        let deed = self.account_page.deeds.get(&p)?;
        let (kind, devices, erase, warnings) = match &deed.about {
            About::SignOut {
                devices, warnings, ..
            } => {
                let named = [(warnings.keys, "keys"), (warnings.identity, "identity")];
                let named = named.into_iter().filter(|(on, _)| *on);
                ("sign_out", *devices, false, named.map(|(_, n)| n).collect())
            }
            About::Deactivate { erase, .. } => ("deactivate", 0, *erase, Vec::new()),
        };
        Some(DeedSnap {
            account: deed.account + 1,
            kind,
            devices,
            stage: if deed.begun {
                stage_name(deed.stage)
            } else {
                "beginning"
            },
            erase,
            warnings,
            page: self.server_page_snap(p, PagePlace::Deed, cx),
        })
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::account_edit::DEACTIVATE_WORD;

    /// The field asks for the word the core waits for.
    #[test]
    fn the_word_asked_for_is_the_cores() {
        assert!(super::WORD_LABEL.contains(&format!(" {DEACTIVATE_WORD} ")));
    }
}
