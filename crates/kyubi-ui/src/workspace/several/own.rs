// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The side of the page for several rooms that is for the user alone:
//! Kyubi's own settings for them (D146).
//!
//! The window knows rooms by key only, so what each has is a report that the
//! account's actor has the settings store make, as for the editor of one
//! room (`room_settings.rs`), and each change goes to the actor, which seals
//! it. Nothing is sent to anybody. Right before a change the room's report
//! is made again and read the same way, and the core compares.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::Context;
use kyubi_core::several_rooms::Value;
use kyubi_core::several_rooms::{
    Agreement, Field, Held, Line as Change, Next, RoomChanges, RoomFacts, Setting, Subject,
    own_write, state_of,
};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::room_settings::RoomChange;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_settings::rooms::{RoomReport, RoomSetting};
use kyubi_settings::shape::Shape;
use kyubi_settings::store::Origin;

use super::super::Workspace;
use super::super::room_settings::in_words;
use super::{Half, Line, Page, Reading, Side, Told, offers, rest_of, stop_text};
use crate::settings::{RoomReports, SettingsGlobal};
use crate::settings_editor::{self, Subject as Shown, expected, readable};

/// What a room is at that has nothing of its own.
const USUAL: u64 = 0;

/// One of Kyubi's settings that a room or a space can have a value of its
/// own for.
struct Known {
    key: &'static str,
    title: &'static str,
    about: String,
    section: &'static str,
    shape: Shape,
    /// Whether spaces have no such setting.
    only_rooms: bool,
    locked: Option<String>,
}

/// The numbers the core knows Kyubi's settings and their values by. A
/// number means the same for as long as the page is there.
#[derive(Default)]
pub(super) struct Names {
    /// The settings, each by its place.
    known: Vec<Known>,
    /// The places of those the page lists, in its order.
    listed: Vec<usize>,
    /// The values, each by its place after [`USUAL`].
    values: Vec<serde_json::Value>,
}

fn number(place: usize) -> u64 {
    u64::try_from(place).unwrap_or(u64::MAX)
}

impl Names {
    fn known(&self, setting: u64) -> Option<&Known> {
        self.known.get(usize::try_from(setting).ok()?)
    }

    fn value(&self, value: u64) -> Option<&serde_json::Value> {
        self.values
            .get(usize::try_from(value).ok()?.checked_sub(1)?)
    }

    /// The number of a value.
    fn number_of(&mut self, value: &serde_json::Value) -> u64 {
        let place = self.values.iter().position(|known| known == value);
        number(place.unwrap_or_else(|| {
            self.values.push(value.clone());
            self.values.len() - 1
        })) + 1
    }

    pub(super) fn value_text(&self, setting: u64, value: u64) -> String {
        if value == USUAL {
            return "Usual".to_owned();
        }
        let (Some(known), Some(value)) = (self.known(setting), self.value(value)) else {
            return String::new();
        };
        let text = readable(&known.shape, &value.to_string());
        let mut letters = text.chars();
        match (&known.shape, letters.next()) {
            (Shape::Toggle, Some(first)) => first.to_uppercase().chain(letters).collect(),
            _ => text,
        }
    }

    /// `value` as the field for `setting` starts out.
    pub(super) fn edit_text(&self, setting: u64, value: u64) -> String {
        self.known(setting)
            .zip(self.value(value))
            .map_or_else(String::new, |(known, value)| known.shape.edit_text(value))
    }

    /// The value that `text` writes for `setting`, or what would.
    pub(super) fn read_value(
        &mut self,
        setting: u64,
        text: &str,
        cx: &gpui::App,
    ) -> Result<Value, String> {
        let known = self.known(setting).ok_or("no such setting")?;
        let value = cx
            .try_global::<SettingsGlobal>()
            .and_then(|settings| settings.0.registry().get(known.key))
            .and_then(|meta| meta.value_from_text(&known.shape.typed(text)).ok())
            .ok_or_else(|| expected(&known.shape))?;
        Ok(Value::Other(self.number_of(&value)))
    }

