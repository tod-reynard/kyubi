// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the lines of a room's changes name, people, pinned messages, rooms and
//! spaces, as the panels draw and open it (D1406 to D1408,
//! [ui-and-keyboard.md, Changes of the room](../../../../docs/ui-and-keyboard.md#changes-of-the-room)).
//!
//! The words, and where the names stand in them, are `change_words.rs`'s. This
//! file says what the panel's account calls a room, puts the identity colours
//! on the names when the core says so (`kyubi_core::event_lines::coloured`),
//! and opens what is pressed as the core says (`opens`). A name is a link of
//! its row: the keys, hints and `kyubi-ctl` reach it by its place among them,
//! as they do a link of a message (`rich_rows.rs`).
//!
//! Nothing here asks a server, but for a press on a room the account is not
//! in, which opens its preview (D730).

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use eyeball_im::Vector;
use gpui::prelude::*;
use gpui::{App, Context, Div, HighlightStyle, SharedString, WeakEntity, Window, div};
use kyubi_core::changes::Place;
use kyubi_core::event_lines::{Colours, Named as Kind, Opens, Standing, coloured, opens};
use kyubi_matrix::account::changes::What;
use kyubi_matrix::account::links::LinkCame;
use kyubi_matrix::account::room_preview::{PreviewOf, RoomAbout};
use kyubi_matrix::account::rows::{Membership, RoomKey, RowContent, RowKey, TimelineRow};
use kyubi_settings::groups::ChangeNames;

use super::change_words::{self, Called, Differs, Named, Said};
use super::focused_row::{PanelRow, Shows};
use super::identity::Element;
use super::link_opener::Agreed;
use super::link_tips::{self, LinkAt};
use super::people::plain_name;
use super::rich_rows::actions::OpenLink;
use super::rich_rows::{POOLED_LINK, TipOf, Tipped, rich_targets, text_clicks, tips_over};
use super::{Workspace, id_draw, text_select};

/// The rooms that an account is not in and whose names a preview told.
pub(super) type Learnt = HashMap<(usize, RoomKey), Called>;

/// How many of them are kept.
const KEPT: usize = 256;

/// The lines of one row of changes, in the order they are drawn: its run's, its
/// own, and those of its difference while that is open.
#[derive(Default)]
pub(super) struct Lines {
    /// The line of the run it stands for or is the first of.
    pub(super) run: Option<Said>,
    /// Its own line.
    pub(super) own: Option<Said>,
    /// What differs.
    pub(super) differs: Vec<Differs>,
}

impl Lines {
    /// The line that stands for the row: its own, or its run's.
    pub(super) fn main(&self) -> Option<&Said> {
        self.own.as_ref().or(self.run.as_ref())
    }

    /// What the lines name, each at its place among the row's links.
    fn named(&self) -> impl Iterator<Item = (&Said, &Named)> {
        let differs = self.differs.iter().flat_map(|line| {
            let values = line.before.iter().chain(&line.after);
            std::iter::once(&line.of).chain(values)
        });
        let all = self.run.iter().chain(&self.own).chain(differs);
        all.flat_map(|said| said.named().iter().map(move |named| (said, named)))
    }
}

/// Something that a line of a row names, as its link.
pub(super) struct LineLink {
    /// Its place among the row's links.
    pub(super) place: usize,
    pub(super) named: Named,
    /// The words that name it.
    pub(super) words: String,
}

/// Where a line with names is drawn.
pub(super) struct NameSpot<'a> {
    /// The panel's view, as accessibility IDs name it.
    pub(super) view: &'static str,
    /// The panel and the row.
    pub(super) p: u64,
    pub(super) key: RowKey,
    /// The account and the room.
    pub(super) place: (usize, RoomKey),
    /// How the event came, for what its links name.
    pub(super) came: LinkCame,
    /// The hover group that the pointer is in while it is on the line.
    pub(super) group: &'a SharedString,
    /// Whether the selection rests on the row and is shown.
    pub(super) chosen: bool,
    pub(super) workspace: &'a WeakEntity<Workspace>,
    /// The place of the next name among the row's links.
    pub(super) next: Cell<usize>,
    /// What a press on a name does, by the panel, the row and the name's
    /// place.
    pub(super) press: fn(u64, RowKey, usize) -> Box<dyn gpui::Action>,
}

