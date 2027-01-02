// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Upgrading a room from its Manage view, and the ways between a room and
//! the one that replaced it
//! ([D1266](../../../../docs/architecture.md#decision-records)).
//!
//! The account first reads what an upgrade would mean here ([`Look`]), and the
//! question at the view's foot is made of that. What goes out is a task of its
//! own (D1360), which goes on without the view. Which versions are offered,
//! what has to be asked and whether the yes still holds are the core's answers
//! (`kyubi_core::room_upgrade`).

use std::collections::BTreeSet;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use kyubi_core::layout::PanelId;
use kyubi_core::navigator::Step;
use kyubi_core::room_upgrade::{Line, Question, Refusal, Why};
use kyubi_core::tasks::Item;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::moderation::{Failure, ModerationCommand, Stopper};
use kyubi_matrix::account::room_admin::RoomAdmin;
use kyubi_matrix::account::room_upgrade::{
    Agreed, Leads, Linked, Look, Somebody, Upgrade, UpgradeAnswer, VersionLine,
};
use kyubi_matrix::account::rows::{RoomKey, UserKey};

use super::acting::{Target, counted, step_of};
use super::link_opener;
use super::manage::{PanelState, who_has};
use super::navigator_view::id_text;
use super::people::{UNNAMED_PERSON, plain_name};
use super::questions::Answer;
use super::room_commands::Which;
use super::status::StatusLine;
use super::tasks::job::{Job, Ready, unlisted};
use super::tasks::{About, What, failed_item};
use super::{PanelKind, Workspace};
use crate::a11y::{self, Pressable as _};
use crate::theme::{MARK, OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// The question's actions (D25). `manage::Confirm` and `manage::Cancel`
/// answer it.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    gpui::actions!(
        manage,
        [
            /// Ask what upgrading the room to a newer version would mean, or
            /// bring the others along into the room that replaced it. Nothing
            /// is done before the question is answered.
            Upgrade,
            /// Choose the next version to upgrade to.
            NextVersion,
            /// Choose the previous version to upgrade to.
            PrevVersion,
            /// Have all who can be creators of the new room be that, or none.
            ToggleCreators,
            /// Invite the others to the new room, or don't.
            ToggleInvite,
            /// Put the new room in the old one's place in its spaces, or
            /// don't.
            ToggleSpaces,
        ]
    );

    /// Choose a version to upgrade to by its place, from 0.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = manage)]
    pub struct ChooseVersion {
        /// The version's place.
        pub version: usize,
    }

    /// Make somebody a creator of the new room or not, by their place among
    /// those who can be, from 0.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = manage)]
    pub struct ToggleCreator {
        /// Their place.
        pub person: usize,
    }
}

/// The ways between a room and the one that replaced it.
pub mod ways {
    gpui::actions!(
        timeline,
        [
            /// Go to the room that replaced the one in focus. Asks before it
            /// joins it.
            GoToNewRoom,
            /// Go back to the room that the one in focus replaced.
            GoToOldRoom,
        ]
    );
}

/// How far an upgrade has come.
enum Stage {
    /// The account reads what it would mean.
    Looking(Stopper),
    /// The user is asked.
    Asked,
    /// The requests go out, as this background task.
    Running(u64),
}

/// What the user chose of the question so far.
#[derive(Default)]
struct Chosen {
    /// The version's place among those offered.
    version: Option<usize>,
    /// Who is to be a creator beside the account.
    creators: BTreeSet<u64>,
    invite: bool,
    spaces: bool,
}

/// An upgrade that is asked about or under way in one Manage view.
pub(super) struct Upgrading {
    /// Its number, for answers that come late.
    run: u64,
    stage: Stage,
    look: Option<Box<Look>>,
    chosen: Chosen,
}

/// What the tests read of an upgrade.
#[cfg(test)]
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct UpgradeSnap {
    pub(super) stage: &'static str,
    /// Whether the room is replaced already, and the others are brought
    /// along.
    pub(super) bring: bool,
    /// The versions offered, and the place of the chosen one.
    pub(super) versions: Vec<String>,
    /// The chosen version's place, from 0.
    pub(super) version: Option<usize>,
    /// Who can be a creator beside the account, and how many are to be.
    pub(super) creators: (usize, usize),
    /// How many others there are to invite, and whether they are to be.
    pub(super) invite: (usize, bool),
    /// In how many spaces the new room can take the old one's place, and
    /// whether it is to.
    pub(super) spaces: (usize, bool),
}

impl Upgrading {
    /// Stops reading what nobody waits for any more.
    pub(super) fn drop_check(&self) {
        if let Stage::Looking(stopper) = &self.stage {
            stopper.stop();
        }
    }

