// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Changes of the room in a timeline (D1030, D1031,
//! [ui-and-keyboard.md, Changes of the room](../../../../docs/ui-and-keyboard.md#changes-of-the-room)):
//! one muted line each, runs of them folded into one, and what differs
//! under a line that is opened.
//!
//! The core decides which look a change has, how the runs fold and what
//! differs (`kyubi_core::changes`). Which runs are open is kept for a room of
//! an account, so that every panel of it has the same rows; which
//! differences are, for a panel, with its open `details`.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::*;
use gpui::{AnyElement, App, Context, Div, ListState, Role, SharedString, WeakEntity, Window, div};
use kyubi_core::changes::{Look, Place, RunRow, Stands, change_kind, places, toggled};
use kyubi_core::key_pool::RowKind;
use kyubi_core::renderer::UnsupportedEvents;
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::changes::{Change, DELETION, Difference, MEMBER, What};
use kyubi_matrix::account::room_settings::LookupFor;
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, TimelineRow};

use super::change_lines::{Learnt, Lines, NameSpot};
use super::change_words::{self, Said};
use super::context_menu::HasMenu as _;
use super::context_menu::actions::Subject;
use super::focused_row::Shows;
use super::rich_rows::actions::ToggleDetails;
use super::row_actions::{Dispatched, row_kind};
use super::row_notes::{self, LOCK_APART, Note};
use super::row_readers::Group;
use super::timeline_view::{
    AVATAR_GAP, BODY_LINE, FRAME_APART, RoundEdge, account_edge, divider_text, frame_from,
    frame_pad,
};
use super::{Workspace, labels, link_tips, text_select};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::features::Looks;
use crate::theme::{OUTLINE, RADIUS_CONTROL, TEXT, fonts, scaled, shape, spaced};

/// How many lines of a difference are drawn before a button for the rest.
const LINES: usize = 6;

/// The place among a change's open `details` of its difference, and of all
/// of its lines.
const DIFFERENCE: usize = 0;
pub(super) const ALL_LINES: usize = 1;

/// The size of a change's text, in design pixels.
const SMALL: f32 = 12.;

pub mod actions {
    //! The actions on a run of changes.
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impl gpui's Action derive generates; the arguments are plain integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Open the run of changes of the room that the selected line is in, so
    /// that each has its own line, or close it to one line again (D1030).
    #[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = timeline)]
    pub struct ToggleFold {
        /// The panel's ID, as the snapshot gives it; the focused panel when
        /// absent. A click names the panel it was in.
        #[serde(default)]
        pub panel: Option<u64>,
        /// The row's key, as the snapshot gives it; the selected row when
        /// absent.
        #[serde(default)]
        pub row: Option<u64>,
    }
}

/// A difference, and the event's JSON it was read from.
type Read = (Arc<str>, Rc<Difference>);

/// What the workspace keeps of the changes of rooms.
#[derive(Default)]
pub(super) struct ChangesUi {
    /// The rows whose runs are open, for each room of an account.
    open: HashMap<(usize, RoomKey), Vec<u64>>,
    /// The differences read, by the event's JSON they were read from.
    read: RefCell<HashMap<RowKey, Read>>,
    /// What previews said that rooms are called.
    pub(super) learnt: Learnt,
}

/// How many differences read are kept.
const KEPT: usize = 64;

impl ChangesUi {
    /// Forgets what the previews of account `index` told.
    pub(super) fn forget_account(&mut self, index: usize) {
        self.learnt.retain(|(account, _), _| *account != index);
    }

    /// Moves the open rows of (`account`, `room`) to the keys `carried`
    /// names for them.
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        for key in self.open.get_mut(&(account, room)).into_iter().flatten() {
            if let Some(to) = carried.get(key) {
                *key = *to;
            }
        }
    }

    /// What differs between the content of `row`'s event and the one before
    /// it.
    pub(super) fn difference(&self, row: &TimelineRow) -> Option<Rc<Difference>> {
        let json = row.source.as_ref()?.original.as_ref()?;
        let mut read = self.read.borrow_mut();
        if let Some((from, difference)) = read.get(&row.key)
            && from == json
        {
            return Some(Rc::clone(difference));
        }
        let difference = Rc::new(Difference::read(json)?);
        if read.len() >= KEPT {
            read.clear();
        }
        read.insert(row.key, (Arc::clone(json), Rc::clone(&difference)));
        Some(difference)
    }
}