/// What a press on a name in a row of a timeline does.
pub(super) fn press_link(panel: u64, row: RowKey, link: usize) -> Box<dyn gpui::Action> {
    Box::new(OpenLink {
        panel: Some(panel),
        row: Some(row.0),
        link,
        ask: false,
    })
}

impl Workspace {
    /// What `account` calls `room`, as far as it knows it: by its rooms and
    /// those it was put out of, by a preview it was shown, or by a room that
    /// has just left its list. It asks nobody.
    pub(super) fn called(&self, account: usize, room: RoomKey) -> Option<Called> {
        let model = self.accounts.get(account)?;
        let listed = model.rooms.iter().find(|entry| entry.room == room);
        // One without a name has words in its place, which are no name.
        let out = model.out.iter().filter(|out| out.named);
        let out = out.map(|out| &out.room).find(|entry| entry.room == room);
        let called = |name: &str, space| {
            let name = plain_name(name);
            (!name.is_empty()).then_some(Called { name, space })
        };
        listed
            .or(out)
            .and_then(|entry| called(&entry.name, Some(entry.space)))
            .or_else(|| self.changes.learnt.get(&(account, room)).cloned())
            .or_else(|| {
                let mut gone = model.gone.iter();
                let (_, name, _) = gone.find(|(gone, ..)| *gone == room)?;
                called(name, None)
            })
    }

    /// Keeps what the preview of `room` said that it is called.
    pub(super) fn learn_room(&mut self, account: usize, room: RoomKey, about: &RoomAbout) {
        let Some(name) = about.name.as_deref().map(plain_name) else {
            return;
        };
        let learnt = &mut self.changes.learnt;
        if name.is_empty() {
            learnt.remove(&(account, room));
            return;
        }
        if learnt.len() >= KEPT && !learnt.contains_key(&(account, room)) {
            learnt.clear();
        }
        let space = Some(about.space);
        learnt.insert((account, room), Called { name, space });
    }

    /// The lines of the change at place `at` of `rows`, which stands at `place`
    /// among those around it, in panel `p` of `account`.
    pub(super) fn lines_of(
        &self,
        (p, account): (u64, usize),
        rows: &Vector<TimelineRow>,
        at: usize,
        place: Place,
    ) -> Lines {
        let Some((row, RowContent::Change(change))) = rows.get(at).map(|row| (row, &row.content))
        else {
            return Lines::default();
        };
        let called = |room| self.called(account, room);
        let run = |last: usize| {
            let rows = rows.iter().take(last + 1).skip(at);
            let changes = rows.filter_map(|row| match &row.content {
                RowContent::Change(change) => Some((row, &**change)),
                _ => None,
            });
            change_words::run_line(changes, &called)
        };
        let (run, own) = match place {
            Place::Absent | Place::Within { .. } => (None, None),
            Place::Closed { last, .. } => (Some(run(last)), None),
            Place::Opened { last, .. } => (
                Some(run(last)),
                Some(change_words::line_in_run(row, change, &called)),
            ),
            Place::Below { .. } => (None, Some(change_words::line_in_run(row, change, &called))),
            Place::Apart => (None, Some(change_words::line(row, change, &called))),
        };
        let open = own.is_some()
            && self.change_open(p, row.key, place)
            && !change.is_deleted_message()
            && change.what != What::Locked;
        let differs = open
            .then(|| self.changes.difference(row))
            .flatten()
            .map(|difference| change_words::differs(change, &difference, &called));
        Lines {
            run,
            own,
            differs: differs.unwrap_or_default(),
        }
    }

    /// What the line of the row at `found` names, where a change is drawn
    /// there: each once, by the first of its places.
    pub(super) fn named_at(&self, found: PanelRow, cx: &App) -> Option<Vec<LineLink>> {
        let mut all = self.links_at(found, cx)?;
        let mut seen = HashSet::new();
        all.retain(|link| seen.insert(Arc::clone(&link.named.href)));
        Some(all)
    }