    /// How far it is, for a snapshot.
    pub(super) const fn stage_name(&self) -> &'static str {
        match self.stage {
            Stage::Looking(_) => "upgrade_looking",
            Stage::Asked => "upgrade_asked",
            Stage::Running(_) => "upgrade_running",
        }
    }

    #[cfg(test)]
    pub(super) fn snap(&self) -> UpgradeSnap {
        let look = self.look.as_deref();
        UpgradeSnap {
            stage: self.stage_name(),
            bring: look.is_some_and(brings),
            versions: look
                .map_or_default(|look| look.versions.iter().map(|v| v.text.clone()).collect()),
            version: self.chosen.version,
            creators: (self.candidates().len(), self.chosen.creators.len()),
            invite: (look.map_or(0, |look| look.others.len()), self.chosen.invite),
            spaces: (
                look.map_or(0, |look| open_places(look).count()),
                self.chosen.spaces,
            ),
        }
    }

    /// Who can be a creator of the new room beside the account, with the
    /// version chosen.
    fn candidates(&self) -> Vec<&Somebody> {
        let (Some(look), Some(version)) = (self.look.as_deref(), self.chosen.version) else {
            return Vec::new();
        };
        let people = look.creators(version).people;
        let named = people.iter().filter_map(|user| {
            let mut leaders = look.leaders.iter();
            leaders.find(|leader| leader.user.0 == *user)
        });
        named.collect()
    }

    /// Chooses the version at `place`, and with it what the core has for the
    /// creators before the user chose.
    fn choose(&mut self, place: usize) {
        let Some(look) = self
            .look
            .as_deref()
            .filter(|look| place < look.versions.len())
        else {
            return;
        };
        let offer = look.creators(place);
        self.chosen.version = Some(place);
        self.chosen.creators = if offer.on {
            offer.people.into_iter().collect()
        } else {
            BTreeSet::new()
        };
    }

    /// What was read.
    fn fill(&mut self, look: Box<Look>) {
        self.stage = Stage::Asked;
        self.chosen = Chosen {
            invite: look.invite,
            spaces: open_places(&look).next().is_some(),
            ..Chosen::default()
        };
        let first = look.chosen;
        self.look = Some(look);
        if let Some(first) = first {
            self.choose(first);
        }
    }

    /// The core's question about what is chosen, or its refusal. `None` where
    /// the room is replaced already, or no version is chosen.
    fn asks(&self) -> Option<Result<Agreed, Refusal>> {
        let look = self.look.as_deref().filter(|look| !brings(look))?;
        let creators = self.chosen.creators.iter().copied().collect();
        let asked = look.asks(self.chosen.version?, creators);
        Some(asked.map(|(wish, question)| Agreed { wish, question }))
    }
}

fn brings(look: &Look) -> bool {
    look.line == Line::BringAlong
}

/// Whether the room is replaced and nobody and no space is left to bring to the
/// new one.
fn all_brought(look: &Look) -> bool {
    brings(look) && look.others.is_empty() && open_places(look).next().is_none()
}

/// The spaces in which the new room can take the old one's place.
fn open_places(look: &Look) -> impl Iterator<Item = RoomKey> {
    look.places
        .iter()
        .filter(|place| place.may)
        .map(|place| place.space)
}

impl PanelState {
    /// Why nothing can be changed in the view now, if so.
    pub(super) const fn holds_up(&self) -> Option<&'static str> {
        if self.upgrading.is_some() {
            Some("Refused: answer the question about the room's version first")
        } else if self.saving.is_some() {
            Some("Refused: the changes are being saved")
        } else if self.history.is_some() {
            Some("Refused: go back from the history to the settings first")
        } else {
            None
        }
    }
}

impl super::manage::ManageUi {
    /// Whether panel `panel` asks before an upgrade.
    pub(super) fn upgrade_asks(&self, panel: u64) -> bool {
        self.panel(panel)
            .and_then(|state| state.upgrading.as_ref())
            .is_some_and(|upgrading| matches!(upgrading.stage, Stage::Asked))
    }
}

/// What can be done about the room's version: whether the others are only
/// brought along, or why nothing.
pub(super) fn offered(admin: &RoomAdmin) -> Result<bool, String> {
    match admin.version.line {
        Line::Upgrade => Ok(false),
        Line::BringAlong => Ok(true),
        Line::Nothing(why) => Err(match why {
            Why::NotInRoom => "you are not in it".to_owned(),
            Why::NotInNewRoom if admin.version.linked.new_room.is_some() => {
                "you are not in the new room".to_owned()
            }
            Why::NotInNewRoom => "nothing says which room replaced it".to_owned(),
            Why::Level(level) => format!(
                "only {} can upgrade it",
                who_has(level, admin.levels.users_default).to_lowercase()
            ),
            Why::NotRead => "which versions your homeserver has is not known".to_owned(),
            Why::Newest => "your homeserver has no newer version".to_owned(),
        }),
    }
}

/// The room's version, in a few words.
pub(super) fn version_text(version: &VersionLine) -> String {
    let now = version.version.as_deref().unwrap_or("not known");
    if version.linked.replaced {
        return format!("{now}, replaced by another room");
    }
    match version.recommended.as_deref() {
        Some(best) if best != now && version.line == Line::Upgrade => {
            format!("{now}; your homeserver recommends {best}")
        }
        _ => now.to_owned(),
    }
}

