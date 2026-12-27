// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Renaming a profile and deleting one (D243, D244;
//! [ui-and-keyboard.md, Profiles in the window](../../../../docs/ui-and-keyboard.md#profiles-in-the-window)).
//!
//! Whether the work begins, which step follows which and what a step that
//! fails leads to are the core's (`kyubi_core::profiles::Work`, PF-17 to
//! PF-24). The stage asks it, carries out the step of the ticket it is given
//! and no other, and hands the ticket back with how the step ended. At most
//! one such work runs, a move of one account included, and no profile starts
//! or stops meanwhile but by its steps.

use std::future::{Future, ready};
use std::pin::Pin;
use std::sync::Arc;

use gpui::{App, BorrowAppContext as _, Context, SharedString, Window};
use kyubi_core::layout::ProfileRef;
use kyubi_core::profiles::{
    self, AccountFate, DeletionFacts, LeavingAccount, Phase, RenameFacts, RenameStart, ShowStep,
    StepEnd, Work, WorkEnd, WorkHalt, WorkNext, WorkRefusal, WorkStep, WorkTicket,
};
use kyubi_core::settings::DEFAULT_PROFILE;
use kyubi_matrix::account::manager::WindowsRead;
use kyubi_matrix::account::profile_work::Written;
use kyubi_matrix::account::removal::KeyLossFacts;
use kyubi_matrix::storage::AcctId;
use kyubi_settings::store::AccountInfo;
use tokio::sync::oneshot;

use super::switcher::{Asking, Leaves};
use super::{Stage, Stopping, apart, profile_settings, title, title_of, write_label};
use crate::accounts::{AccountsGlobal, Text};
use crate::settings::SettingsGlobal;
use crate::workspace::{LastShown, keys_at_stake};

/// How a step ends, once it has: whether what it was to write is written.
type Ends = Pin<Box<dyn Future<Output = Written>>>;

fn now(ok: bool) -> Ends {
    Box::pin(ready(if ok { Written::Yes } else { Written::No }))
}

/// `true` that comes is a success; an answer that never comes is none.
fn once(answer: oneshot::Receiver<bool>) -> Ends {
    Box::pin(async move {
        if answer.await.unwrap_or(false) {
            Written::Yes
        } else {
            Written::No
        }
    })
}

/// As [`once`]: a write nobody answered for may have been made.
fn written(answer: oneshot::Receiver<Written>) -> Ends {
    Box::pin(async move { answer.await.unwrap_or(Written::Unknown) })
}

/// What the work under way is about.
pub(super) enum Doing {
    /// An account moves to another profile.
    Move,
    /// A profile is renamed.
    Rename(Renaming),
    /// A profile is deleted; [`Leaving`] says the rest.
    Delete(ProfileRef),
}

impl Doing {
    /// What it does to profile `p`, for its row.
    pub(super) fn to(&self, p: ProfileRef) -> Option<&'static str> {
        match self {
            Self::Rename(renaming) if renaming.profile == p => Some("Being renamed"),
            Self::Delete(profile) if *profile == p => Some("Being deleted"),
            _ => None,
        }
    }
}

/// A profile that is being renamed.
pub(super) struct Renaming {
    profile: ProfileRef,
    from: String,
    to: String,
    /// What it is called from then on, where its name does not say it.
    label: Option<String>,
    /// The label its file had.
    old_label: Option<String>,
    /// Whether what stands under the new name is this rename's own copy.
    copied: bool,
    /// Whether the registry may name either: then nothing is deleted.
    unknown: bool,
    /// Why a step failed, where more can be said than which.
    why: Option<String>,
    /// Why it was not connected again.
    stays: Option<String>,
}

/// What becomes of an account of a profile to be deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Fate {
    /// It moves to the profile of this name.
    Move(String),
    /// It is signed out and removed from this computer.
    Remove,
}

/// What is known of the keys of an account that is to be signed out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Keys {
    /// Its actor is asked.
    Reading,
    /// They are kept elsewhere too.
    Safe,
    /// Signing it out may lose them.
    AtStake,
}

/// One account of a profile to be deleted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct LeavingRow {
    pub(super) acct: AcctId,
    /// What the user calls it.
    pub(super) drawn: String,
    /// What accessible labels call it.
    pub(super) label: String,
    /// What the user chose.
    pub(super) fate: Option<Fate>,
    /// Its keys, once it is to be signed out.
    pub(super) keys: Keys,
    /// Whether the user was told that this one may lose its keys.
    told: bool,
    /// Whether it is being signed out now.
    pub(super) going: bool,
    /// Whether it has left the profile.
    pub(super) gone: bool,
}

/// A profile to be deleted, from the question to the end of the run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Leaving {
    profile: ProfileRef,
    name: String,
    title: String,
    /// Its accounts; none until they were read.
    pub(super) rows: Option<Vec<LeavingRow>>,
    /// Whether the loss of keys was put to the user, who answers with a key
    /// and a row of its own.
    pub(super) warned: bool,
    /// Whether the deletion runs.
    pub(super) running: bool,
    /// How often an answer changed, so that keys read for earlier ones begin
    /// nothing.
    answers: u64,
    /// Why a step was not even tried, where more can be said than which.
    why: Option<&'static str>,
}

impl Leaving {
    fn row(&mut self, at: usize) -> Option<&mut LeavingRow> {
        self.rows.as_mut()?.get_mut(at)
    }

    fn of(&mut self, acct: AcctId) -> Option<&mut LeavingRow> {
        self.rows.as_mut()?.iter_mut().find(|row| row.acct == acct)
    }
}