    /// The links of the row at `found`, in order, where a change is drawn
    /// there.
    fn links_at(&self, found: PanelRow, cx: &App) -> Option<Vec<LineLink>> {
        let rows = self.rows_of(found.at)?;
        if !matches!(rows.get(found.place)?.content, RowContent::Change(_)) {
            return None;
        }
        let (account, room) = (found.at.account, found.at.room);
        let place = match found.at.shows {
            Shows::Room => self.change_place(account, room, found.row, cx)?,
            Shows::Thread(_) | Shows::Event(_) => Place::Apart,
        };
        let lines = self.lines_of((found.at.panel, account), rows, found.place, place);
        let links = lines
            .named()
            .enumerate()
            .map(|(place, (said, named))| LineLink {
                place,
                named: named.clone(),
                words: said.words(named).to_owned(),
            });
        Some(links.collect())
    }

    /// The name that `action` is for, and its row, where that is a line of
    /// changes; `None` for any other row.
    pub(super) fn find_named(
        &self,
        action: &OpenLink,
        cx: &App,
    ) -> Option<Result<(PanelRow, Named), &'static str>> {
        let found = self.message_row(action.panel, action.row).ok()?;
        let mut links = self.links_at(found, cx)?;
        // It would act for this account on what only another could read (D46).
        if self.row_at(found).is_some_and(|row| row.pool.is_some()) {
            return Some(Err(POOLED_LINK));
        }
        Some(if action.link < links.len() {
            Ok((found, links.swap_remove(action.link).named))
        } else {
            Err("Refused: the line names nothing there")
        })
    }

    /// Opens what a line of changes names, as the core says (EL-6 to EL-9).
    pub(super) fn open_named(
        &mut self,
        found: PanelRow,
        named: &Named,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = (found.at.panel, Some(found.row));
        self.open_named_from(at, found.at.account, named, window, cx);
    }

    /// [`Self::open_named`] for a line of panel `panel`, which is that of row
    /// `row` where it is in a timeline.
    pub(super) fn open_named_from(
        &mut self,
        (panel, row): (u64, Option<RowKey>),
        account: usize,
        named: &Named,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let href = named.href.to_string();
        let room = named.room.as_ref().map(|room| room.room);
        let standing = room.map_or(Standing::Outside, |room| self.standing(account, room));
        match (opens(named.kind, standing), room) {
            (Opens::Person, _) => self.show_linked_person(panel, account, href, window, cx),
            (Opens::Info, Some(room)) => self.show_room_info(account, room, window, cx),
            (Opens::Page, Some(room)) => self.show_room(account, room, window, cx),
            (Opens::Preview, Some(room)) => {
                self.preview_named(account, room, PreviewOf::Link(href), window, cx);
            }
            (Opens::Message | Opens::Info | Opens::Page | Opens::Preview, _) => {
                self.send_link_from((panel, row), account, href, Agreed::No, window, cx);
            }
        }
    }

    /// How `account` stands to `room`.
    pub(super) fn standing(&self, account: usize, room: RoomKey) -> Standing {
        match self.membership_of(account, room) {
            Some(Membership::Joined) => Standing::Joined,
            Some(Membership::Invited) => Standing::Invited,
            Some(Membership::Knocked) => Standing::Knocked,
            Some(Membership::Left | Membership::Banned) | None => Standing::Outside,
        }
    }

    /// Whether the names of a line have their colours while the pointer is on
    /// it or not, and the selection is or not (EL-1).
    fn names_coloured(&self, pointed: bool, chosen: bool) -> bool {
        let setting = match self.identity_colours.change_names {
            ChangeNames::Always => Colours::Always,
            ChangeNames::AtHand => Colours::AtHand,
            ChangeNames::Never => Colours::Never,
        };
        coloured(setting, pointed, chosen)
    }

    /// Draws `said` at `spot`: its names take a press, and have their colours
    /// when the core says so. With `plain` they never do, as in a value whose
    /// colour says that it came or went.
    pub(super) fn draw_names(&self, spot: &NameSpot<'_>, said: &Said, plain: bool) -> Div {
        let drawn = said.drawn();
        let places = said.places(&drawn);
        let first = spot.next.get();
        spot.next.set(first + places.len());
        let colours: Vec<(Range<usize>, HighlightStyle)> = said
            .named()
            .iter()
            .zip(&places)
            .filter_map(|(named, at)| {
                let colour = match named.seed {
                    Some(seed) => self.identity(Element::ChangeNames, seed)?,
                    None => self.tokens.link,
                };
                Some((at.clone(), colour.into()))
            })
            .collect();
        let paints = |on: bool| if on && !plain { &*colours } else { &[] };
        let rests = self.names_coloured(false, spot.chosen);
        let turns =
            !plain && !colours.is_empty() && rests != self.names_coloured(true, spot.chosen);
        let text = id_draw::styled(drawn.clone(), paints(rests));
        if places.is_empty() {
            return div().min_w_0().child(text);
        }
        let layout = text.layout().clone();
        let id = format!("{}-{}-{first}", spot.p, spot.key.0);
        let (p, key) = (spot.p, spot.key.0);
        let (press, row) = (spot.press, spot.key);
        let open = move |link: usize| press(p, row, link);
        let base = format!("kyubi.panel.{}.{p}.row.{key}.link", spot.view);
        let pressed = places.iter().enumerate().map(|(at, range)| {
            let link = first + at;
            (format!("{base}.{link}"), range.clone(), open(link))
        });
        let targets = rich_targets(layout.clone(), drawn.text.clone(), pressed.collect());
        let tips = said.named().iter().zip(&places);
        let tips = tips.map(|(named, at)| self.name_tip(spot, said.words(named), named, at));
        let tips = tips_over(
            format!("name-{id}"),
            layout.clone(),
            drawn.text.clone().into(),
            tips.collect(),
        );
        let clicks = text_clicks(
            SharedString::from(format!("names-{id}")),
            layout,
            places,
            move |at, window, cx| {
                // The end of a drag that selected text presses nothing.
                if text_select::selecting(window, cx) {
                    return;
                }
                // The press is the name's, and not the line's too.
                cx.stop_propagation();
                window.dispatch_action(open(first + at), cx);
            },
        );
        // The same text twice where the pointer changes its colours: GPUI
        // styles no part of a text by where the pointer is.
        let over = turns.then(|| {
            div()
                .absolute()
                .inset_0()
                .invisible()
                .group_hover(spot.group.clone(), Styled::visible)
                .child(
                    div()
                        .debug_selector(|| format!("names-{id}-coloured"))
                        .child(id_draw::styled(drawn, paints(true))),
                )
        });
        let rests = rests && !plain && !colours.is_empty();
        div()
            .relative()
            .min_w_0()
            .child(
                div()
                    .when(turns, |d| {
                        d.group_hover(spot.group.clone(), Styled::invisible)
                    })
                    .when(rests, |d| {
                        d.debug_selector(|| format!("names-{id}-coloured"))
                    })
                    .child(text),
            )
            .children(over)
            .child(clicks)
            .child(targets)
            .child(tips)
    }

    /// The tooltip of a name at `at` of its line: a person or a message as a
    /// link to them has it (D713), and a room or a space by its name and its
    /// ID.
    fn name_tip(
        &self,
        spot: &NameSpot<'_>,
        words: &str,
        named: &Named,
        at: &Range<usize>,
    ) -> Tipped {
        let underline = self.tokens.text_muted;
        let Some(room) = &named.room else {
            let link = LinkAt {
                account: spot.place.0,
                room: spot.place.1,
                came: spot.came,
                href: SharedString::from(named.href.to_string()),
            };
            return link_tips::tipped(
                spot.workspace.clone(),
                link,
                words.to_owned().into(),
                at.clone(),
            )
            .underlined(underline);
        };
        let what = if named.kind == Kind::Space {
            "Space"
        } else {
            "Room"
        };
        let head = match self.called(spot.place.0, room.room) {
            Some(called) => format!("{what} {}", called.name),
            None if self.standing(spot.place.0, room.room) == Standing::Outside => {
                format!("{what} that this account is not in")
            }
            None => format!("{what} without a name"),
        };
        let text = format!("{head}\n{}", room.id);
        let id = head.len() + 1..text.len();
        let tip: TipOf = Box::new(self.drawn_tip(id_draw::tip_text(&text, &[id])));
        Tipped::new(at.clone(), tip).underlined(underline)
    }
}