    /// Takes the settings there are from the reports of rooms and spaces.
    fn learn(&mut self, reports: &[Rc<RoomReport>], cx: &gpui::App) {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return;
        };
        let space = reports.iter().find(|report| report.space);
        let mut all: BTreeMap<&'static str, RoomSetting> = BTreeMap::new();
        for report in reports.iter().filter(|report| !report.space).take(1) {
            all.extend(report.settings.clone());
        }
        for (key, setting) in space.iter().flat_map(|report| &report.settings) {
            all.entry(key).or_insert_with(|| setting.clone());
        }
        // One room's report stands for all: what a setting is called and
        // which values it takes is the same everywhere.
        let one = Shown::Room(Rc::new(RoomReport {
            space: false,
            settings: all,
            draft: None,
        }));
        let notes = settings_editor::ModuleNotes::installed(cx, &|_| false);
        let Ok(view) = settings_editor::view(&settings.0, &one, 0, "", &notes) else {
            return;
        };
        self.listed.clear();
        for row in &view.rows {
            let now = Known {
                key: row.key,
                title: row.title,
                about: row.facts.description.clone(),
                section: row.section_title,
                shape: row.facts.shape.clone(),
                only_rooms: space.is_some_and(|space| !space.settings.contains_key(row.key)),
                locked: row.locked(),
            };
            let place = self.known.iter().position(|known| known.key == row.key);
            let place = place.unwrap_or(self.known.len());
            match self.known.get_mut(place) {
                Some(known) => *known = now,
                None => self.known.push(now),
            }
            self.listed.push(place);
        }
    }

    /// What `room` has each setting at, by its report. This one way of
    /// reading serves the page and the check before each change.
    fn facts(&mut self, room: RoomKey, space: bool, report: Option<&RoomReport>) -> RoomFacts {
        let keys: Vec<&'static str> = self.known.iter().map(|known| known.key).collect();
        let fields = keys
            .into_iter()
            .enumerate()
            .map(|(place, key)| Field {
                setting: Setting::Own(number(place)),
                held: match report.map(|report| report.settings.get(key)) {
                    None => Held::Unread,
                    Some(None) => Held::Without,
                    Some(Some(setting)) => match own_value(setting) {
                        Err(Lost) => Held::Unread,
                        Ok(None) => Held::Is(Value::Other(USUAL)),
                        Ok(Some(value)) => Held::Is(Value::Other(self.number_of(value))),
                    },
                },
            })
            .collect();
        RoomFacts {
            room: room.0,
            space: report.map_or(space, |report| report.space),
            let_in: None,
            fields,
        }
    }
}

/// What a room or space sets could not be read.
struct Lost;

/// The value a room or a space has of its own for a setting: the sealed one,
/// or that of an old plain table of the account's file, which counts there
/// all the same.
fn own_value(setting: &RoomSetting) -> Result<Option<&serde_json::Value>, Lost> {
    if setting.own.is_some() {
        return Ok(setting.own.as_ref());
    }
    let layers = &setting.inspection.layers;
    let unread = layers
        .iter()
        .any(|layer| layer.unread && matches!(layer.origin, Origin::Room(_) | Origin::Space(_)));
    if unread {
        return Err(Lost);
    }
    Ok(setting
        .layer
        .and_then(|place| layers.get(place))
        .and_then(|layer| layer.value.as_ref()))
}