/// How the changes of a list's rows stood when they were last drawn, by the
/// rows' keys.
#[derive(Default)]
pub(super) struct LastPlaces(RefCell<HashMap<u64, Place>>);

/// Whether a row that stood at `a` and stands at `b` may have another
/// height: where its run ends does not count.
fn alike(a: Place, b: Place) -> bool {
    match (a, b) {
        (Place::Closed { changes: a, .. }, Place::Closed { changes: b, .. })
        | (Place::Opened { changes: a, .. }, Place::Opened { changes: b, .. }) => a == b,
        (a, b) => std::mem::discriminant(&a) == std::mem::discriminant(&b),
    }
}

impl LastPlaces {
    /// Has `list` measure again each row whose change stands otherwise in
    /// `places` than when it was last drawn.
    pub(super) fn settle<'r>(
        &self,
        list: &ListState,
        rows: impl IntoIterator<Item = &'r TimelineRow>,
        places: &[Stood],
    ) {
        let now: HashMap<u64, Place> = rows
            .into_iter()
            .zip(places)
            .enumerate()
            .filter_map(|(at, (row, stood))| {
                let place = stood.change?;
                let before = self.0.borrow().get(&row.key.0).copied();
                if before.is_some_and(|before| !alike(before, place)) {
                    list.remeasure_items(at..at + 1);
                }
                Some((row.key.0, place))
            })
            .collect();
        *self.0.borrow_mut() = now;
    }
}

/// How a row stands in a timeline panel's list.
#[derive(Clone, Copy)]
pub(super) struct Stood {
    /// What it is to the selection and the reader (KS-35).
    pub(super) kind: RowKind,
    /// Where it stands among the changes around it, for a change that no
    /// module draws.
    pub(super) change: Option<Place>,
}

/// What `row` is among the changes around it, drawn as `kind` says and with
/// the look `looks` gives a change.
fn stands(row: &TimelineRow, kind: RowKind, looks: &Looks) -> Stands {
    match &row.content {
        RowContent::Change(change) => match (kind, looks.of(row, change)) {
            // A module's line for a type obeys the type's setting too.
            (RowKind::Module, Look::Hidden) => Stands::Nothing,
            (RowKind::Module, _) => Stands::Drawn,
            (_, look) => Stands::Change(look),
        },
        RowContent::Virtual(divider) => {
            if divider_text(*divider).is_some() {
                Stands::Drawn
            } else {
                Stands::Nothing
            }
        }
        _ if kyubi_core::key_pool::selectable(kind) => Stands::Drawn,
        _ => Stands::Nothing,
    }
}

/// The line of `row` where it is a deleted message that stands by itself
/// (D1033).
pub(super) fn deletion(row: &TimelineRow) -> Option<Said> {
    match &row.content {
        // It names no room.
        RowContent::Change(change) if change.is_deleted_message() => {
            Some(change_words::line(row, change, &|_| None))
        }
        _ => None,
    }
}

/// Whether `row` is a deleted message.
pub(super) fn is_deletion(row: &TimelineRow) -> bool {
    matches!(&row.content, RowContent::Change(change) if change.is_deleted_message())
}

/// Which panel a change is drawn in, and how it stands there.
pub(super) struct ChangeFrame<'a> {
    /// The panel's view, as accessibility IDs name it.
    pub(super) view: &'static str,
    /// The start of the row's element ID.
    pub(super) id: String,
    /// The list's role for a row.
    pub(super) role: Role,
    pub(super) panel: u64,
    pub(super) place: (usize, RoomKey),
    /// The row's place among those drawn, from 0, and how many are.
    pub(super) at: Option<(usize, usize)>,
    pub(super) selected: bool,
    pub(super) shown: bool,
    pub(super) readers: Option<Group<'a>>,
    pub(super) select: Box<dyn gpui::Action>,
    pub(super) workspace: WeakEntity<Workspace>,
}

