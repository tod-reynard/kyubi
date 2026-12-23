// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Choosing how much a room or a space notifies (D500):
//! `notifications::Levels` asks in the dialog of mutes, and
//! `notifications::SetLevel` sets a level at once.
//!
//! The level is the setting `notifications.level`, which the account keeps
//! sealed for a room and a space (D146). So the dialog asks the account for
//! a report of the room's settings, as the settings editor does, and a
//! change goes the same way. Which level a room has in the end is the
//! core's (`kyubi_core::levels`), and the account tells it
//! ([`AccountEvent::Levels`]).
//!
//! [`AccountEvent::Levels`]: kyubi_matrix::account::actor::AccountEvent::Levels

use gpui::{App, Context, Window};
use kyubi_core::levels::{Level, LevelFrom, RoomLevel};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::levels::{DIRECT_LEVEL, LEVEL, level_named};
use kyubi_matrix::account::room_settings::RoomChange;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::store::Role;
use serde_json::Value;

use super::actions::{LevelArg, SetLevel};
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
        cx.spawn_in(window, async move |this, cx| {
            let answer = in_words(answer.await);
            let _gone = this.in_place(cx, |this, window, cx| {
                let facts = answer.and_then(|()| {
                    this.level_facts(account, room, cx)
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

    /// What the account reported of the room's level.
    fn level_facts(&self, account: usize, room: RoomKey, cx: &App) -> Option<LevelFacts> {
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
        Some(LevelFacts {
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
        let mut choices: Vec<Choice> = words::LEVELS
            .iter()
            .map(|(level, id, label, says)| {
                Choice::new(id, *label, Run::Level(LevelArg::from(*level)))
                    .says(*says)
                    .current(facts.own == Some(*level))
            })
            .collect();
        let unset = Choice::new("default", "Default", Run::Level(LevelArg::Default));
        choices.insert(
            0,
            match facts.own {
                Some(_) => unset.says(words::UNSET),
                None => unset
                    .says(format!("Now: {}", words::level_label(facts.level.level)))
                    .current(true),
            },
        );
        let outer = if facts.level.from == LevelFrom::Direct {
            DIRECT_LEVEL
        } else {
            LEVEL
        };
        choices.push(Choice::new(
            "settings",
            "Change the account's default…",
            Run::OpenAccountSetting(outer),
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
        let answer = self.ask_room(account, |done| Command::ChangeRoomSettings {
            room,
            changes: vec![RoomChange {
                key: LEVEL.to_owned(),
                value: wanted.map(|level| Value::from(words::level_name(level))),
            }],
            done,
        });
        let space = self.accounts.get(account).is_some_and(|model| {
            model.strip.iter().any(|s| s.space == room)
                || model.rooms.iter().any(|e| e.room == room && e.space)
        });
        let what = if space { "Space" } else { "Room" };
        cx.spawn(async move |this, cx| {
            let answer = in_words(answer.await);
            let _gone = this.update(cx, |this, cx| {
                match answer {
                    Ok(()) => {
                        this.notice = Some(
                            match wanted {
                                Some(level) => {
                                    format!("{what} set to: {}", words::level_label(level))
                                }
                                None => format!("{what} follows the default again"),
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

    /// Whether room `room` of account `account` notifies of nothing: muted
    /// for a while (D340), or by its level (D500).
    pub(in crate::workspace) fn room_is_silent(&self, account: usize, room: RoomKey) -> bool {
        let level = self
            .accounts
            .get(account)
            .and_then(|model| model.levels.get(&room));
        self.room_is_muted(account, room) || level.is_some_and(|known| known.level == Level::Mute)
    }
}