impl Page {
    /// The lines of Kyubi's own settings.
    pub(super) fn own_lines(&self) -> Vec<Line> {
        let half = &self.mine;
        let line = |place: &usize| {
            let known = self.own.known.get(*place)?;
            let own = number(*place);
            let subject = Subject {
                setting: Setting::Own(own),
                only_rooms: known.only_rooms,
            };
            let state = state_of(&half.facts, subject);
            if state.agreement == Agreement::Nowhere {
                return None;
            }
            let chosen = half
                .edits
                .iter()
                .find(|edit| edit.subject.setting == subject.setting)
                .map(|edit| edit.new);
            let mut values: Vec<Value> = Vec::new();
            let given = match &known.shape {
                Shape::Toggle => vec![true.into(), false.into()],
                Shape::Choice(choices) => choices
                    .iter()
                    .map(|choice| choice.value.clone().into())
                    .collect::<Vec<serde_json::Value>>(),
                _ => Vec::new(),
            };
            let writes = given.is_empty();
            for value in given {
                let place = self.own.values.iter().position(|known| *known == value);
                values.extend(place.map(|place| Value::Other(number(place) + 1)));
            }
            // A value the setting no longer offers, or one that was written.
            let there = state.groups.iter().map(|group| group.value).chain(chosen);
            for value in there {
                if value != Value::Other(USUAL) && !values.contains(&value) {
                    values.push(value);
                }
            }
            values.push(Value::Other(USUAL));
            let text = |value: Value| match value {
                Value::Other(value) => self.own.value_text(own, value),
                _ => String::new(),
            };
            let named = values.iter().map(|value| (*value, text(*value))).collect();
            let keys = |rooms: &[u64]| rooms.iter().copied().map(RoomKey).collect::<Vec<_>>();
            let mut which: Vec<(String, Vec<RoomKey>)> = state
                .groups
                .iter()
                .map(|group| (text(group.value), keys(&group.rooms)))
                .collect();
            which.push(("Could not be read".to_owned(), keys(&state.unread)));
            which.push(("Have no such setting".to_owned(), keys(&state.without)));
            which.retain(|(_, rooms)| !rooms.is_empty());
            Some(Line {
                subject,
                id: known.key.to_owned(),
                title: known.title.to_owned(),
                about: known.about.clone(),
                section: known.section,
                offers: offers(named, &state, chosen),
                stacked: false,
                writes,
                locked: known.locked.clone(),
                which,
                effect: None,
                warnings: Vec::new(),
                state,
            })
        };
        self.own.listed.iter().filter_map(line).collect()
    }

    /// Numbers every value the lines offer, so that making them again, which
    /// only reads, finds each.
    fn number_offers(&mut self) {
        let mut given: Vec<serde_json::Value> = vec![true.into(), false.into()];
        for known in &self.own.known {
            if let Shape::Choice(choices) = &known.shape {
                given.extend(choices.iter().map(|choice| choice.value.clone().into()));
            }
        }
        for value in &given {
            self.own.number_of(value);
        }
    }
}

impl Workspace {
    /// Has the store report every room of page `context` again, and makes
    /// its lines from that. While changes are made or listed the rooms are
    /// left alone: what is on screen is what was agreed to.
    pub(super) fn read_own(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        if page.mine.review.is_some() {
            page.mine.stale = page.mine.read;
            return;
        }
        if page.rooms.is_empty() || page.side != Side::Mine && !page.mine.read {
            return;
        }
        if page.mine.reading != Reading::Not {
            page.mine.reading = Reading::Again;
            return;
        }
        page.mine.reading = Reading::Asked;
        page.mine.stale = false;
        let (account, rooms) = (page.account, page.rooms.clone());
        let answers: Vec<_> = rooms
            .iter()
            .map(|room| {
                let room = *room;
                self.ask_room(account, |done| Command::ReportRoomSettings { room, done })
            })
            .collect();
        self.several.pending += 1;
        cx.spawn(async move |this, cx| {
            let mut read = Vec::new();
            for (room, answer) in rooms.into_iter().zip(answers) {
                read.push((room, matches!(answer.await, Ok(Ok(())))));
            }
            let _updated = this.update(cx, |ws, cx| {
                ws.several.pending = ws.several.pending.saturating_sub(1);
                ws.own_read(context, &read, cx);
            });
        })
        .detach();
    }

    /// The reports are there, for the rooms `read` says so of.
    fn own_read(&mut self, context: u64, read: &[(RoomKey, bool)], cx: &mut Context<'_, Self>) {
        let Some(account) = self.several.pages.get(&context).map(|page| page.account) else {
            return;
        };
        let reports: Vec<(RoomKey, bool, Option<Rc<RoomReport>>)> = read
            .iter()
            .map(|(room, told)| {
                let report = told.then(|| self.report_of(account, *room, cx)).flatten();
                (*room, self.is_space(account, *room), report)
            })
            .collect();
        let Some(page) = self.several.pages.get_mut(&context) else {
            return;
        };
        let again = std::mem::take(&mut page.mine.reading) == Reading::Again;
        if page.mine.review.is_none() {
            let known: Vec<Rc<RoomReport>> =
                reports.iter().filter_map(|(.., r)| r.clone()).collect();
            page.own.learn(&known, cx);
            page.number_offers();
            let mut facts = Vec::new();
            for (room, space, report) in &reports {
                // One that was taken out of the page meanwhile is not back.
                if page.rooms.contains(room) {
                    facts.push(page.own.facts(*room, *space, report.as_deref()));
                }
            }
            page.mine = Half {
                read: true,
                facts,
                ..std::mem::take(&mut page.mine)
            };
            self.relist_several(context, Side::Mine, cx);
        }
        if again {
            self.read_own(context, cx);
        }
    }