impl Workspace {
    /// How each row of (`account`, `room`) stands in the room's timeline
    /// panels: what draws it, and where a change stands in its run.
    pub(super) fn stood(
        &self,
        account: usize,
        room: RoomKey,
        modules: &Modules,
        setting: UnsupportedEvents,
        cx: &App,
    ) -> Vec<Stood> {
        let rows = self.rows_standing(account, room, (modules, setting), cx);
        let run_rows: Vec<RunRow> = rows.iter().map(|(row, _)| *row).collect();
        places(&run_rows, self.open_runs(account, room))
            .into_iter()
            .zip(rows)
            .map(|(place, (row, kind))| match row.stands {
                Stands::Change(_) => Stood {
                    kind: change_kind(place),
                    change: Some(place),
                },
                // A module draws none of a type that is hidden.
                Stands::Nothing if kind == RowKind::Module => Stood {
                    kind: RowKind::Undrawn,
                    change: None,
                },
                Stands::Nothing | Stands::Drawn => Stood { kind, change: None },
            })
            .collect()
    }

    /// The rows of (`account`, `room`) as the core's `places` and `toggled`
    /// take them, each with the kind it is drawn by where it is no change.
    fn rows_standing(
        &self,
        account: usize,
        room: RoomKey,
        (modules, setting): (&Modules, UnsupportedEvents),
        cx: &App,
    ) -> Vec<(RunRow, RowKind)> {
        let dispatched = Dispatched::Chosen {
            modules,
            resolutions: self.features.resolutions(account, Some(room)),
            setting,
        };
        let looks = self.looks(account, room, LookupFor::Room, cx);
        self.accounts
            .get(account)
            .and_then(|model| model.timelines.get(&room))
            .into_iter()
            .flatten()
            .map(|row| {
                let kind = row_kind(row, dispatched);
                let run_row = RunRow {
                    key: row.key.0,
                    stands: stands(row, kind, &looks),
                };
                (run_row, kind)
            })
            .collect()
    }

    /// The look the settings give the changes and the deleted messages of
    /// (`account`, `room`), in its timeline or in its threads.
    pub(super) fn looks(
        &self,
        account: usize,
        room: RoomKey,
        target: LookupFor,
        cx: &App,
    ) -> Looks {
        self.accounts
            .get(account)
            .map_or_else(Looks::default, |model| {
                self.features
                    .looks(account, room, target, &model.acct.to_string(), cx)
            })
    }

    fn open_runs(&self, account: usize, room: RoomKey) -> &[u64] {
        self.changes
            .open
            .get(&(account, room))
            .map_or(&[], Vec::as_slice)
    }

    /// [`Self::stood`] with what draws the room's rows now.
    pub(super) fn stood_now(&self, account: usize, room: RoomKey, cx: &App) -> Vec<Stood> {
        let modules = super::row_actions::modules_or_none(cx);
        let setting = self.unsupported_in(account, room, cx);
        self.stood(account, room, &modules, setting, cx)
    }

    /// Where a panel of (`account`, `room`) has its selection on a change
    /// that is folded into a run, moves it to the run's line, which stands
    /// for the change now: the run got an older first change, or was closed.
    pub(super) fn selection_to_runs(&mut self, account: usize, room: RoomKey, cx: &App) {
        let panels: Vec<(u64, RowKey)> = self
            .panels_of(account, room)
            .into_iter()
            .filter_map(|panel| Some((panel, self.timeline_ui.get(&panel)?.selected?)))
            .collect();
        if panels.is_empty() {
            return;
        }
        let stood = self.stood_now(account, room, cx);
        let Some(rows) = self
            .accounts
            .get(account)
            .and_then(|model| model.timelines.get(&room))
        else {
            return;
        };
        let moved: Vec<(u64, RowKey)> = panels
            .into_iter()
            .filter_map(|(panel, key)| {
                let at = rows.iter().position(|row| row.key == key)?;
                let Some(Place::Within { head }) = stood.get(at)?.change else {
                    return None;
                };
                Some((panel, rows.get(head)?.key))
            })
            .collect();
        for (panel, key) in moved {
            self.timeline_ui.entry(panel).or_default().selected = Some(key);
        }
    }

