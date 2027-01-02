// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Choosing how much a room or a space notifies (D500):
//! `notifications::Levels` asks in the dialog of mutes, and
//! `notifications::SetLevel` sets a level at once.
//!
//! The level is the setting `notifications.messages.level`, which the account keeps
//! sealed for a room and a space (D146). So the dialog asks the account for
//! a report of the room's settings, as the settings editor does, and a
//! change goes the same way. Which level a room has in the end is the
//! core's (`kyubi_core::levels`), and the account tells it
//! ([`AccountEvent::Levels`]).
//!
//! [`AccountEvent::Levels`]: kyubi_matrix::account::actor::AccountEvent::Levels

use gpui::{App, Context, Window};
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::levels::{self, Level, LevelFrom, RoomLevel};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::everyone::{ROOM_MENTIONS, room_mentions_named};
use kyubi_matrix::account::levels::{DIRECT_LEVEL, FOLLOW, LEVEL, level_named};
use kyubi_matrix::account::quiet::QuietCommand;
use kyubi_matrix::account::room_settings::RoomChange;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::rooms::RoomSetting;
use kyubi_settings::store::Role;
use serde_json::Value;
use tokio::sync::oneshot;

use super::actions::{CountsArg, LevelArg, SetLevel, SetRoomMentions};
use super::dialog::{Choice, Run};
use super::{Asked, Subject, words};
use crate::settings::RoomReports;
use crate::settings_editor::layer_words;
use crate::workspace::Workspace;
use crate::workspace::room_settings::in_words;
use crate::workspace::staged::InPlace as _;
use crate::workspace::status::StatusLine;

/// What the dialog says of a room's or a space's level.
pub(super) struct LevelFacts {
    /// Whether it is a space.
    pub(super) space: bool,
    /// What it sets of its own.
    pub(super) own: Option<Level>,
    /// Whether an old plain table of the account's settings file sets that,
    /// which no choice in the dialog changes.
    pub(super) in_file: bool,
    /// A policy decides.
    pub(super) locked: bool,
    /// The level in force there, and where it comes from.
    pub(super) level: RoomLevel,
    /// Whether that is the mute of the whole account.
    pub(super) account_muted: bool,
    /// Which scope sets the level outside of it, in words; none for the
    /// registered default.
    pub(super) set_by: Option<String>,
    /// What a message to everyone counts as there (D506).
    pub(super) everyone: RoomMentions,
    /// The level it has with nothing set for it (D1444).
    pub(super) default: Level,
    /// Whether that comes from the setting for direct messages.
    pub(super) default_is_direct: bool,
    /// What another app set for the room, where following it applies.
    pub(super) other: Option<Level>,
    /// Whether choosing the default leaves that behind.
    pub(super) leaves: bool,
}

/// What the settings say of messages to everyone in a room or a space.
#[derive(Clone, Copy)]
struct EveryoneFacts {
    /// What such a message counts as there.
    now: RoomMentions,
    /// What it would count as if the room or space set nothing itself.
    outer: RoomMentions,
}

/// What `setting` is outside the room or space that was reported.
fn outside(setting: &RoomSetting) -> Option<&Value> {
    let found = &setting.inspection;
    let layers = found
        .layers
        .get(..setting.layer.unwrap_or(found.layers.len()))?;
    let set = layers
        .iter()
        .rfind(|layer| !matches!(layer.role, Role::Ignored(_) | Role::Inactive))
        .and_then(|layer| layer.value.as_ref());
    Some(set.unwrap_or(&found.default))
}

impl Workspace {
    /// `notifications::Levels`: asks for the level of the focused panel's
    /// room, of what is selected in the navigator, or with `space` of the
    /// space whose tab it shows.
    pub(in crate::workspace) fn ask_level(
        &mut self,
        space: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = None;
        match self.level_subject(space) {
            Some((account, room)) => self.ask_level_of(account, room, window, cx),
            None => self.refuse("Refused: no room or space is selected", cx),
        }
    }

    /// What `notifications::Levels` and `SetLevel` are about.
    fn level_subject(&self, space: bool) -> Option<(usize, RoomKey)> {
        // The inbox's selected room has no settings to open, but can be
        // muted and so can be given a level.
        let room = if space { None } else { self.quiet_room() };
        room.and_then(|found| Some((found.account, found.room?)))
            .or_else(|| self.settings_room(space))
            .filter(|(account, _)| self.accounts.get(*account).is_some_and(|a| !a.removed))
    }