    /// The store's last report of a room.
    fn report_of(&self, account: usize, room: RoomKey, cx: &gpui::App) -> Option<Rc<RoomReport>> {
        let acct = self.accounts.get(account)?.acct.to_string();
        cx.try_global::<RoomReports>()?.get(&acct, room)
    }

    /// Makes the changes the user agreed to, one after another, and says of
    /// each what became of it.
    pub(super) fn make_own(
        &mut self,
        context: u64,
        account: usize,
        agreed: Vec<RoomChanges>,
        stop: Rc<Cell<bool>>,
        cx: &mut Context<'_, Self>,
    ) {
        self.several.pending += 1;
        cx.spawn(async move |this, cx| {
            for mut changes in agreed {
                loop {
                    let tell = |lines: Vec<Change>, told: Told, cx: &mut gpui::AsyncApp| {
                        let _updated = this.update(cx, |ws, cx| {
                            ws.tell_several(context, Side::Mine, &lines, &told, cx);
                        });
                    };
                    if stop.get() {
                        let why = Told::Not("Not made: stopped".to_owned());
                        tell(rest_of(&changes), why, cx);
                        break;
                    }
                    let room = RoomKey(changes.room());
                    let asked = this.update(cx, |ws, _| {
                        ws.ask_room(account, |done| Command::ReportRoomSettings { room, done })
                    });
                    let read = match asked {
                        Ok(answer) => matches!(answer.await, Ok(Ok(()))),
                        Err(_closed) => return,
                    };
                    let now = this.update(cx, |ws, cx| {
                        let space = ws.is_space(account, room);
                        let report = read.then(|| ws.report_of(account, room, cx)).flatten();
                        let page = ws.several.pages.get_mut(&context)?;
                        Some(page.own.facts(room, space, report.as_deref()))
                    });
                    let Ok(Some(now)) = now else {
                        return;
                    };
                    let checked = changes.check(&now);
                    tell(checked.done, Told::Done, cx);
                    let clear = match checked.next {
                        Next::Over => break,
                        Next::Stop(halt) => {
                            tell(halt.left, Told::Not(stop_text(halt.why).to_owned()), cx);
                            break;
                        }
                        Next::Go(clear) => clear,
                    };
                    let write = match own_write(clear) {
                        Ok(write) => write,
                        // Nothing but Kyubi's settings is on this side.
                        Err(left) => {
                            tell(rest_of(&left), Told::Not("Not made".to_owned()), cx);
                            break;
                        }
                    };
                    let line = write.line();
                    let change = this.update(cx, |ws, _| {
                        let page = ws.several.pages.get(&context)?;
                        page.own.change(line)
                    });
                    let told = match change {
                        Err(_closed) => return,
                        Ok(None) => Told::Not("Not made".to_owned()),
                        Ok(Some(change)) => {
                            let asked = this.update(cx, |ws, _| {
                                ws.ask_room(account, |done| Command::ChangeRoomSettings {
                                    room,
                                    changes: vec![change],
                                    done,
                                })
                            });
                            match asked {
                                Err(_closed) => return,
                                Ok(answer) => match in_words(answer.await) {
                                    Ok(()) => Told::Done,
                                    Err(why) => Told::Not(why),
                                },
                            }
                        }
                    };
                    tell(vec![line], told, cx);
                    changes = write.over();
                }
            }
            let _updated = this.update(cx, |ws, cx| {
                ws.several.pending = ws.several.pending.saturating_sub(1);
                ws.made_several(context, Side::Mine, cx);
            });
        })
        .detach();
    }
}

impl Names {
    /// What the account is asked to change for `line`.
    fn change(&self, line: Change) -> Option<RoomChange> {
        let (Setting::Own(setting), Value::Other(value)) = (line.setting, line.new) else {
            return None;
        };
        Some(RoomChange {
            key: self.known(setting)?.key.to_owned(),
            value: match value {
                USUAL => None,
                value => Some(self.value(value)?.clone()),
            },
        })
    }
}