/// What the user is told before an upgrade, a sentence each.
fn sentences(question: &Question, space: bool) -> Vec<String> {
    let what = if space { "space" } else { "room" };
    let version = String::from_utf8_lossy(&question.version);
    let mut said = vec![format!(
        "Your homeserver makes a new {what} of version {version}, which takes the place of this \
         one. This cannot be undone."
    )];
    if question.unstable {
        said.push(format!(
            "Your homeserver does not call version {version} finished. The new {what} may break."
        ));
    }
    let others = usize::try_from(question.others).unwrap_or(usize::MAX);
    if others > 0 {
        let others = counted(others, "other person here is", "other people here are");
        said.push(format!(
            "The {others} not in the new {what} at first{}",
            if question.shut {
                ", and it may take an invitation to get in."
            } else {
                "; anybody can join it."
            }
        ));
    }
    if !space {
        said.push(if question.encrypted {
            "What was written so far stays in this room, encrypted. Nobody can read it from the \
             new one."
                .to_owned()
        } else {
            "What was written so far stays in this room. The new one begins empty.".to_owned()
        });
    }
    if question.unlimited {
        said.push(if question.creators.is_empty() {
            format!(
                "You will be the creator of the new {what}: nobody can ever take your power over \
                 it away."
            )
        } else {
            format!(
                "{} beside you will be creators of the new {what}: nobody can ever take your power \
                 over it away, or theirs.",
                counted(question.creators.len(), "other person", "others")
            )
        });
    }
    said
}

fn refusal_text(refusal: Refusal) -> String {
    match refusal {
        Refusal::NotInRoom => "You are not in this room".to_owned(),
        Refusal::Replaced => "Somebody has replaced this room already".to_owned(),
        Refusal::Level(level) => format!("This takes power level {level}"),
        Refusal::Version => "Your homeserver cannot use that version here".to_owned(),
        Refusal::Creator(_) => {
            "Somebody chosen as a creator may not upgrade the room any more".to_owned()
        }
    }
}

/// How the answer to one step leaves it in the list of tasks.
fn listed(answer: &UpgradeAnswer) -> (Item, Option<String>) {
    match answer {
        UpgradeAnswer::Replaced(_) | UpgradeAnswer::Placed => (Item::Done, None),
        UpgradeAnswer::Changed => (
            Item::Failed,
            Some("The room changed since you were asked".to_owned()),
        ),
        UpgradeAnswer::Refused(refusal) => (Item::Refused, Some(refusal_text(*refusal))),
        UpgradeAnswer::NoPlace => (
            Item::Refused,
            Some("You may not change this space's list".to_owned()),
        ),
        UpgradeAnswer::Failed(Failure::Unclear) => (
            Item::Unclear,
            Some("No answer; look at the room before you try again".to_owned()),
        ),
        UpgradeAnswer::Failed(failure) => (failed_item(*failure), Some(failure.to_string())),
        UpgradeAnswer::Invited(answer) => step_of(*answer),
        UpgradeAnswer::Gone => (
            Item::Refused,
            Some("They are not in the old room any more".to_owned()),
        ),
    }
}

/// What came of an upgrade, as its answers come.
#[derive(Default)]
struct Came {
    new: Option<RoomKey>,
    /// Why there is no new room.
    upgrade: Option<String>,
    changed: bool,
    spaces: usize,
    people: usize,
}

impl Came {
    fn hear(&mut self, answer: &UpgradeAnswer) {
        let (item, why) = listed(answer);
        match answer {
            UpgradeAnswer::Replaced(room) => self.new = Some(*room),
            UpgradeAnswer::Changed => self.changed = true,
            UpgradeAnswer::Placed => {}
            UpgradeAnswer::Invited(_) | UpgradeAnswer::Gone => {
                self.people += usize::from(item != Item::Done);
            }
            _ => {
                self.spaces += 1;
                self.upgrade = why;
            }
        }
    }

    /// What was not done, in whole sentences. `upgrades` says whether the
    /// room was to be replaced too.
    fn problems(&self, upgrades: bool) -> Vec<String> {
        if self.changed {
            return vec![CHANGED.to_owned()];
        }
        if upgrades && self.new.is_none() {
            let why = self.upgrade.as_deref();
            let why = why.unwrap_or("The account was stopped before it was done");
            return vec![format!("The room was not upgraded. {why}.")];
        }
        let mut said = Vec::new();
        if self.spaces > 0 {
            said.push(format!(
                "The new room is not in this one's place in {}.",
                counted(self.spaces, "space", "spaces")
            ));
        }
        if self.people > 0 {
            said.push(format!(
                "{} not invited. The list of tasks says why.",
                counted(self.people, "person was", "people were")
            ));
        }
        said
    }
}

/// What was agreed to is not what would be done any more.
const CHANGED: &str = "The room changed since you were asked, so nothing was done.";