    /// Opens the run that `key` of (`account`, `room`) is folded into, so
    /// that a way to that change finds it.
    pub(super) fn unfold_to(&mut self, account: usize, room: RoomKey, key: RowKey, cx: &App) {
        if let Some(Place::Within { .. }) = self.change_place(account, room, key, cx) {
            self.changes
                .open
                .entry((account, room))
                .or_default()
                .push(key.0);
        }
    }

    /// `timeline::ToggleFold`: opens the run of changes the named or the
    /// selected row is in, in every panel of the room, or closes it.
    pub(super) fn toggle_run(&mut self, action: &actions::ToggleFold, cx: &mut Context<'_, Self>) {
        match self.find_fold(action, cx) {
            Ok((account, room, turned)) => {
                self.changes.open.insert((account, room), turned.open);
                if !turned.opened {
                    self.selection_to_runs(account, room, cx);
                }
                self.rows_shown_changed(account, cx);
                self.status = None;
            }
            Err(why) => self.status = Some(why.into()),
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The room `action` is for, and its open runs once it is done.
    pub(super) fn find_fold(
        &self,
        action: &actions::ToggleFold,
        cx: &App,
    ) -> Result<(usize, RoomKey, kyubi_core::changes::Toggled), &'static str> {
        const NONE: &str = "Refused: that is no line of several changes";
        let found = self.message_row(action.panel, action.row)?;
        let at = found.at;
        if at.shows != Shows::Room {
            return Err(NONE);
        }
        let modules = super::row_actions::modules_or_none(cx);
        let setting = self.unsupported_in(at.account, at.room, cx);
        let rows: Vec<RunRow> = self
            .rows_standing(at.account, at.room, (&modules, setting), cx)
            .into_iter()
            .map(|(row, _)| row)
            .collect();
        toggled(&rows, self.open_runs(at.account, at.room), found.row.0)
            .map(|turned| (at.account, at.room, turned))
            .ok_or(NONE)
    }

    /// The run `action` is for, if it names no block and its row is the line
    /// of a closed run, which stands for the changes in it.
    pub(super) fn run_to_open(
        &self,
        action: &ToggleDetails,
        cx: &App,
    ) -> Option<actions::ToggleFold> {
        if action.details.is_some() {
            return None;
        }
        let found = self.message_row(action.panel, action.row).ok()?;
        if found.at.shows != Shows::Room {
            return None;
        }
        let closed = matches!(
            self.change_place(found.at.account, found.at.room, found.row, cx),
            Some(Place::Closed { .. })
        );
        closed.then_some(actions::ToggleFold {
            panel: Some(found.at.panel),
            row: Some(found.row.0),
        })
    }

    /// Where the change `key` of (`account`, `room`) stands among those around
    /// it in the room's timeline, if it is drawn as one.
    pub(super) fn change_place(
        &self,
        account: usize,
        room: RoomKey,
        key: RowKey,
        cx: &App,
    ) -> Option<Place> {
        let rows = self.accounts.get(account)?.timelines.get(&room)?;
        let at = rows.iter().position(|row| row.key == key)?;
        self.stood_now(account, room, cx).get(at)?.change
    }

    /// What a change's snapshot says is open or closed: its run, on a run's
    /// line, and what changed, on its own.
    pub(super) fn change_snap(&self, p: u64, row: &TimelineRow, place: Place) -> Vec<&'static str> {
        let own = if self.change_open(p, row.key, place) {
            "open"
        } else {
            "closed"
        };
        // A deleted message has nothing to open.
        let own = (!is_deletion(row)).then_some(own);
        match place {
            Place::Absent | Place::Within { .. } => Vec::new(),
            Place::Closed { .. } => vec!["closed"],
            Place::Opened { .. } => std::iter::once("open").chain(own).collect(),
            Place::Apart | Place::Below { .. } => own.into_iter().collect(),
        }
    }

    /// Whether the run from place `at` to place `last` of `rows` holds deleted
    /// messages alone.
    fn all_deleted(rows: &eyeball_im::Vector<TimelineRow>, at: usize, last: usize) -> bool {
        let mut run = rows.iter().take(last + 1).skip(at);
        run.all(|row| match &row.content {
            RowContent::Change(change) => change.is_deleted_message(),
            _ => true,
        })
    }