/// Why the work was refused, for the user.
fn refused(why: WorkRefusal) -> String {
    let why = match why {
        WorkRefusal::Busy => "other work on the profiles is still under way",
        WorkRefusal::IsDefault => {
            "this is the profile every Kyubi has. Its accounts can be moved or removed one by one"
        }
        WorkRefusal::Extended => {
            "another profile's settings are built on this one's, or could not be read. Change \
             `extends` in its settings file, then start Kyubi again"
        }
        WorkRefusal::Stopping => "the profile is still disconnecting",
        WorkRefusal::AccountsBusy => {
            "an account of the profile is still being added, read or removed"
        }
        WorkRefusal::Unsettled { left: 1 } => "choose what happens to 1 more account",
        WorkRefusal::Unsettled { left } => {
            return format!("Refused: choose what happens to {left} more accounts");
        }
        WorkRefusal::NotConnected => "signing an account out needs the profile connected",
        WorkRefusal::MoveToItself => "an account is to move to the profile it is in",
        WorkRefusal::MoveToStopping => {
            "a profile that an account is to move to is still disconnecting"
        }
        WorkRefusal::KeyLossUnconfirmed => "an account may lose its keys",
    };
    format!("Refused: {why}")
}

/// Why a rename or a deletion stopped, for the user.
fn halted(why: WorkHalt) -> &'static str {
    match why {
        WorkHalt::Failed(step) => match step {
            WorkStep::Disconnect => "It could not be disconnected",
            WorkStep::Copy => "Its settings could not be copied",
            WorkStep::WriteRegistry | WorkStep::MoveAll | WorkStep::MoveAccount => {
                "The list of accounts could not be written"
            }
            WorkStep::Remove { .. } => {
                "An account could not be signed out and removed. Move it to another profile, or \
                 remove it without signing out in the account manager"
            }
            WorkStep::EraseLayout => "Its saved layout could not be deleted",
            WorkStep::ClearStart => "The settings that name it could not be changed",
            WorkStep::EraseSettings => "Its settings folder could not be deleted",
            WorkStep::References
            | WorkStep::DropOld
            | WorkStep::TakeCopyAway
            | WorkStep::Reconnect { .. } => "A step failed",
        },
        WorkHalt::NotInactive => "It was connected again meanwhile",
        WorkHalt::TargetStopping => "A profile an account was to move to was disconnecting",
        WorkHalt::AccountsLeft { .. } => "It still has accounts",
    }
}