/// Over those who can be creators of the new room.
const CREATORS: &str = "Creators beside you, whose power nobody can ever take away:";

/// A room's name in a sentence, which anybody in it may have made long.
fn shortened(name: &str) -> String {
    plain_name(name).chars().take(80).collect()
}

/// What a label calls somebody.
fn called(somebody: &Somebody) -> String {
    let name = somebody.name.as_deref().map(plain_name);
    name.filter(|name| !name.is_empty())
        .unwrap_or_else(|| UNNAMED_PERSON.to_owned())
}

impl Workspace {
    /// The focused Manage view's upgrade, to change what is chosen in it.
    fn choosing(&mut self, cx: &mut Context<'_, Self>, f: impl FnOnce(&mut Upgrading)) {
        let panel = self.managed().map(|(panel, ..)| panel);
        let asked = panel
            .and_then(|panel| self.manage.panel_mut(panel))
            .and_then(|state| state.upgrading.as_mut())
            .filter(|upgrading| matches!(upgrading.stage, Stage::Asked));
        let Some(upgrading) = asked else {
            self.refuse("Refused: no question about the room's version is open", cx);
            return;
        };
        f(upgrading);
        self.data_revision += 1;
        cx.notify();
    }

    /// `manage::Upgrade`: reads what it would mean, and asks.
    pub(super) fn ask_upgrade(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, account, room)) = self.managed() else {
            self.refuse("Refused: go to a room's Manage view first", cx);
            return;
        };
        if let Some(why) = self.manage.panel(panel).and_then(PanelState::holds_up) {
            self.refuse(why, cx);
            return;
        }
        let Some(admin) = self.admin_of(account, room) else {
            self.refuse("Refused: the room was not read yet", cx);
            return;
        };
        if let Err(why) = offered(admin) {
            self.status = Some(StatusLine::refused(format!("Refused: {why}")));
            cx.notify();
            return;
        }
        // The homeserver copies what the room is set to now.
        if self.manage_count(panel, cx) > 0 {
            self.refuse("Refused: save or discard the changes first", cx);
            return;
        }
        self.look_at_upgrade(panel, (account, room), None, window, cx);
    }

    /// Reads what an upgrade would mean for panel `panel`, whose foot says
    /// `note` meanwhile.
    fn look_at_upgrade(
        &mut self,
        panel: u64,
        (account, room): (usize, RoomKey),
        note: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let (done, answer) = tokio::sync::oneshot::channel();
        let (stopper, stop) = unlisted();
        let command = Command::Moderation(ModerationCommand::LookUpgrade { room, stop, done });
        let sent = self
            .accounts
            .get(account)
            .filter(|model| !model.removed)
            .is_some_and(|model| model.handle.command(command).is_ok());
        if !sent {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        let run = self.manage.begin_run();
        let Some(state) = self.manage.panel_mut(panel) else {
            stopper.stop();
            self.manage.end_run();
            return;
        };
        state.problems = note.into_iter().collect();
        state.upgrading = Some(Upgrading {
            run,
            stage: Stage::Looking(stopper),
            look: None,
            chosen: Chosen::default(),
        });
        self.data_revision += 1;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let look = answer.await.unwrap_or(Err(Failure::Stopped));
            let _updated = this.update_in(cx, |this, window, cx| {
                this.manage.end_run();
                this.upgrade_read(run, look, window, cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The panel whose upgrade is run `run`.
    fn upgrade_of(&mut self, run: u64) -> Option<(u64, &mut PanelState)> {
        self.manage.panels_mut().find(|(_, state)| {
            let upgrading = state.upgrading.as_ref();
            upgrading.is_some_and(|upgrading| upgrading.run == run)
        })
    }

    fn upgrade_read(
        &mut self,
        run: u64,
        look: Result<Box<Look>, Failure>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((panel, state)) = self.upgrade_of(run) else {
            return;
        };
        match look {
            Ok(look) if matches!(look.line, Line::Upgrade | Line::BringAlong) => {
                if let Some(upgrading) = &mut state.upgrading {
                    upgrading.fill(look);
                }
            }
            Ok(_) => {
                state.upgrading = None;
                state.problems = vec!["The room cannot be upgraded any more.".to_owned()];
            }
            Err(failure) => {
                state.upgrading = None;
                state.problems = vec![format!(
                    "What an upgrade would mean could not be read: {failure}."
                )];
            }
        }
        if self.layout.focused_panel().raw() == panel {
            self.sync_focus(window, cx);
        }
    }

    /// `manage::Confirm` while an upgrade is asked about.
    pub(super) fn confirm_upgrade(
        &mut self,
        panel: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(state) = self.manage.panel(panel) else {
            return;
        };
        let (account, room) = state.at();
        let Some(upgrading) = &state.upgrading else {
            return;
        };
        let Some(look) = upgrading.look.as_deref() else {
            return;
        };
        let bring = brings(look);
        let agreed = match upgrading.asks() {
            None if bring => None,
            None => {
                self.refuse("Refused: choose a version first", cx);
                return;
            }
            Some(Ok(agreed)) => Some(agreed),
            Some(Err(refusal)) => {
                let text = format!("Refused: {}", refusal_text(refusal));
                self.status = Some(StatusLine::refused(text));
                cx.notify();
                return;
            }
        };
        let chosen = &upgrading.chosen;
        let spaces: Vec<RoomKey> = open_places(look).filter(|_| chosen.spaces).collect();
        let people: Vec<&Somebody> = look.others.iter().filter(|_| chosen.invite).collect();
        if bring && spaces.is_empty() && people.is_empty() {
            self.refuse("Refused: nothing is chosen", cx);
            return;
        }
        // The new room has no name here yet, so the steps go by the old one.
        let steps = agreed
            .iter()
            .map(|_| About::Room(Which::Room(room)))
            .chain(spaces.iter().map(|space| About::Room(Which::Room(*space))))
            .chain(people.iter().map(|somebody| {
                About::Person(Target {
                    room: look.new_room.unwrap_or(room),
                    user: somebody.user,
                    name: somebody.name.clone(),
                    id: Some(somebody.id.clone()),
                })
            }))
            .collect();
        let users: Vec<UserKey> = people.iter().map(|somebody| somebody.user).collect();
        let (ready, stop) = Ready::new();
        let (answers, mut come) = tokio::sync::mpsc::unbounded_channel();
        let upgrades = agreed.is_some();
        let command = Command::Moderation(ModerationCommand::Upgrade {
            upgrade: Upgrade {
                room,
                agreed,
                new_room: look.new_room,
                spaces,
                people: users,
            },
            stop,
            answers,
        });
        let sent = self
            .accounts
            .get(account)
            .filter(|model| !model.removed)
            .is_some_and(|model| model.handle.command(command).is_ok());
        if !sent {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        let run = upgrading.run;
        self.manage.hold_idle();
        let job = Job {
            account: Some(account),
            what: What::Upgrade { room, bring },
            steps,
            ready,
        };
        let task = self.run_job_in(job, window, cx, async move |doing, this, cx| {
            let mut came = Came::default();
            while let Some(new) = doing.answers(&mut come, cx).await {
                let _updated = this.update(cx, |this, cx| {
                    for (at, answer) in new {
                        came.hear(&answer);
                        doing.heard(this, at, listed(&answer), cx);
                    }
                    this.data_revision += 1;
                    cx.notify();
                });
            }
            let _updated = this.update_in(cx, |this, window, cx| {
                doing.over(this, cx);
                this.manage.end_run();
                this.upgraded(run, upgrades, &came, window, cx);
                this.data_revision += 1;
                cx.notify();
            });
        });
        if let Some(state) = self.manage.panel_mut(panel)
            && let Some(upgrading) = &mut state.upgrading
        {
            upgrading.stage = Stage::Running(task);
        }
        self.data_revision += 1;
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// Run `run` is over: says what was not done, or that all was.
    fn upgraded(
        &mut self,
        run: u64,
        upgrades: bool,
        came: &Came,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let problems = came.problems(upgrades);
        let found = self.upgrade_of(run).map(|(panel, state)| {
            state.upgrading = None;
            if !came.changed {
                state.problems.clone_from(&problems);
            }
            (panel, state.at())
        });
        if let Some((panel, at)) = found
            && came.changed
        {
            let note = format!("{CHANGED} Look at the question again.");
            self.look_at_upgrade(panel, at, Some(note), window, cx);
        } else if problems.is_empty() {
            self.notice = Some(
                if upgrades {
                    "The room is upgraded: the new one takes its place"
                } else {
                    "The others are brought along"
                }
                .into(),
            );
        } else if found.is_none() {
            self.status = Some(StatusLine::failed(problems.join(" ")));
        }
        if found.is_some_and(|(panel, _)| self.layout.focused_panel().raw() == panel) {
            self.sync_focus(window, cx);
        }
    }

    /// `manage::Cancel` while an upgrade is asked about or under way.
    pub(super) fn cancel_upgrade(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(state) = self.manage.panel_mut(panel) else {
            return;
        };
        match state.upgrading.as_ref().map(|upgrading| &upgrading.stage) {
            Some(Stage::Running(task)) => {
                let task = *task;
                self.end_task(task, cx);
            }
            Some(Stage::Looking(_) | Stage::Asked) => {
                if let Some(upgrading) = state.upgrading.take() {
                    upgrading.drop_check();
                }
                state.problems.clear();
            }
            None => {}
        }
    }

    /// Where the room in focus leads, as far as it is known.
    fn linked_here(&self) -> Option<(u64, usize, &Linked)> {
        let panel = self.layout.focused_panel();
        let p = panel.raw();
        match self.panel_kind(panel) {
            PanelKind::Manage(account, room) => {
                let admin = self.admin_of(account, room)?;
                Some((p, account, &admin.version.linked))
            }
            PanelKind::RoomInfo(account, room) => {
                Some((p, account, self.room_info.linked(account, room)?))
            }
            PanelKind::Timeline(account, room) => {
                Some((p, account, self.features.linked(account, room)?))
            }
            _ => None,
        }
    }

    /// Whether there is a way to a newer room from here, and to an older.
    pub(super) fn leads_on(&self) -> (bool, bool) {
        let linked = self.linked_here().map(|(.., linked)| linked);
        (
            linked.is_some_and(|linked| linked.new_room.is_some()),
            linked.is_some_and(|linked| linked.old_room.is_some()),
        )
    }

    fn go_to_led(&mut self, newer: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let led = self.linked_here().and_then(|(panel, account, linked)| {
            let to: &Option<Leads> = if newer {
                &linked.new_room
            } else {
                &linked.old_room
            };
            Some((panel, account, to.as_ref()?.href.clone()))
        });
        let Some((panel, account, href)) = led else {
            self.refuse(
                if newer {
                    "Refused: no room replaced this one"
                } else {
                    "Refused: this room replaced no other"
                },
                cx,
            );
            return;
        };
        self.send_link(panel, account, href, link_opener::Agreed::No, window, cx);
    }

    /// The bar over the composer of a room that another one replaced.
    pub(super) fn render_replaced_bar(
        &self,
        panel: PanelId,
        account: usize,
        room: RoomKey,
    ) -> Option<AnyElement> {
        let t = &self.tokens;
        let linked = self.features.linked(account, room)?;
        if !linked.replaced {
            return None;
        }
        let p = panel.raw();
        let text = "This room was replaced by a newer one. The talk goes on there.";
        let base = format!("kyubi.panel.timeline.{p}.replaced");
        let go = linked.new_room.is_some().then(|| {
            self.text_button(
                p,
                format!("{base}.go"),
                "Go to the new room",
                true,
                Box::new(ways::GoToNewRoom),
            )
        });
        Some(
            div()
                .flex_none()
                .px(scaled(14.))
                .pt(spaced(6.))
                .child(
                    div()
                        .id(SharedString::from(format!("replaced-{p}")))
                        .role(Role::Status)
                        .aria_label(text)
                        .accessibility_id(base)
                        .debug_selector(|| format!("replaced-{p}"))
                        .pl(scaled(13.))
                        .pr(scaled(7.))
                        .py(spaced(6.))
                        .flex()
                        .flex_row()
                        .flex_wrap()
                        .items_center()
                        .gap(scaled(9.))
                        .rounded(RADIUS_CONTROL)
                        .border(OUTLINE)
                        .border_color(t.divider)
                        .text_size(scaled(13.))
                        .child(div().flex_1().min_w(scaled(180.)).child(text))
                        .children(go),
                )
                .into_any_element(),
        )
    }

    /// The version's line: what it is, and the button that does something
    /// about it.
    pub(super) fn render_version(
        &self,
        p: u64,
        id: &str,
        admin: &RoomAdmin,
        open: bool,
    ) -> (String, Vec<AnyElement>) {
        let value = version_text(&admin.version);
        // As tall as the buttons, so that nothing moves when a question takes
        // them away.
        let words = div()
            .min_h(scaled(32.))
            .flex()
            .items_center()
            .text_color(self.tokens.text_muted)
            .child(value.clone())
            .into_any_element();
        let mut controls = vec![words];
        if !open {
            return (value, controls);
        }
        if let Ok(bring) = offered(admin) {
            let label = if bring {
                "Bring the others along\u{2026}"
            } else {
                "Upgrade\u{2026}"
            };
            let ask = Box::new(actions::Upgrade);
            controls.push(self.text_button(p, format!("{id}.upgrade"), label, false, ask));
        }
        if admin.version.linked.new_room.is_some() {
            controls.push(self.text_button(
                p,
                format!("{id}.go"),
                "Go to the new room",
                false,
                Box::new(ways::GoToNewRoom),
            ));
        }
        (value, controls)
    }

    /// The question before an upgrade, or how far one has come.
    pub(super) fn render_upgrade(
        &self,
        p: u64,
        base: &str,
        space: bool,
        upgrading: &Upgrading,
    ) -> Vec<AnyElement> {
        let base = &format!("{base}.upgrade");
        let status = |text: String| {
            div()
                .id(SharedString::from(format!("upgrade-{p}-status")))
                .role(Role::Status)
                .aria_label(text.clone())
                .accessibility_id(format!("{base}.status"))
                .flex_1()
                .text_size(scaled(12.5))
                .child(text)
        };
        let cancel =
            |label: &str| Answer::plain("cancel", label.to_owned(), super::manage::actions::Cancel);
        let bar = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.));
        match &upgrading.stage {
            Stage::Looking(_) => vec![
                bar.child(status("Looking at the room\u{2026}".to_owned()))
                    .child(self.answers(p, base, vec![cancel("Cancel")], &[]))
                    .into_any_element(),
            ],
            Stage::Running(task) => {
                let mut text = self.upgrade_progress(*task);
                let mut then: Vec<Answer> = self.pause_answer(*task).into_iter().collect();
                if let Some(note) = self.task_note(*task) {
                    text = format!("{text} {note}");
                }
                then.push(cancel("Stop"));
                vec![
                    bar.child(status(text))
                        .child(self.answers(p, base, then, &[]))
                        .into_any_element(),
                ]
            }
            Stage::Asked => {
                let Some(look) = upgrading.look.as_deref() else {
                    return Vec::new();
                };
                let confirm = if brings(look) {
                    "Bring them along"
                } else {
                    "Upgrade"
                };
                let confirm = Answer::strong(
                    "confirm",
                    confirm.to_owned(),
                    super::manage::actions::Confirm,
                );
                let answers = if all_brought(look) {
                    vec![cancel("Close")]
                } else {
                    vec![confirm, cancel("Cancel")]
                };
                vec![
                    self.render_upgrade_question(p, base, space, upgrading, look),
                    self.answers(p, base, answers, &[]).into_any_element(),
                ]
            }
        }
    }

    /// How far task `task` has come, in a few words.
    fn upgrade_progress(&self, task: u64) -> String {
        match self.tasks.tally_of(task) {
            Some((_, steps)) if steps < 2 => "Upgrading\u{2026}".to_owned(),
            Some((over, steps)) => format!("{over} of {steps} steps\u{2026}"),
            None => "Upgrading\u{2026}".to_owned(),
        }
    }

    fn render_upgrade_question(
        &self,
        p: u64,
        base: &str,
        space: bool,
        upgrading: &Upgrading,
        look: &Look,
    ) -> AnyElement {
        let t = &self.tokens;
        let what = if space { "space" } else { "room" };
        let title = if brings(look) {
            if all_brought(look) {
                "Everybody is brought along".to_owned()
            } else {
                "Bring the others along?".to_owned()
            }
        } else {
            format!("Upgrade this {what}?")
        };
        let mut said = match upgrading.asks() {
            Some(Ok(agreed)) => sentences(&agreed.question, space),
            Some(Err(refusal)) => vec![format!("{}.", refusal_text(refusal))],
            None if brings(look) => vec![match look.new_name.as_deref().map(shortened) {
                Some(name) if !name.is_empty() => {
                    format!("This {what} was replaced by \u{201c}{name}\u{201d}.")
                }
                _ => format!("This {what} was replaced."),
            }],
            None => vec!["Choose a version.".to_owned()],
        };
        if all_brought(look) {
            said.push("Nobody is left to invite, and no space to change.".to_owned());
        } else if brings(look) {
            said.push("What is chosen here is done for that one.".to_owned());
        }
        let places = open_places(look).count();
        let shut = look.places.len() - places;
        if shut > 0 {
            said.push(format!(
                "It stays as it is in {} whose list you may not change.",
                counted(shut, "space", "spaces")
            ));
        }
        let chosen = &upgrading.chosen;
        let boxed = |part: &str, label: String, on, action| {
            self.check_box(format!("{base}.{part}"), label.into(), on, Some(p), action)
        };
        let mut choices: Vec<AnyElement> = Vec::new();
        if !look.versions.is_empty() {
            choices.push(self.render_versions(p, base, look, chosen.version));
        }
        let candidates = upgrading.candidates();
        if !candidates.is_empty() {
            choices.push(
                div()
                    .id(SharedString::from(format!("upgrade-{p}-creators")))
                    .role(Role::Label)
                    .aria_label(CREATORS)
                    .aria_value(CREATORS)
                    .pt(spaced(4.))
                    .text_color(t.text_muted)
                    .child(CREATORS)
                    .into_any_element(),
            );
        }
        choices.extend(candidates.into_iter().enumerate().map(|(at, somebody)| {
            let on = chosen.creators.contains(&somebody.user.0);
            let toggle = Box::new(actions::ToggleCreator { person: at });
            let label = called(somebody);
            div()
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(8.))
                .child(boxed(&format!("creator.{at}"), label, on, toggle))
                // The name alone is anybody's to take.
                .child(
                    div()
                        .text_size(scaled(11.5))
                        .text_color(t.text_muted)
                        .child(id_text(somebody.id.clone(), &[somebody.id.as_str()])),
                )
                .into_any_element()
        }));
        if !look.others.is_empty() {
            let label = match look.others.len() {
                1 => format!("Invite the one other person to the new {what}"),
                n => format!("Invite the {n} others to the new {what}"),
            };
            let toggle = Box::new(actions::ToggleInvite);
            choices.push(boxed("invite", label, chosen.invite, toggle));
        }
        if places > 0 {
            let mut named = look.places.iter().filter(|place| place.may);
            let only = named.next().filter(|_| places == 1);
            let only = only.and_then(|place| place.name.as_deref().map(shortened));
            let label = format!(
                "Put the new {what} in this one's place in {}",
                only.unwrap_or_else(|| counted(places, "space", "spaces"))
            );
            let toggle = Box::new(actions::ToggleSpaces);
            choices.push(boxed("spaces", label, chosen.spaces, toggle));
        }
        div()
            .id(SharedString::from(format!("upgrade-{p}-question")))
            .role(Role::AlertDialog)
            .aria_label(format!("{title} {}", said.join(" ")))
            .accessibility_id(format!("{base}.question"))
            .debug_selector(|| format!("upgrade-{p}-question"))
            .max_h(scaled(420.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(scaled(5.))
            .text_size(scaled(12.5))
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_size(scaled(14.))
                    .child(title),
            )
            .children(said.into_iter().map(|line| div().child(line)))
            .child(
                div()
                    .pt(spaced(4.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(scaled(5.))
                    .children(choices),
            )
            .into_any_element()
    }

    /// The versions to choose from, side by side.
    fn render_versions(
        &self,
        p: u64,
        base: &str,
        look: &Look,
        chosen: Option<usize>,
    ) -> AnyElement {
        let t = &self.tokens;
        let count = look.versions.len();
        let values = look.versions.iter().enumerate().map(|(at, version)| {
            let on = chosen == Some(at);
            let id = format!("{base}.version.{at}");
            let text = if version.stable {
                version.text.clone()
            } else {
                format!("{} (unfinished)", version.text)
            };
            let choose = Box::new(actions::ChooseVersion { version: at });
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::RadioButton)
                .aria_label(text.clone())
                .aria_toggled(on.into())
                .aria_position_in_set(at + 1)
                .aria_size_of_set(count)
                .pressable(id, a11y::click_handler(Some(p), choose))
                .cursor_pointer()
                .when(!on, |d| d.hover(|d| d.bg(t.hover)))
                .px(scaled(8.))
                .py(spaced(3.))
                .rounded(RADIUS_CONTROL)
                .border(MARK)
                .border_color(if on { t.accent } else { t.border })
                .when(on, |d| d.bg(t.selection))
                .child(text)
        });
        let label = "Version";
        let row: Div = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(5.));
        row.child(label)
            .child(
                div()
                    .id(SharedString::from(format!("upgrade-{p}-versions")))
                    .role(Role::RadioGroup)
                    .aria_label(label)
                    .accessibility_id(format!("{base}.versions"))
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(4.))
                    .children(values),
            )
            .into_any_element()
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: gpui::InteractiveElement>(
    root: E,
    cx: &mut Context<'_, Workspace>,
) -> E {
    let step = |forward: Step| {
        move |upgrading: &mut Upgrading| {
            let count = upgrading
                .look
                .as_ref()
                .map_or(0, |look| look.versions.len());
            let next = match (upgrading.chosen.version, forward) {
                (None, _) => 0,
                (Some(at), Step::Prev) => at.saturating_sub(1),
                (Some(at), _) => (at + 1).min(count.saturating_sub(1)),
            };
            upgrading.choose(next);
        }
    };
    root.on_action(cx.listener(|this, _: &actions::Upgrade, w, cx| this.ask_upgrade(w, cx)))
        .on_action(cx.listener(move |this, _: &actions::NextVersion, _, cx| {
            this.choosing(cx, step(Step::Next));
        }))
        .on_action(cx.listener(move |this, _: &actions::PrevVersion, _, cx| {
            this.choosing(cx, step(Step::Prev));
        }))
        .on_action(cx.listener(|this, a: &actions::ChooseVersion, _, cx| {
            this.choosing(cx, |upgrading| upgrading.choose(a.version));
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleCreators, _, cx| {
            this.choosing(cx, |upgrading| {
                let all: BTreeSet<u64> = upgrading.candidates().iter().map(|s| s.user.0).collect();
                let on = upgrading.chosen.creators == all;
                upgrading.chosen.creators = if on { BTreeSet::new() } else { all };
            });
        }))
        .on_action(cx.listener(|this, a: &actions::ToggleCreator, _, cx| {
            this.choosing(cx, |upgrading| {
                let user = upgrading.candidates().get(a.person).map(|s| s.user.0);
                if let Some(user) = user
                    && !upgrading.chosen.creators.remove(&user)
                {
                    upgrading.chosen.creators.insert(user);
                }
            });
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleInvite, _, cx| {
            this.choosing(cx, |upgrading| {
                let any = upgrading
                    .look
                    .as_ref()
                    .is_some_and(|look| !look.others.is_empty());
                upgrading.chosen.invite = any && !upgrading.chosen.invite;
            });
        }))
        .on_action(cx.listener(|this, _: &actions::ToggleSpaces, _, cx| {
            this.choosing(cx, |upgrading| {
                let look = upgrading.look.as_deref();
                let any = look.is_some_and(|look| open_places(look).next().is_some());
                upgrading.chosen.spaces = any && !upgrading.chosen.spaces;
            });
        }))
        .on_action(cx.listener(|this, _: &ways::GoToNewRoom, w, cx| this.go_to_led(true, w, cx)))
        .on_action(cx.listener(|this, _: &ways::GoToOldRoom, w, cx| this.go_to_led(false, w, cx)))
}