    /// Whether a change of a panel is open, for its snapshot: a closed run's
    /// line is closed.
    pub(super) fn change_open(&self, p: u64, row: RowKey, place: Place) -> bool {
        !matches!(place, Place::Closed { .. }) && self.details_open(p, row, DIFFERENCE)
    }

    /// Draws the change at place `ix` of `rows`, which stands at `place`
    /// among those around it.
    pub(super) fn render_change(
        &self,
        frame: ChangeFrame<'_>,
        rows: &eyeball_im::Vector<TimelineRow>,
        ix: usize,
        place: Place,
    ) -> AnyElement {
        let empty = || div().into_any_element();
        let Some(row) = rows.get(ix) else {
            return empty();
        };
        let RowContent::Change(change) = &row.content else {
            return empty();
        };
        let t = &self.tokens;
        let ChangeFrame {
            view,
            id,
            role,
            panel: p,
            place: (account, room),
            at,
            selected,
            shown,
            readers,
            select,
            workspace,
        } = frame;
        let said = self.lines_of((p, account), rows, ix, place);
        let Some(line) = said.main() else {
            return empty();
        };
        let key = row.key.0;
        let marked = selected && shown;
        let open = self.change_open(p, row.key, place);
        let deleted = change.is_deleted_message();
        let what = match place {
            Place::Closed { changes, last } if Self::all_deleted(rows, ix, last) => {
                format!("{changes} deleted messages")
            }
            Place::Closed { changes, .. } => format!("{changes} changes of the room"),
            _ if deleted => "deleted message".to_owned(),
            _ => "change of the room".to_owned(),
        };
        let label = labels::row_head(&line.label, row.time, &what);
        let time = row.time.and_then(labels::clock);
        let group = SharedString::from(format!("{id}-{key}-pointed"));
        let spot = NameSpot {
            view,
            p,
            key: row.key,
            place: (account, room),
            came: link_tips::came(row),
            group: &group,
            chosen: marked,
            workspace: &workspace,
            next: Cell::new(0),
        };
        let mut lines: Vec<AnyElement> = Vec::new();
        if let Some(run) = &said.run {
            let opened = matches!(place, Place::Opened { .. });
            lines.push(self.fold_line(&spot, run, opened));
        }
        if let Some(own) = &said.own {
            lines.push(if deleted {
                self.draw_names(&spot, own, false).into_any_element()
            } else {
                self.draw_line(&spot, own, open)
            });
        }
        if open && !deleted {
            lines.push(self.render_difference(&spot, row, change, &said));
        }
        let mixed = match place {
            Place::Closed { last, .. } | Place::Opened { last, .. } => {
                !Self::all_deleted(rows, ix, last)
            }
            _ => false,
        };
        let lock = |row| row_notes::placed(self.row_notes(p, Reader::Eye, row, false)).lock;
        let lock = match place {
            // A closed run stands for all in it: for the worst of them. What
            // else lies between them has no line.
            Place::Closed { last, .. } => {
                let run = rows.iter().take(last + 1).skip(ix);
                let run = run.filter(|row| matches!(row.content, RowContent::Change(_)));
                let mut all = run.filter_map(lock);
                all.clone().find(Note::is_broken).or_else(|| all.next())
            }
            _ => lock(row),
        };
        let lock = lock.map(|note| note.element((view, p, key), LINE, self));
        let mark = icon(
            if mixed {
                Icon::RowsCompact
            } else {
                icon_of(change)
            },
            13.,
        )
        .flex_none()
        .text_color(t.text_muted);
        div()
            .id(SharedString::from(format!("{id}-{key}")))
            .role(role)
            .aria_label(label)
            .keys_on(selected)
            .when_some(at, |d, (at, of)| {
                d.aria_position_in_set(at + 1).aria_size_of_set(of)
            })
            .selectable(format!("kyubi.panel.{view}.{p}.row.{key}"), Some(p), select)
            .when(view == "timeline", |d| {
                d.menu_of(Subject::Row { panel: p, row: key })
            })
            .relative()
            .w_full()
            .pl(scaled(frame_from(view)))
            .pr(scaled(FRAME_APART))
            .child(
                div()
                    .id(SharedString::from(format!("{id}-{key}-frame")))
                    .debug_selector(|| format!("{id}-{key}-frame"))
                    .group(group)
                    .relative()
                    .w_full()
                    // What it shows starts and ends where a message's does,
                    // whose card has an edge (B1773).
                    .when(shape::message_cards().is_some(), |d| {
                        d.border(OUTLINE).border_color(gpui::transparent_black())
                    })
                    .pl(scaled(frame_pad()))
                    // Free for a shield, so that the times stand in one
                    // column with those of messages.
                    .pr(scaled(frame_pad() + LOCK_APART))
                    .py(spaced(2.))
                    .flex()
                    .flex_row()
                    .items_start()
                    .gap(scaled(AVATAR_GAP))
                    .rounded(RADIUS_CONTROL)
                    .when(marked, |d| d.bg(t.selection))
                    .when(!marked, |d| d.hover(|d| d.bg(t.hover)))
                    .when(marked, |d| {
                        d.child(account_edge(t.link, 2., RoundEdge::CONTROL, || {
                            format!("{id}-{key}-edge")
                        }))
                    })
                    .child(
                        div()
                            .flex_none()
                            .w(scaled(self.sender_margin.width()))
                            .h(scaled(LINE))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(mark),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .text_size(scaled(SMALL))
                            .line_height(scaled(LINE))
                            .text_color(t.text_muted)
                            .debug_selector(|| format!("row-{p}-{key}-words"))
                            .children(lines),
                    )
                    .children(readers.as_ref().map(|readers| {
                        let sending = Vec::new();
                        let place = (account, room);
                        self.readers_column(view, (p, key), place, Some(readers), sending, LINE)
                    }))
                    .children(time.map(|time| {
                        div()
                            .flex_none()
                            .font_family(fonts::code())
                            .text_size(scaled(10.5))
                            .line_height(scaled(LINE))
                            .text_color(t.text_muted)
                            .child(time)
                            .debug_selector(|| format!("row-{p}-{key}-time"))
                    }))
                    // In the column that a message has for it (D1409).
                    .children(lock.map(|lock| {
                        div()
                            .absolute()
                            .top(spaced(2.))
                            .right(scaled(frame_pad()))
                            .child(lock)
                    })),
            )
            .into_any_element()
    }