impl Stage {
    /// Why nothing starts, stops or is renamed now.
    pub(super) const fn at_work(&self) -> &'static str {
        match self.doing {
            Some(Doing::Rename(_)) => "Refused: a profile is still being renamed",
            Some(Doing::Delete(_)) => "Refused: a profile is still being deleted",
            Some(Doing::Move) | None => "Refused: an account is still being moved",
        }
    }

    /// Whether an account of profile `p` is being added, read or removed.
    fn accounts_busy(&self, p: ProfileRef, cx: &App) -> bool {
        self.seats
            .get(&p.raw())
            .is_some_and(|ws| ws.read(cx).changes_accounts())
    }

    /// Calls profile `name`, or the one shown, `label` from now on
    /// (`profile::Rename`, D243); with no label, asks for one. An empty one
    /// brings its own name back. Where the profile's name follows the label,
    /// its folder and what else has the name follow too, and one that is
    /// connected disconnects for that and connects again.
    pub fn rename(
        &mut self,
        name: Option<&str>,
        label: Option<&str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((name, p)) = self
            .named(name)
            .and_then(|name| self.names.of(&name).map(|p| (name, p)))
        else {
            return self.say(Self::not_named(name), cx);
        };
        let Some(label) = label.map(str::trim) else {
            return self.ask(Asking::LabelOf(name), window, cx);
        };
        let called = if label.is_empty() {
            title_of(&name)
        } else {
            label.to_owned()
        };
        let taken = self.names.iter().any(|other| {
            *other != name && title(other, cx).to_lowercase() == called.to_lowercase()
        });
        if taken {
            return self.say("Refused: there is a profile of that name", cx);
        }
        let to = if label.is_empty() {
            Some(name.clone())
        } else {
            let letters: Vec<char> = label.chars().collect();
            profiles::renamed_name(name.as_bytes(), &letters, &self.taken(cx))
                .and_then(|name| String::from_utf8(name).ok())
        };
        let Some(to) = to else {
            return self.say("Refused: no more profiles of that name can be made", cx);
        };
        let says_it = label.is_empty() || title_of(&to) == label;
        let label = (!says_it).then(|| label.to_owned());
        let name_changes = to != name;
        let facts = RenameFacts {
            name_changes,
            accounts_busy: self.accounts_busy(p, cx),
        };
        if name_changes && self.layouts_unread() {
            return self.say(
                "Refused: the saved layouts could not be read, so this profile's could not \
                 follow its name. Start Kyubi again",
                cx,
            );
        }
        // Under a new name it would be in none of its groups.
        if name_changes && apart::unread(cx) {
            return self.say(
                "Refused: the settings that say which profiles never run together could not be \
                 read, so they could not follow its name. Repair the file first",
                cx,
            );
        }
        // Asked before the work begins, from which there is no way back.
        if name_changes
            && Work::idle()
                .begin_rename(self.connections.table(), p, facts)
                .is_ok()
            && self.work.may_start_or_stop()
            && !self.may_disconnect(p, Stopping::Renaming(p), cx)
        {
            return self.say(
                "Refused: the profile is still sending something. Rename it again to stop it",
                cx,
            );
        }
        match self.work.begin_rename(self.connections.table(), p, facts) {
            Err(WorkRefusal::Busy) => self.say(self.at_work(), cx),
            Err(why) => self.say(refused(why), cx),
            Ok(RenameStart::LabelOnly) => {
                if let Err(why) = write_label(&name, label.as_deref(), cx) {
                    return self.say(format!("Refused: the profile was not renamed: {why}"), cx);
                }
                self.settled(window, cx);
            }
            Ok(RenameStart::Do(ticket)) => {
                let old_label = cx
                    .try_global::<SettingsGlobal>()
                    .and_then(|g| g.0.profile_label(&name).map(str::to_owned));
                self.doing = Some(Doing::Rename(Renaming {
                    profile: p,
                    from: name,
                    to,
                    label,
                    old_label,
                    copied: false,
                    unknown: false,
                    why: None,
                    stays: None,
                }));
                self.carry_out(ticket, window, cx);
            }
        }
    }

    /// Whether profile `p` may be disconnected for `what` now: it is not
    /// connected, or sends nothing, or was asked for twice.
    fn may_disconnect(&mut self, p: ProfileRef, what: Stopping, cx: &App) -> bool {
        match self.seats.get(&p.raw()).cloned() {
            Some(workspace) if self.table().phase(p) == Phase::Active => {
                self.may_stop(what, &workspace, cx)
            }
            _ => true,
        }
    }

    /// What the profiles are called has changed, or which there are: what
    /// shows it is drawn again, and the switcher goes back to its list, or
    /// closes when it was opened for this alone.
    fn settled(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.switches += 1;
        for ws in self.workspaces() {
            ws.update(cx, |ws, cx| {
                ws.settings_written_elsewhere(cx);
                cx.notify();
            });
        }
        match self.switcher.clone() {
            Some(open) if open.read(cx).returns() => {
                open.update(cx, |open, cx| open.done(window, cx));
            }
            Some(_) => self.close_switcher(window, cx),
            None => {}
        }
        cx.notify();
    }

    /// Asks what becomes of the accounts of profile `name`, or of the one
    /// shown, and then deletes it (`profile::Delete`, D244).
    pub fn delete(&mut self, name: Option<&str>, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(name) = self.named(name) else {
            return self.say(Self::not_named(name), cx);
        };
        match self.question(&name, cx) {
            Ok(leaves) => self.ask(Asking::Delete(leaves), window, cx),
            Err(why) => self.say(why, cx),
        }
    }

    /// Begins the question about deleting profile `name`: its accounts are
    /// read, unless something refuses the deletion whatever becomes of them.
    pub(super) fn question(
        &mut self,
        name: &str,
        cx: &mut Context<'_, Self>,
    ) -> Result<Leaves, String> {
        let p = self
            .known(name, cx)
            .ok_or("Refused: there is no such profile")?;
        if !self.work.may_start_or_stop() {
            return Err(self.at_work().to_owned());
        }
        let facts = self.deletion_facts(p, name, cx);
        if let Err(why) = Work::idle().begin_deletion(self.connections.table(), p, facts, &[]) {
            return Err(refused(why));
        }
        if self.layouts_unread() {
            return Err(
                "Refused: the saved layouts could not be read, so this profile's could not be \
                 deleted. Start Kyubi again"
                    .to_owned(),
            );
        }
        let title = title(name, cx);
        self.leaving = Some(Leaving {
            profile: p,
            name: name.to_owned(),
            title: title.clone(),
            rows: None,
            warned: false,
            running: false,
            answers: self.switches,
            why: None,
        });
        self.read_leaving(p, name, cx);
        Ok(Leaves {
            name: name.to_owned(),
            title,
        })
    }

    fn deletion_facts(&self, p: ProfileRef, name: &str, cx: &App) -> DeletionFacts {
        DeletionFacts {
            is_default: name == DEFAULT_PROFILE,
            extended: cx
                .try_global::<SettingsGlobal>()
                .is_some_and(|g| g.0.is_base(name)),
            accounts_busy: self.accounts_busy(p, cx),
        }
    }

    /// Reads who the accounts of profile `p` are, for the question.
    fn read_leaving(&mut self, p: ProfileRef, name: &str, cx: &mut Context<'_, Self>) {
        let Some(manager) = cx.try_global::<AccountsGlobal>().map(|g| Arc::clone(&g.0)) else {
            // As in tests: the settings know which there are.
            let of = cx.try_global::<SettingsGlobal>().map_or_default(|g| {
                let accounts = g.0.accounts();
                accounts
                    .filter(|(_, info)| info.profile == name)
                    .filter_map(|(acct, _)| AcctId::parse(acct).ok())
                    .map(|acct| (acct, Text::from("Account".to_owned())))
                    .collect()
            });
            return self.take_leaving(p, of, cx);
        };
        let named = manager.named(name);
        cx.spawn(async move |this, cx| {
            let named = named.await;
            let _gone = this.update(cx, |this, cx| match named {
                Ok(named) => {
                    let of = named.into_iter().map(|account| {
                        let text = Text {
                            drawn: account.user_id.unwrap_or_else(|| account.label.clone()),
                            label: account.label,
                        };
                        (account.acct, text)
                    });
                    this.take_leaving(p, of.collect(), cx);
                }
                Err(_unread) => this.say("Refused: the list of accounts could not be read", cx),
            });
        })
        .detach();
    }

    /// Takes the accounts of profile `p`, keeping what was chosen for those
    /// that were listed before. One that runs is called what its workspace
    /// calls it.
    fn take_leaving(&mut self, p: ProfileRef, of: Vec<(AcctId, Text)>, cx: &mut Context<'_, Self>) {
        let seat = self.seats.get(&p.raw()).cloned();
        let Some(leaving) = self
            .leaving
            .as_mut()
            .filter(|leaving| leaving.profile == p && !leaving.running)
        else {
            return;
        };
        let before = leaving.rows.take().unwrap_or_default();
        let rows = of.into_iter().map(|(acct, text)| {
            if let Some(known) = before.iter().find(|row| row.acct == acct) {
                return known.clone();
            }
            let text = seat
                .as_ref()
                .and_then(|ws| ws.read(cx).title_of_account(acct))
                .unwrap_or(text);
            LeavingRow {
                acct,
                drawn: text.drawn,
                label: text.label,
                fate: None,
                keys: Keys::Safe,
                told: false,
                going: false,
                gone: false,
            }
        });
        leaving.rows = Some(rows.collect());
        self.redraw(cx);
    }

    /// Has the switcher drawn with what the question holds now.
    fn redraw(&self, cx: &mut Context<'_, Self>) {
        if let Some(switcher) = &self.switcher {
            switcher.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// The deletion the switcher asks about, or that runs.
    pub(super) const fn leaving(&self) -> Option<&Leaving> {
        self.leaving.as_ref()
    }

    /// The question about a deletion is closed; a deletion that runs goes on.
    pub(super) fn drop_question(&mut self) {
        if !self.leaving.as_ref().is_some_and(|l| l.running) {
            self.leaving = None;
        }
    }

    /// Takes what is to become of account `acct` of the question.
    /// For one that is to be signed out its actor is asked whether its keys
    /// would be lost; for no other account, and not before.
    pub(super) fn choose(&mut self, acct: AcctId, fate: Fate, cx: &mut Context<'_, Self>) {
        let Some(leaving) = self.leaving.as_mut().filter(|l| !l.running) else {
            return;
        };
        let p = leaving.profile;
        leaving.warned = false;
        leaving.answers += 1;
        let Some(row) = leaving.of(acct) else {
            return;
        };
        row.told = false;
        if fate != Fate::Remove {
            row.fate = Some(fate);
            row.keys = Keys::Safe;
            return self.redraw(cx);
        }
        let Some(answer) = self.ask_keys(p, acct, cx) else {
            return self.say("Refused: the account is not connected yet", cx);
        };
        if let Some(row) = self.leaving.as_mut().and_then(|l| l.of(acct)) {
            row.fate = Some(fate);
            row.keys = Keys::Reading;
        }
        self.redraw(cx);
        cx.spawn(async move |this, cx| {
            // No answer counts as the worse case.
            let stake = keys_at_stake(answer.await.unwrap_or_default());
            let _gone = this.update(cx, |this, cx| this.take_keys(acct, stake, cx));
        })
        .detach();
    }

    /// Asks the actor of `acct`, of the connected profile `p`, whether its
    /// keys would be lost.
    fn ask_keys(
        &self,
        p: ProfileRef,
        acct: AcctId,
        cx: &App,
    ) -> Option<oneshot::Receiver<KeyLossFacts>> {
        let seat = self
            .seats
            .get(&p.raw())
            .filter(|_| self.table().phase(p) == Phase::Active);
        seat.and_then(|ws| ws.read(cx).read_key_loss(acct))
    }

    fn take_keys(&mut self, acct: AcctId, stake: bool, cx: &mut Context<'_, Self>) {
        let row = self.leaving.as_mut().and_then(|l| l.of(acct));
        if let Some(row) = row.filter(|row| row.fate == Some(Fate::Remove)) {
            row.keys = if stake { Keys::AtStake } else { Keys::Safe };
        }
        self.redraw(cx);
    }

    /// Connects the profile the question is about, so that its accounts can
    /// be signed out, and asks on.
    pub(super) fn connect_to_delete(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(leaving) = self.leaving.clone().filter(|l| !l.running) else {
            return;
        };
        self.show(&leaving.name, window, cx);
        if self.table().phase(leaving.profile) == Phase::Active {
            let leaves = Leaves {
                name: leaving.name.clone(),
                title: leaving.title.clone(),
            };
            self.leaving = Some(leaving);
            self.ask(Asking::Delete(leaves), window, cx);
        } else if self.switcher.as_ref().is_none_or(|open| {
            // It waits, or asks whether others may be disconnected for it.
            !open.read(cx).asks_to_delete()
        }) {
            self.drop_question();
        }
    }

    /// "Delete profile" was chosen, or, with `confirmed`, the answer to the
    /// warning that keys may be lost: the deletion begins, unless something
    /// is left to be answered. Whether keys would be lost is read again
    /// first, account after account, since that may have changed.
    pub(super) fn go(&mut self, confirmed: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.work.may_start_or_stop() {
            return self.say(self.at_work(), cx);
        }
        let Some((p, name, rows)) = self
            .leaving
            .as_ref()
            .map(|l| (l.profile, l.name.clone(), l.rows.clone()))
        else {
            return;
        };
        let Some(rows) = rows else {
            return self.say("Refused: the profile's accounts are still being read", cx);
        };
        if !Self::are_all(&name, &rows, cx) {
            self.read_leaving(p, &name, cx);
            return self.say(
                "Refused: the profile's accounts have changed. Look at them again",
                cx,
            );
        }
        if rows.iter().any(|row| row.keys == Keys::Reading) {
            return self.say(
                "Refused: Kyubi is still checking whether an account would lose its keys",
                cx,
            );
        }
        // What refuses it whatever is read of the keys.
        let facts = self.deletion_facts(p, &name, cx);
        let accounts = self.fates(&rows, confirmed, cx);
        match Work::idle().begin_deletion(self.connections.table(), p, facts, &accounts) {
            Ok(_) | Err(WorkRefusal::KeyLossUnconfirmed) => {}
            Err(why) => return self.say(refused(why), cx),
        }
        let leave: Vec<AcctId> = rows
            .iter()
            .filter(|row| row.fate == Some(Fate::Remove))
            .map(|row| row.acct)
            .collect();
        if leave.is_empty() {
            return self.begin(confirmed, window, cx);
        }
        let seat = self.seats.get(&p.raw());
        let removes = cx
            .try_global::<AccountsGlobal>()
            .is_some_and(|manager| manager.0.removing().is_some());
        if removes || !seat.is_some_and(|ws| leave.iter().all(|a| ws.read(cx).may_leave(*a))) {
            return self.say(
                "Refused: an account is being removed, or something else is asked about one that \
                 is to be signed out",
                cx,
            );
        }
        let Some(leaving) = &mut self.leaving else {
            return;
        };
        let answers = leaving.answers;
        for acct in &leave {
            if let Some(row) = leaving.of(*acct) {
                row.keys = Keys::Reading;
            }
        }
        self.redraw(cx);
        cx.spawn_in(window, async move |this, cx| {
            for acct in leave {
                let asked = this.update(cx, |this, cx| this.ask_keys(p, acct, cx));
                let facts = match asked {
                    Ok(Some(answer)) => answer.await.unwrap_or_default(),
                    _ => KeyLossFacts::default(),
                };
                let stake = keys_at_stake(facts);
                let _gone = this.update(cx, |this, cx| this.take_keys(acct, stake, cx));
            }
            let _gone = this.update_in(cx, |this, window, cx| {
                // The question is still open, and answered as it was.
                let same = |l: &Leaving| l.profile == p && l.answers == answers;
                if this.leaving.as_ref().is_some_and(same) {
                    this.begin(confirmed, window, cx);
                }
            });
        })
        .detach();
    }

    /// Whether `rows` are the accounts the registry names for profile `name`,
    /// all of them and no other.
    fn are_all(name: &str, rows: &[LeavingRow], cx: &App) -> bool {
        let Some(manager) = cx.try_global::<AccountsGlobal>() else {
            return Self::count(name, cx) == Some(rows.len());
        };
        let members = manager.0.members(name);
        members.is_some_and(|members| {
            members.len() == rows.len() && rows.iter().all(|row| members.contains(&row.acct))
        })
    }

    /// What is to become of each account, for the core; `loss_confirmed`
    /// where the loss was named and is `confirmed`.
    fn fates(&mut self, rows: &[LeavingRow], confirmed: bool, cx: &App) -> Vec<LeavingAccount> {
        let mut accounts = Vec::with_capacity(rows.len());
        for row in rows {
            let fate = match &row.fate {
                None => AccountFate::Unchosen,
                Some(Fate::Remove) => AccountFate::Remove,
                // One that has gone since is chosen again.
                Some(Fate::Move(to)) => self
                    .known(to, cx)
                    .map_or(AccountFate::Unchosen, AccountFate::Move),
            };
            accounts.push(LeavingAccount {
                fate,
                keys_at_stake: row.keys == Keys::AtStake,
                loss_confirmed: row.told && confirmed,
            });
        }
        accounts
    }

    /// Everything is answered and read: the deletion begins, or the loss of
    /// keys is asked about.
    fn begin(&mut self, confirmed: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((p, name, rows)) = self
            .leaving
            .as_ref()
            .filter(|l| !l.running)
            .and_then(|l| Some((l.profile, l.name.clone(), l.rows.clone()?)))
        else {
            return;
        };
        if !self.work.may_start_or_stop() {
            return self.say(self.at_work(), cx);
        }
        if !Self::are_all(&name, &rows, cx) {
            return self.say(
                "Refused: the profile's accounts have changed. Look at them again",
                cx,
            );
        }
        let facts = self.deletion_facts(p, &name, cx);
        let accounts = self.fates(&rows, confirmed, cx);
        match Work::idle().begin_deletion(self.connections.table(), p, facts, &accounts) {
            Ok(_would_begin) => {}
            Err(WorkRefusal::KeyLossUnconfirmed) => return self.warn_of_loss(cx),
            Err(why) => return self.say(refused(why), cx),
        }
        if !self.may_disconnect(p, Stopping::Deleting(p), cx) {
            return self.say(
                "Refused: the profile is still sending something. Delete it again to stop it",
                cx,
            );
        }
        match self
            .work
            .begin_deletion(self.connections.table(), p, facts, &accounts)
        {
            Err(why) => self.say(refused(why), cx),
            Ok(ticket) => {
                self.doing = Some(Doing::Delete(p));
                // Nor is it connected any more once its time has come.
                let _waited = self.connections.leave(p);
                if let Some(leaving) = &mut self.leaving {
                    leaving.running = true;
                }
                self.carry_out(ticket, window, cx);
            }
        }
    }

    /// Tells the user which accounts may lose their keys. The answer, for
    /// those alone, is a row and a key of its own (`profile::ConfirmKeyLoss`),
    /// so that a double click or a held key is none.
    fn warn_of_loss(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(leaving) = &mut self.leaving {
            leaving.warned = true;
            for row in leaving.rows.iter_mut().flatten() {
                row.told = row.keys == Keys::AtStake;
            }
        }
        self.redraw(cx);
    }

    /// How many accounts the registry names for profile `name`; none when it
    /// cannot be read.
    fn count(name: &str, cx: &App) -> Option<usize> {
        if let Some(manager) = cx.try_global::<AccountsGlobal>() {
            return manager.0.accounts_in(name);
        }
        let settings = cx.try_global::<SettingsGlobal>()?;
        let of = |(_, info): &(&str, &AccountInfo)| info.profile == name;
        Some(settings.0.accounts().filter(of).count())
    }

    /// Carries out the step of `ticket`, and hands it back once it has ended.
    fn carry_out(&mut self, ticket: WorkTicket, window: &mut Window, cx: &mut Context<'_, Self>) {
        let p = ticket.profile();
        let ends = match ticket.step() {
            WorkStep::Disconnect => {
                let seat = self.seats.get(&p.raw()).cloned();
                match seat.filter(|_| self.table().phase(p) == Phase::Active) {
                    // As when the user disconnects it: a login that runs
                    // would outlive the profile.
                    Some(_) if self.accounts_busy(p, cx) => {
                        if let Some(leaving) = &mut self.leaving {
                            leaving.why = Some("An account of it is still being added or changed");
                        }
                        now(false)
                    }
                    // `rested` hands it back.
                    Some(workspace) => {
                        self.waiting = Some(ticket);
                        if !self.stop(p, &workspace, window, cx)
                            && let Some(ticket) = self.waiting.take()
                        {
                            self.reported(ticket, Written::No, window, cx);
                        }
                        return;
                    }
                    None => now(self.table().phase(p) == Phase::Inactive),
                }
            }
            WorkStep::Copy => self.copy(cx),
            WorkStep::WriteRegistry => self.write_names(cx),
            WorkStep::References => self.change_references(cx),
            WorkStep::DropOld => self.drop_old(cx),
            WorkStep::TakeCopyAway => self.take_copy_away(cx),
            WorkStep::Reconnect { shown, .. } => now(self.reconnect(p, shown, window, cx)),
            WorkStep::Remove {
                account,
                loss_confirmed,
            } => self.remove(p, account, loss_confirmed, window, cx),
            WorkStep::MoveAll => self.move_all(cx),
            WorkStep::EraseLayout => self.erase_layout(cx),
            WorkStep::ClearStart => now(self.clear_start(cx)),
            WorkStep::EraseSettings => now(self.erase_settings(cx)),
            // `move_account` holds the ticket of its one step itself.
            WorkStep::MoveAccount => now(false),
        };
        self.redraw(cx);
        cx.spawn_in(window, async move |this, cx| {
            let end = ends.await;
            let _gone = this.update_in(cx, |this, window, cx| {
                this.reported(ticket, end, window, cx);
            });
        })
        .detach();
    }

    /// Profile `p` has stopped: the work that waited for it goes on.
    pub(super) fn rested(
        &mut self,
        p: ProfileRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let waits = |t: &WorkTicket| t.profile() == p && matches!(t.step(), WorkStep::Disconnect);
        if self.waiting.as_ref().is_some_and(waits)
            && let Some(ticket) = self.waiting.take()
        {
            self.reported(ticket, Written::Yes, window, cx);
        }
    }

    /// The step of `ticket` has ended: the core says what follows.
    fn reported(
        &mut self,
        ticket: WorkTicket,
        end: Written,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A quit stops the profiles itself, and every step leaves a state
        // that a start can go on from.
        if self.quitting {
            return;
        }
        let ok = end == Written::Yes;
        match ticket.step() {
            WorkStep::WriteRegistry if ok => self.take_new_name(cx),
            WorkStep::WriteRegistry => {
                if let Some(Doing::Rename(renaming)) = &mut self.doing {
                    renaming.unknown = end == Written::Unknown;
                }
            }
            WorkStep::Remove { account, .. } => {
                if let Some(row) = self.leaving.as_mut().and_then(|l| l.row(account)) {
                    row.going = false;
                    row.gone = ok;
                }
            }
            WorkStep::MoveAll if ok => self.take_moves(cx),
            _ => {}
        }
        let left = match &self.leaving {
            Some(leaving) if leaving.running => Self::count(&leaving.name, cx),
            _ => Some(0),
        };
        let end = match left.filter(|_| ok) {
            Some(left) => StepEnd::Done { left },
            None => StepEnd::Failed,
        };
        match self.work.done(self.connections.table(), ticket, end) {
            WorkNext::Do(next) => self.carry_out(next, window, cx),
            WorkNext::Ended(end) => self.ended(end, window, cx),
            WorkNext::NotRunning => {}
        }
    }

    /// Whether the file of the saved layouts could not be read.
    const fn layouts_unread(&self) -> bool {
        matches!(
            self.read,
            Some(WindowsRead::Failed | WindowsRead::NoRegistry)
        )
    }

    /// Writes the layouts of every profile as this process holds them now,
    /// after an entry was copied or taken out. A file that could not be read
    /// is not written over.
    fn save_layouts(&mut self, cx: &App) -> Ends {
        if self.layouts_unread() {
            return now(false);
        }
        let Some(manager) = cx.try_global::<AccountsGlobal>() else {
            return now(true);
        };
        let Ok(bytes) = self.windows.borrow().bytes() else {
            return now(false);
        };
        // The first profile to connect restores from what was read at launch.
        if self.read.is_some() {
            self.read = Some(WindowsRead::Read(bytes.clone().into()));
        }
        once(manager.0.save_window_layouts(bytes))
    }

    /// `Copy`: the settings folder with the new label, and the layout.
    fn copy(&mut self, cx: &mut Context<'_, Self>) -> Ends {
        let Some(Doing::Rename(renaming)) = &mut self.doing else {
            return now(false);
        };
        let (from, to) = (renaming.from.clone(), renaming.to.clone());
        if cx.has_global::<SettingsGlobal>() {
            let copied = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.copy_profile(&from, &to));
            if let Err(why) = copied {
                renaming.why = Some(why.to_string());
                return now(false);
            }
        }
        renaming.copied = true;
        if let Err(why) = write_label(&to, renaming.label.as_deref(), cx) {
            renaming.why = Some(why);
            return now(false);
        }
        // Beside the old name until everything else has the new one: at no
        // moment is the profile out of the groups it never runs with.
        if cx.has_global::<SettingsGlobal>() {
            let joined = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.join_apart(&from, &to));
            if let Err(why) = joined {
                renaming.why = Some(format!(
                    "which profiles never run together could not follow its name: {why}"
                ));
                return now(false);
            }
        }
        let layout = self.windows.borrow_mut().copy(&from, &to);
        if layout {
            self.save_layouts(cx)
        } else {
            now(true)
        }
    }

    /// `WriteRegistry`: every account of the profile, in one write.
    fn write_names(&self, cx: &App) -> Ends {
        let Some(Doing::Rename(renaming)) = &self.doing else {
            return now(false);
        };
        match cx.try_global::<AccountsGlobal>() {
            Some(manager) => written(manager.0.rename_profile(&renaming.from, &renaming.to)),
            None => now(true),
        }
    }

    /// The registry has the new name: so has everything kept in memory.
    fn take_new_name(&mut self, cx: &mut Context<'_, Self>) {
        let Some(Doing::Rename(renaming)) = &self.doing else {
            return;
        };
        let (from, to) = (renaming.from.clone(), renaming.to.clone());
        self.names.change(renaming.profile, Some(to.clone()));
        Self::put_accounts(&|_, info| (info.profile == from).then(|| to.clone()), cx);
        self.regroup(cx);
    }

    /// Records in the settings which profile each account is in now.
    fn put_accounts(to: &dyn Fn(&str, &AccountInfo) -> Option<String>, cx: &mut Context<'_, Self>) {
        if !cx.has_global::<SettingsGlobal>() {
            return;
        }
        cx.update_global::<SettingsGlobal, _>(|g, _| {
            let moves: Vec<(String, AccountInfo)> =
                g.0.accounts()
                    .filter_map(|(acct, info)| {
                        let profile = to(acct, info)?;
                        let network = info.network;
                        Some((acct.to_owned(), AccountInfo { profile, network }))
                    })
                    .collect();
            for (acct, info) in moves {
                g.0.set_account(&acct, info);
            }
        });
    }

    /// `References`: what else has the old name.
    fn change_references(&mut self, cx: &mut Context<'_, Self>) -> Ends {
        let Some(Doing::Rename(renaming)) = &self.doing else {
            return now(false);
        };
        let (from, to) = (renaming.from.clone(), renaming.to.clone());
        let mut all = true;
        if cx.has_global::<SettingsGlobal>() {
            cx.update_global::<SettingsGlobal, _>(|g, _| {
                all &= g.0.change_start(&from, Some(&to)).is_ok();
                all &= g.0.leave_apart(&from).is_ok();
                for other in g.0.built_on(&from) {
                    all &= g.0.change_base(&other, &from, &to).is_ok();
                }
            });
        }
        let last = self.windows.borrow().last == LastShown::Profile(from);
        if !last {
            return now(all);
        }
        self.windows.borrow_mut().last = LastShown::Profile(to);
        let saved = self.save_layouts(cx);
        if all { saved } else { now(false) }
    }

    /// `DropOld`: the old folder and the layout's old entry. They stay while
    /// another profile's settings are still built on the old name, whose
    /// values it would lose, or may be, for all that can be read.
    fn drop_old(&mut self, cx: &mut Context<'_, Self>) -> Ends {
        let Some(Doing::Rename(renaming)) = &self.doing else {
            return now(false);
        };
        let from = renaming.from.clone();
        let kept = cx
            .try_global::<SettingsGlobal>()
            .is_some_and(|g| g.0.is_base(&from));
        if kept {
            return now(false);
        }
        self.erase(&from, cx)
    }

    /// Deletes the settings folder and the layout of `name`.
    fn erase(&mut self, name: &str, cx: &mut Context<'_, Self>) -> Ends {
        let settings = !cx.has_global::<SettingsGlobal>()
            || cx
                .update_global::<SettingsGlobal, _>(|g, _| g.0.delete_profile(name))
                .is_ok();
        let layout = self.windows.borrow_mut().drop_entry(name);
        let saved = if layout {
            self.save_layouts(cx)
        } else {
            now(true)
        };
        if settings { saved } else { now(false) }
    }

    /// `TakeCopyAway`: what this rename made under the new name, and nothing
    /// that it did not make. Where the registry may name it, it stays.
    fn take_copy_away(&mut self, cx: &mut Context<'_, Self>) -> Ends {
        let Some(Doing::Rename(renaming)) = &self.doing else {
            return now(false);
        };
        if renaming.unknown {
            return now(false);
        }
        if !renaming.copied {
            return now(true);
        }
        let (to, label) = (renaming.to.clone(), renaming.old_label.clone());
        // Where the folder or the file is a link, the label was written to
        // the one file that both names lead to.
        let _undone = write_label(&to, label.as_deref(), cx);
        let left = !cx.has_global::<SettingsGlobal>()
            || cx
                .update_global::<SettingsGlobal, _>(|g, _| g.0.leave_apart(&to))
                .is_ok();
        let erased = self.erase(&to, cx);
        if left { erased } else { now(false) }
    }

    /// `Reconnect`: the profile, by the name it has now, behind the one in
    /// the window if it was not `shown`. It ran until a moment ago, so it
    /// waits for no profile that ended before; but it does not come back
    /// where one that never runs with it runs or waits for its end.
    fn reconnect(
        &mut self,
        p: ProfileRef,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        match self.connect_again(p, shown, window, cx) {
            Ok(()) => true,
            Err(why) => {
                if let Some(Doing::Rename(renaming)) = &mut self.doing {
                    renaming.stays = Some(why);
                }
                false
            }
        }
    }

    fn connect_again(
        &mut self,
        p: ProfileRef,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), String> {
        if let Some(waiting) = self.waits_for_end_of(p, cx) {
            let waiting = self.title_of(waiting, cx);
            return Err(format!(
                "{waiting}, which never runs together with it, waits to be connected"
            ));
        }
        let name = self.names.name(p).map(str::to_owned);
        let name = name.ok_or("there is no such profile")?;
        let settings = profile_settings(&name, cx)?;
        let leaving = self.workspace().clone();
        let front = self.table().shown().filter(|_| !shown);
        if self.connections.connect_now(p) != ShowStep::Started {
            return Err("a profile that never runs together with it is connected".to_owned());
        }
        if let Some(front) = front {
            let _in_front_again = self.connections.connect_now(front);
        }
        let leaving = front.is_none().then_some(&leaving);
        self.start(p, &name, settings, leaving, window, cx);
        self.switches += 1;
        Ok(())
    }

    /// `Remove`: signs the account at place `at` out and removes it.
    fn remove(
        &mut self,
        p: ProfileRef,
        at: usize,
        loss_confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Ends {
        let Some(row) = self.leaving.as_mut().and_then(|l| l.row(at)) else {
            return now(false);
        };
        row.going = true;
        let acct = row.acct;
        let Some(workspace) = self.seats.get(&p.raw()).cloned() else {
            return now(false);
        };
        once(workspace.update(cx, |ws, cx| {
            ws.keeping_focus(window, cx, |ws, window, cx| {
                ws.remove_with_profile(acct, loss_confirmed, window, cx)
            })
        }))
    }

    /// The accounts that move, each with the name of the profile it goes to.
    fn moves(&self) -> Vec<(AcctId, String)> {
        let rows = self.leaving.as_ref().and_then(|l| l.rows.as_ref());
        rows.into_iter()
            .flatten()
            .filter_map(|row| match &row.fate {
                Some(Fate::Move(to)) => Some((row.acct, to.clone())),
                _ => None,
            })
            .collect()
    }

    /// `MoveAll`: every account that moves, in one write.
    fn move_all(&self, cx: &App) -> Ends {
        match cx.try_global::<AccountsGlobal>() {
            Some(manager) => written(manager.0.move_accounts(self.moves())),
            None => now(true),
        }
    }

    /// The registry has the accounts in their new profiles: so have the
    /// settings.
    fn take_moves(&mut self, cx: &mut Context<'_, Self>) {
        let moves = self.moves();
        let to = |acct: &str, _: &AccountInfo| {
            let mut moves = moves.iter();
            moves
                .find(|(moved, _)| moved.to_string() == acct)
                .map(|(_, to)| to.clone())
        };
        Self::put_accounts(&to, cx);
        for row in self
            .leaving
            .iter_mut()
            .flat_map(|l| l.rows.iter_mut().flatten())
        {
            row.gone = true;
        }
    }

    /// `EraseLayout`: the profile's saved layout, and that it was shown last.
    fn erase_layout(&mut self, cx: &mut Context<'_, Self>) -> Ends {
        let Some(name) = self.leaving.as_ref().map(|l| l.name.clone()) else {
            return now(false);
        };
        if self.layouts_unread() {
            return now(false);
        }
        let mut windows = self.windows.borrow_mut();
        let mut changed = windows.drop_entry(&name);
        if windows.last == LastShown::Profile(name) {
            windows.last = LastShown::Nobody;
            changed = true;
        }
        drop(windows);
        if changed {
            self.save_layouts(cx)
        } else {
            now(true)
        }
    }

    /// `ClearStart`: Kyubi no longer starts with the profile, and the groups
    /// that never run together no longer name it.
    fn clear_start(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let Some((name, p)) = self.leaving.as_ref().map(|l| (l.name.clone(), l.profile)) else {
            return false;
        };
        self.part_for_good(p, cx);
        !cx.has_global::<SettingsGlobal>()
            || cx
                .update_global::<SettingsGlobal, _>(|g, _| {
                    g.0.change_start(&name, None)?;
                    g.0.leave_apart(&name)
                })
                .is_ok()
    }

    /// `EraseSettings`: the settings folder, and with it the profile.
    fn erase_settings(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let Some((name, p)) = self.leaving.as_ref().map(|l| (l.name.clone(), l.profile)) else {
            return false;
        };
        let erased = !cx.has_global::<SettingsGlobal>()
            || cx
                .update_global::<SettingsGlobal, _>(|g, _| g.0.delete_profile(&name))
                .is_ok();
        if erased {
            self.names.change(p, None);
            self.regroup(cx);
        }
        erased
    }

    /// The work has ended: what the user is told, and accounts that moved
    /// start where their new profile is connected.
    fn ended(&mut self, end: WorkEnd, window: &mut Window, cx: &mut Context<'_, Self>) {
        let doing = self.doing.take();
        let moves = self.moves();
        let (what, untried) = self.leaving.take().map_or_default(|l| (l.title, l.why));
        let (renamed, why, stays) = match doing {
            Some(Doing::Rename(r)) => (title(&r.to, cx), r.why, r.stays),
            _ => (String::new(), None, None),
        };
        let again = stays.map_or_else(
            || "It was not connected again".to_owned(),
            |why| format!("It was not connected again: {why}"),
        );
        let mut troubles: Vec<SharedString> = Vec::new();
        let mut moved = false;
        let said = match end {
            WorkEnd::Renamed {
                references_left,
                old_left,
                not_reconnected,
            } => {
                if references_left {
                    troubles.push("Some settings still have its old name".into());
                }
                if old_left {
                    troubles.push("Its old settings folder is still there".into());
                }
                if not_reconnected {
                    troubles.push(again.into());
                }
                format!("Renamed to {renamed}")
            }
            WorkEnd::NotRenamed {
                why: halt,
                copy_left,
                not_reconnected,
            } => {
                troubles.push(match why {
                    Some(why) => format!("Its settings could not be copied: {why}").into(),
                    None => halted(halt).into(),
                });
                if copy_left {
                    troubles.push("A copy of its settings is left under the new name".into());
                }
                if not_reconnected {
                    troubles.push(again.into());
                }
                "The profile was not renamed".to_owned()
            }
            WorkEnd::Deleted { moved: done } => {
                moved = done;
                format!("Deleted {what}")
            }
            WorkEnd::DeletedWithAccountsLeft { moved: done, .. } => {
                moved = done;
                troubles.push("An account came to it meanwhile and has no settings of it".into());
                format!("Deleted {what}")
            }
            WorkEnd::NotDeleted { why, moved: done } => {
                moved = done;
                troubles.push(untried.unwrap_or_else(|| halted(why)).into());
                format!("{what} was not deleted")
            }
            // Of a move of one account, or of a ticket that was lost, which
            // the stage never does.
            WorkEnd::Moved | WorkEnd::NotMoved | WorkEnd::GivenUp { .. } => return,
        };
        if moved {
            for (acct, to) in moves {
                let home = self.names.of(&to);
                if let Some(Err(why)) = home.map(|home| self.start_moved(acct, home, cx)) {
                    troubles.push(format!("An account that moved is not connected. {why}").into());
                }
            }
        }
        self.read_exits(cx);
        self.settled(window, cx);
        self.tell_end(said, &troubles, cx);
        // A profile that fell due meanwhile was held back.
        self.look_at_wait(window, cx);
    }

    /// Says how the work ended.
    fn tell_end(&self, mut said: String, troubles: &[SharedString], cx: &mut Context<'_, Self>) {
        if troubles.is_empty() {
            // Not in the switcher, which says what was refused.
            let workspace = self.workspace().clone();
            return workspace.update(cx, |ws, cx| ws.stage_says(said.into(), false, cx));
        }
        for trouble in troubles {
            said = format!("{said}. {trouble}");
        }
        self.tell(said.into(), true, cx);
    }
}