    /// Asks the account what the room or space sets and what it follows, and
    /// opens the dialog with its answer.
    pub(super) fn ask_level_of(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let asked = Asked {
            subject: Subject {
                account,
                room: Some(room),
            },
            from: window.focused(cx),
        };
        let answer = self.ask_room(account, |done| Command::ReportRoomSettings { room, done });
        let decides = self.ask_level_facts(account, room);
        cx.spawn_in(window, async move |this, cx| {
            let answer = in_words(answer.await);
            let decides = decides.await.ok().flatten();
            let _gone = this.in_place(cx, |this, window, cx| {
                let facts = answer.and_then(|()| {
                    this.level_facts(account, room, decides, cx)
                        .ok_or_else(|| "Refused: its settings could not be read".to_owned())
                });
                match facts {
                    Ok(facts) => this.offer_levels(&asked, room, &facts, window, cx),
                    Err(why) => this.refuse(StatusLine::failed(why), cx),
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Asks the account what decides the room's level. A space has none, and
    /// an account that has stopped answers nothing.
    fn ask_level_facts(
        &self,
        account: usize,
        room: RoomKey,
    ) -> oneshot::Receiver<Option<levels::LevelFacts>> {
        let (done, answer) = oneshot::channel();
        if let Some(model) = self.accounts.get(account)
            && !self.is_space(account, room)
        {
            let ask = QuietCommand::Level { room, done };
            let _stopped = model.handle.command(Command::Quiet(ask));
        }
        answer
    }

    /// What the account reported of the room's level, with what `decides`
    /// it.
    fn level_facts(
        &self,
        account: usize,
        room: RoomKey,
        decides: Option<levels::LevelFacts>,
        cx: &App,
    ) -> Option<LevelFacts> {
        let model = self.accounts.get(account)?;
        let report = cx
            .try_global::<RoomReports>()?
            .get(&model.acct.to_string(), room)?;
        let setting = report.settings.get(LEVEL)?;
        let found = &setting.inspection;
        let read = |value: &Value| level_named(value.as_str()?);
        let own = setting
            .layer
            .and_then(|at| found.layers.get(at)?.value.as_ref())
            .and_then(read);
        let level = match model.levels.get(&room) {
            Some(level) => *level,
            // A space has no messages, so the account reports no level of it.
            None => RoomLevel {
                level: read(&found.value)?,
                from: match own {
                    Some(_) => LevelFrom::Room,
                    None => LevelFrom::Outer,
                },
            },
        };
        // What the scopes outside the room say is not what applies: the
        // account's mute is (D504).
        let account_muted =
            level.from == LevelFrom::Outer && Some(level.level) != read(&found.value);
        // The room's own level stands over the others in the report.
        let outer = if found.locked {
            read(&found.value)?
        } else {
            read(outside(setting)?)?
        };
        let unset = decides.map(|decides| {
            levels::unset(levels::LevelFacts {
                own,
                outer,
                pinned: found.locked,
                ..decides
            })
        });
        let default = unset.map_or(outer, |unset| unset.default.level);
        Some(LevelFacts {
            default,
            default_is_direct: unset.is_some_and(|u| u.default.from == LevelFrom::Direct),
            other: unset.and_then(|unset| unset.other),
            leaves: unset.is_some_and(|unset| unset.other.is_some()),
            everyone: self.everyone_facts(account, room, cx)?.now,
            space: report.space,
            account_muted,
            own,
            in_file: setting.in_file(),
            locked: found.locked,
            level,
            set_by: found
                .layers
                .iter()
                .rfind(|layer| layer.role == Role::Winner)
                .map(layer_words),
        })
    }

    /// What the account reported of messages to everyone there.
    fn everyone_facts(&self, account: usize, room: RoomKey, cx: &App) -> Option<EveryoneFacts> {
        let model = self.accounts.get(account)?;
        let report = cx
            .try_global::<RoomReports>()?
            .get(&model.acct.to_string(), room)?;
        let setting = report.settings.get(ROOM_MENTIONS)?;
        let read = |value: &Value| room_mentions_named(value.as_str()?);
        Some(EveryoneFacts {
            now: read(&setting.inspection.value)?,
            outer: read(outside(setting)?)?,
        })
    }

    /// Opens the dialog of the levels, with the one that is set selected.
    fn offer_levels(
        &mut self,
        asked: &Asked,
        room: RoomKey,
        facts: &LevelFacts,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // The keys went somewhere else while the account answered: nothing
        // takes them from there.
        if window.focused(cx) != asked.from {
            return;
        }
        let account = asked.subject.account;
        let name = self.accounts.get(account).map_or_else(String::new, |m| {
            let space = m.strip.iter().find(|s| s.space == room);
            space.map_or_else(|| m.room_name(room), |s| s.name.clone())
        });
        // Another app's level is ticked as what it is, and not as the default,
        // which it isn't (D1444).
        let elsewhere = facts.own.is_none() && facts.level.from == LevelFrom::Homeserver;
        let mut choices: Vec<Choice> = words::LEVELS
            .iter()
            .map(|(level, id, label, says)| {
                let elsewhere = elsewhere && facts.level.level == *level;
                let says = if elsewhere {
                    format!("{} {says}", words::IN_ANOTHER_APP)
                } else {
                    (*says).to_owned()
                };
                Choice::new(id, *label, Run::Level(LevelArg::from(*level)))
                    .says(says)
                    .current(elsewhere || facts.own == Some(*level))
            })
            .collect();
        choices.insert(
            0,
            Choice::new("default", "Default", Run::Level(LevelArg::Default))
                .says(words::default_says(facts.default, facts.leaves))
                .current(facts.own.is_none() && !elsewhere),
        );
        // Once it was left behind, there is a way back to it.
        if let Some(other) = facts.other.filter(|_| !elsewhere) {
            let follow = Run::Level(LevelArg::OtherApp);
            choices.push(
                Choice::new("other_app", "As another app set it", follow)
                    .says(words::level_label(other)),
            );
        }
        let outer = if facts.default_is_direct {
            DIRECT_LEVEL
        } else {
            LEVEL
        };
        let (label, says) = words::ROOM_MENTIONS;
        choices.push(
            Choice::new("room_mentions", label, Run::RoomMentions)
                .says(says)
                .ticked(facts.everyone == RoomMentions::Mention),
        );
        choices.push(Choice::new(
            "settings",
            "Change the account's default…",
            Run::OpenSetting(outer),
        ));
        let title = format!("Notifications in {name}");
        let text = words::level(facts);
        self.open_dialog(asked.subject, title, text, choices, window, cx);
    }

    /// `notifications::SetLevel`.
    pub(in crate::workspace) fn set_level(
        &mut self,
        action: &SetLevel,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = None;
        match self.level_subject(action.space) {
            Some((account, room)) => self.write_level(account, room, action.level, cx),
            None => self.refuse("Refused: no room or space is selected", cx),
        }
    }

    /// Has the account keep `level` for the room or space, or take its own
    /// away, and says what came of it.
    pub(super) fn write_level(
        &mut self,
        account: usize,
        room: RoomKey,
        level: LevelArg,
        cx: &mut Context<'_, Self>,
    ) {
        let wanted = level.level();
        let own = RoomChange {
            key: LEVEL.to_owned(),
            value: wanted.map(|level| Value::from(words::level_name(level))),
        };
        // A level of the room's own stands over what another app set. Without
        // one the account says whether there is such a thing.
        let decides = wanted
            .is_none()
            .then(|| self.ask_level_facts(account, room));
        let what = if self.is_space(account, room) {
            "Space"
        } else {
            "Room"
        };
        cx.spawn(async move |this, cx| {
            let mut changes = vec![own];
            if let Some(decides) = decides {
                let decides = decides.await.ok().flatten();
                let unset = decides.map(levels::unset);
                let follow = level == LevelArg::OtherApp;
                if follow && unset.is_none_or(|unset| unset.other.is_none()) {
                    let why = "Refused: no other app decides how much this room notifies";
                    let _gone = this.update(cx, |this, cx| this.refuse(why, cx));
                    return;
                }
                // Nothing is kept of a choice that leaves nothing behind.
                let leaves = unset.is_some_and(|unset| unset.leaves);
                changes.push(RoomChange {
                    key: FOLLOW.to_owned(),
                    value: leaves.then(|| Value::from(follow)),
                });
            }
            let asked = this.update(cx, |this, _| {
                this.ask_room(account, |done| Command::ChangeRoomSettings {
                    room,
                    changes,
                    done,
                })
            });
            let Ok(answer) = asked else { return };
            let answer = in_words(answer.await);
            let _gone = this.update(cx, |this, cx| {
                match answer {
                    Ok(()) => {
                        this.notice = Some(
                            match (wanted, level) {
                                (Some(level), _) => {
                                    format!("{what} set to: {}", words::level_label(level))
                                }
                                (None, LevelArg::OtherApp) => {
                                    format!("{what} follows the other app again")
                                }
                                (None, _) => format!("{what} follows the default again"),
                            }
                            .into(),
                        );
                    }
                    Err(why) => this.status = Some(StatusLine::failed(why)),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Whether `room` of account `account` is a space.
    pub(in crate::workspace) fn is_space(&self, account: usize, room: RoomKey) -> bool {
        self.accounts.get(account).is_some_and(|model| {
            model.strip.iter().any(|s| s.space == room)
                || Self::timeline_entry(model, room).is_some_and(|entry| entry.space)
        })
    }

    /// `notifications::SetRoomMentions`.
    pub(in crate::workspace) fn set_room_mentions(
        &mut self,
        action: &SetRoomMentions,
        cx: &mut Context<'_, Self>,
    ) {
        self.status = None;
        match self.level_subject(action.space) {
            Some((account, room)) => self.write_room_mentions(account, room, action.counts, cx),
            None => self.refuse("Refused: no room or space is selected", cx),
        }
    }

    /// Has the account keep what a message to everyone counts as in the room
    /// or space, and says what came of it. Without `counts` it is the other
    /// of the two than now, and nothing of its own where what the room or
    /// space follows says that already.
    pub(super) fn write_room_mentions(
        &mut self,
        account: usize,
        room: RoomKey,
        counts: Option<CountsArg>,
        cx: &mut Context<'_, Self>,
    ) {
        let unread = || "Refused: its settings could not be read".to_owned();
        let report = self.ask_room(account, |done| Command::ReportRoomSettings { room, done });
        cx.spawn(async move |this, cx| {
            let report = in_words(report.await);
            let asked = this.update(cx, |this, cx| {
                report?;
                let facts = this.everyone_facts(account, room, cx).ok_or_else(unread)?;
                let (now, own) = match counts {
                    Some(CountsArg::Default) => (facts.outer, None),
                    Some(CountsArg::Mention) => {
                        (RoomMentions::Mention, Some(RoomMentions::Mention))
                    }
                    Some(CountsArg::Message) => {
                        (RoomMentions::Ordinary, Some(RoomMentions::Ordinary))
                    }
                    None => {
                        let other = match facts.now {
                            RoomMentions::Mention => RoomMentions::Ordinary,
                            RoomMentions::Ordinary => RoomMentions::Mention,
                        };
                        (other, Some(other).filter(|other| *other != facts.outer))
                    }
                };
                let answer = this.ask_room(account, |done| Command::ChangeRoomSettings {
                    room,
                    changes: vec![RoomChange {
                        key: ROOM_MENTIONS.to_owned(),
                        value: own.map(|own| Value::from(words::room_mentions_name(own))),
                    }],
                    done,
                });
                Ok((now, answer))
            });
            let done = match asked {
                Ok(Ok((now, answer))) => in_words(answer.await).map(|()| now),
                Ok(Err(why)) => Err(why),
                Err(_) => return,
            };
            let _gone = this.update(cx, |this, cx| {
                this.room_mentions_written(account, room, done, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// Says what became of a change to what `@room` counts as, in the open
    /// dialog too where that is about the same room.
    fn room_mentions_written(
        &mut self,
        account: usize,
        room: RoomKey,
        done: Result<RoomMentions, String>,
        cx: &mut Context<'_, Self>,
    ) {
        match done {
            Ok(now) => {
                let ticked = now == RoomMentions::Mention;
                let counts = if ticked {
                    "a mention"
                } else {
                    "an ordinary message"
                };
                let place = if self.is_space(account, room) {
                    "space"
                } else {
                    "room"
                };
                self.notice = Some(format!("@room counts as {counts} in this {place}").into());
                let subject = Subject {
                    account,
                    room: Some(room),
                };
                if let Some(dialog) = &self.quiet.dialog {
                    dialog.update(cx, |dialog, cx| {
                        if dialog.is_about(subject) {
                            dialog.tick(Run::RoomMentions, ticked, cx);
                        }
                    });
                }
            }
            Err(why) => self.status = Some(StatusLine::failed(why)),
        }
        self.data_revision += 1;
        cx.notify();
    }
}