    /// The line of a run, which opens and closes it.
    fn fold_line(&self, spot: &NameSpot<'_>, line: &Said, open: bool) -> AnyElement {
        let (view, p, key) = (spot.view, spot.p, spot.key.0);
        let label = if open {
            "Close these changes to one line"
        } else {
            "Show each of these changes"
        };
        let turn = move |window: &mut Window, cx: &mut App| {
            window.dispatch_action(
                Box::new(actions::ToggleFold {
                    panel: Some(p),
                    row: Some(key),
                }),
                cx,
            );
        };
        self.turning(spot, line, (open, true))
            .id(SharedString::from(format!("fold-{p}-{key}")))
            .role(Role::Button)
            .aria_label(label)
            .aria_expanded(open)
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                turn(window, cx);
            })
            .pressable(
                format!("kyubi.panel.{view}.{p}.row.{key}.fold"),
                move |_, window, cx| {
                    if text_select::selecting(window, cx) {
                        return;
                    }
                    cx.stop_propagation();
                    turn(window, cx);
                },
            )
            .into_any_element()
    }

    /// The body of the deleted message `row` that stands by itself, where the
    /// message had its text: in panel `p` whose view is named `view`, and
    /// whose rows' element IDs begin with `id`.
    pub(super) fn render_deleted(
        &self,
        (view, id, p): (&'static str, String, u64),
        place: (usize, RoomKey),
        (row, chosen): (&TimelineRow, bool),
        line: &Said,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        // The group of the row's frame (`Workspace::row_frame`).
        let group = SharedString::from(format!("{id}-{}-pointed", row.key.0));
        let spot = NameSpot {
            view,
            p,
            key: row.key,
            place,
            came: link_tips::came(row),
            group: &group,
            chosen,
            workspace: &cx.weak_entity(),
            next: Cell::new(0),
        };
        let muted = self.tokens.text_muted;
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(scaled(6.))
            .min_w_0()
            .text_color(muted)
            .child(
                div()
                    .flex_none()
                    .h(scaled(TEXT * BODY_LINE))
                    .flex()
                    .items_center()
                    .child(icon(Icon::Trash, 13.).text_color(muted)),
            )
            .child(self.draw_names(&spot, line, false))
            .into_any_element()
    }

    /// The line of one change, which opens and closes its difference.
    fn draw_line(&self, spot: &NameSpot<'_>, line: &Said, open: bool) -> AnyElement {
        let (view, p, key) = (spot.view, spot.p, spot.key.0);
        let turn = turns(p, key, None);
        let press = turns(p, key, None);
        self.turning(spot, line, (open, false))
            .id(SharedString::from(format!("change-{p}-{key}")))
            .role(Role::Button)
            .aria_label(if open {
                "Hide what changed"
            } else {
                "Show what changed"
            })
            .aria_expanded(open)
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                turn(window, cx);
            })
            .pressable(
                format!("kyubi.panel.{view}.{p}.row.{key}.change"),
                move |_, window, cx| {
                    if text_select::selecting(window, cx) {
                        return;
                    }
                    cx.stop_propagation();
                    press(window, cx);
                },
            )
            .into_any_element()
    }

    /// `line` with a chevron after it: always there on a line that is open
    /// or a run's, and on the line at hand on every other.
    fn turning(&self, spot: &NameSpot<'_>, line: &Said, (open, run): (bool, bool)) -> Div {
        let which = if open {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let chevron = div()
            .flex_none()
            .h(scaled(LINE))
            .flex()
            .items_center()
            .when(!(open || run || spot.chosen), |d| {
                d.invisible()
                    .group_hover(spot.group.clone(), Styled::visible)
            })
            .child(icon(which, 12.).text_color(self.tokens.text_muted));
        div()
            .flex()
            .flex_row()
            .items_start()
            .gap(scaled(4.))
            .min_w_0()
            .cursor_pointer()
            .child(
                div()
                    .min_w_0()
                    // A folded run is a summary: opened, it says the rest.
                    .when(run && !open, |d| d.line_clamp(2).text_ellipsis())
                    .child(self.draw_names(spot, line, false)),
            )
            .child(chevron)
    }

    /// What differs between `change` and what was before it.
    fn render_difference(
        &self,
        spot: &NameSpot<'_>,
        row: &TimelineRow,
        change: &Change,
        said: &Lines,
    ) -> AnyElement {
        let t = &self.tokens;
        let (view, p, key) = (spot.view, spot.p, spot.key.0);
        let note = |text: &'static str| div().child(text).into_any_element();
        let mut out: Vec<AnyElement> = Vec::new();
        if change.what == What::Locked {
            out.push(note("It is encrypted, and can\u{2019}t be read here."));
        } else if let Some(difference) = self.changes.difference(row) {
            let lines = &said.differs;
            // Of an encrypted one, what was before may have come and not be
            // readable.
            let encrypted = row.source.as_ref().is_some_and(|source| source.encrypted);
            if !difference.said {
                out.push(note(if encrypted {
                    "What was there before is not known here. This is what it is now:"
                } else {
                    "The homeserver sent nothing from before this. This is what it is now:"
                }));
            }
            if lines.is_empty() {
                out.push(note(if difference.said {
                    "Nothing is different from before."
                } else {
                    "It holds nothing."
                }));
            }
            let all = lines.len() <= LINES + 1 || self.details_open(p, row.key, ALL_LINES);
            let count = lines.len();
            let shown = if all { count } else { LINES };
            for (at, line) in lines.iter().take(shown).enumerate() {
                out.push(self.differing(spot, at, line, difference.said));
            }
            if count > LINES + 1 {
                let label = if all {
                    "Show fewer".to_owned()
                } else {
                    format!("Show all {count}")
                };
                let press = turns(p, key, Some(ALL_LINES));
                out.push(
                    div()
                        .id(SharedString::from(format!("change-{p}-{key}-all")))
                        .role(Role::Button)
                        .aria_label(label.clone())
                        .text_color(t.link)
                        .cursor_pointer()
                        .child(label)
                        .pressable(
                            format!("kyubi.panel.{view}.{p}.row.{key}.all"),
                            move |_, window, cx| {
                                cx.stop_propagation();
                                press(window, cx);
                            },
                        )
                        .into_any_element(),
                );
            }
        } else {
            out.push(note("What it said is not here any more."));
        }
        div()
            .id(SharedString::from(format!("change-{p}-{key}-difference")))
            .role(Role::List)
            .aria_label("What changed")
            .debug_selector(|| format!("change-{p}-{key}-difference"))
            .my(spaced(2.))
            .pl(scaled(8.))
            .border_l_2()
            .border_color(t.border)
            .flex()
            .flex_col()
            .min_w_0()
            .children(out)
            .into_any_element()
    }

    /// One line of a difference: what it is of, the old value struck
    /// through and the new one, or the one there is, with a sign that says
    /// whether it came or went.
    fn differing(
        &self,
        spot: &NameSpot<'_>,
        at: usize,
        line: &change_words::Differs,
        said: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let (p, key) = (spot.p, spot.key.0);
        let value = |value: &Said| {
            div()
                .min_w_0()
                .font_family(fonts::code())
                .text_size(scaled(11.))
                // Its own colour says whether it came or went.
                .child(self.draw_names(spot, value, true))
        };
        // First, for the order of the line's names.
        let of_what = self.draw_names(spot, &line.of, false);
        let of = &line.of.label;
        let label = match (&line.before, &line.after) {
            (Some(before), Some(after)) => {
                format!("{of}: {}, before: {}", after.label, before.label)
            }
            (None, Some(after)) if said => format!("{of}: added {}", after.label),
            (None, Some(after)) => format!("{of}: {}", after.label),
            (Some(before), None) => format!("{of}: removed {}", before.label),
            (None, None) => of.clone(),
        };
        let sign = |sign: &'static str, colour| {
            div()
                .flex_none()
                .font_family(fonts::code())
                .text_color(colour)
                .child(sign)
        };
        let mut values: Vec<Div> = Vec::new();
        match (&line.before, &line.after) {
            (Some(before), Some(after)) => {
                values.push(value(before).line_through().text_color(t.danger));
                values.push(sign("\u{2192}", t.text_muted));
                values.push(value(after).text_color(t.success));
            }
            (None, Some(after)) if said => {
                values.push(sign("+", t.success));
                values.push(value(after).text_color(t.success));
            }
            (None, Some(after)) => values.push(value(after).text_color(t.text)),
            (Some(before), None) => {
                values.push(sign("\u{2212}", t.danger));
                values.push(value(before).line_through().text_color(t.danger));
            }
            (None, None) => {}
        }
        div()
            .id(SharedString::from(format!("change-{p}-{key}-line-{at}")))
            .role(Role::ListItem)
            .aria_label(label)
            .debug_selector(|| format!("change-{p}-{key}-line-{at}"))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_start()
            .gap_x(scaled(6.))
            .min_w_0()
            .child(div().min_w_0().text_color(t.text).child(of_what))
            .children(values)
            .into_any_element()
    }
}

/// A line's height, in design pixels.
const LINE: f32 = 18.;

/// Opens or closes a change's difference, or, with `details`, all of its
/// lines.
fn turns(p: u64, key: u64, details: Option<usize>) -> impl Fn(&mut Window, &mut App) + 'static {
    move |window, cx| {
        window.dispatch_action(
            Box::new(ToggleDetails {
                panel: Some(p),
                row: Some(key),
                details,
            }),
            cx,
        );
    }
}

/// The icon beside a change's line.
fn icon_of(change: &Change) -> Icon {
    match &*change.event_type {
        MEMBER | "m.room.third_party_invite" => Icon::Members,
        "m.room.power_levels" | "m.room.server_acl" => Icon::Shield,
        "m.room.pinned_events" => Icon::Pin,
        "m.room.encryption" => Icon::Lock,
        "m.room.name" | "m.room.topic" | "m.room.avatar" => Icon::Pencil,
        "m.room.history_visibility" => Icon::Eye,
        "m.room.create" => Icon::Info,
        DELETION => Icon::Trash,
        _ => Icon::Settings,
    }
}
