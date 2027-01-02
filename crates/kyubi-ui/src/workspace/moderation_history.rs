// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! "History" in the Manage view: what moderators did in the room or the
//! space ([D1267](../../../../docs/architecture.md#decision-records)).
//!
//! It is a second page of the view, which takes the place of the lines while
//! it is open. The account reads it from the homeserver a step at a time
//! (`kyubi_matrix::account::moderation_log`), and it goes with the page:
//! nothing of it is kept. It changes nothing: from an entry the user gets to
//! the event in the timeline and to the person, where what was done can be
//! undone.

use std::cell::Cell;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, InteractiveElement, IntoElement as _, ParentElement as _, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::moderation_log::{Choice, Group};
use kyubi_core::navigator::Step;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::links::LinkCame;
use kyubi_matrix::account::moderation::{Failure, ModerationCommand, Stopper};
use kyubi_matrix::account::moderation_log::{Did, Done, Log};
use kyubi_matrix::account::person::PersonIn;
use kyubi_matrix::account::rows::{RoomKey, RowKey};

use super::change_lines::NameSpot;
use super::change_words::{self, Said};
use super::link_opener::Agreed;
use super::manage::{MANAGE_VIEW, PanelState};
use super::person::Whom;
use super::tasks::job::unlisted;
use super::{PanelKind, Workspace, labels, whole_time};
use crate::a11y::{self, Pressable as _};
use crate::assets::Icon;
use crate::scroll::scrolled;
use crate::snapshot::ManageHistorySnap;
use crate::theme::{OUTLINE, OnPage as _, RADIUS_CONTROL, fonts, scaled, spaced};

/// The page's actions (D25). `manage::SelectNext`, `SelectPrev`, `Select` and
/// `Refresh` act on it too while it is open.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    gpui::actions!(
        manage,
        [
            /// Show what moderators did in the room, or go back to what the
            /// room is set to.
            ToggleHistory,
            /// Show the next kind of what moderators did.
            NextKind,
            /// Show the previous kind of what moderators did.
            PrevKind,
            /// Read further back what moderators did.
            LoadOlder,
        ]
    );

    /// Go to an entry's event in the room's timeline.
    #[derive(
        Clone, PartialEq, Eq, Debug, Default, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = manage)]
    pub struct GoToEntry {
        /// The entry's place, from 0; the selected one when absent.
        #[serde(default)]
        pub entry: Option<usize>,
    }

    /// Show one kind of what moderators did, by its place: 0 is everything,
    /// 1 what was done to people, 2 deleted messages, 3 changes of the room.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = manage)]
    pub struct ChooseKind {
        /// The kind's place.
        pub kind: usize,
    }

    /// Open what an entry names, such as a person: what a click on the name
    /// does.
    #[derive(
        Clone, PartialEq, Eq, Debug, serde::Deserialize, schemars::JsonSchema, gpui::Action,
    )]
    #[action(namespace = manage)]
    pub struct OpenNamed {
        /// The panel's number.
        pub panel: u64,
        /// The entry's place, from 0.
        pub entry: usize,
        /// The name's place in its line, from 0.
        pub name: usize,
    }
}

/// The kinds to choose from, in order, and what each is called on its button
/// and in a snapshot.
const KINDS: [(Choice, &str, &str); 4] = [
    (Choice::Everything, "Everything", "everything"),
    (Choice::Only(Group::People), "People", "people"),
    (Choice::Only(Group::Messages), "Messages", "messages"),
    (Choice::Only(Group::Room), "Room", "room"),
];

const NO_HISTORY: &str = "Refused: open the history in a room's Manage view first";

/// What can be done with a history now.
pub(super) struct Offers {
    /// It can be opened or closed.
    pub(super) toggle: bool,
    /// It can be read further back.
    pub(super) older: bool,
    /// The selected entry's event can be gone to.
    pub(super) entry: bool,
}

/// The page of one Manage view.
pub(super) struct HistoryPage {
    log: Box<Log>,
    /// The step under way: its run, and what stops it.
    reading: Option<(u64, Stopper)>,
    /// Why the first step found nothing.
    failed: Option<Failure>,
    selected: usize,
    scroll: ScrollHandle,
}

impl HistoryPage {
    fn of(room: RoomKey, choice: Choice) -> Self {
        Self {
            log: Box::new(Log::of(room, choice)),
            reading: None,
            failed: None,
            selected: 0,
            scroll: ScrollHandle::new(),
        }
    }

    fn kind(&self) -> usize {
        let kinds = KINDS.iter();
        let mut places = kinds.enumerate();
        let of = places.find(|(_, (choice, ..))| *choice == self.log.choice());
        of.map_or(0, |(at, _)| at)
    }

    /// Whether there is more to read, and nothing is being read.
    const fn goes_on(&self) -> bool {
        self.reading.is_none() && self.log.has_more()
    }

    /// Stops reading what nobody waits for any more.
    pub(super) fn stop(&self) {
        if let Some((_, stopper)) = &self.reading {
            stopper.stop();
        }
    }

    pub(super) fn snap(&self) -> ManageHistorySnap {
        ManageHistorySnap {
            kind: KINDS.get(self.kind()).map_or("", |(.., name)| name),
            entries: self
                .log
                .entries()
                .map(|(done, events)| match &done.did {
                    Did::Change(change) => change.event_type.to_string(),
                    Did::Deleted { .. } => format!("deleted {events}"),
                })
                .collect(),
            selected: self.selected,
            reading: self.reading.is_some(),
            more: self.log.has_more(),
            failed: self.failed.or(self.log.broke()).is_some(),
        }
    }

    /// How far back was read, for the foot of the list.
    fn told(&self) -> String {
        let none = self.log.entries().len() == 0;
        if self.reading.is_some() {
            return "Reading\u{2026}".to_owned();
        }
        if let Some(failure) = self.failed {
            return format!("The history could not be read: {failure}.");
        }
        let back = self.log.oldest().and_then(labels::moment);
        let said = match (self.log.has_more(), back) {
            (true, Some(back)) if none => format!("Nothing found back to {back}."),
            (true, Some(back)) => format!("Read back to {back}."),
            (true, None) => "Nothing found so far.".to_owned(),
            (false, _) if none => "Nothing found.".to_owned(),
            (false, _) => "This is all that your homeserver shows.".to_owned(),
        };
        match self.log.broke() {
            Some(failure) => format!("{said} Then the reading stopped: {failure}."),
            None => said,
        }
    }
}

impl PanelState {
    /// Goes back from the history to the lines.
    pub(super) fn close_history(&mut self) {
        if let Some(history) = self.history.take() {
            history.stop();
        }
    }
}

impl super::manage::ManageUi {
    /// The history that panel `panel` shows.
    pub(super) fn history(&self, panel: u64) -> Option<&HistoryPage> {
        self.panel(panel)?.history.as_ref()
    }
}

/// What the line of an entry says, which stands for `events` events.
fn words(done: &Done, events: usize, rooms: change_words::Rooms<'_>) -> Said {
    match &done.did {
        Did::Change(change) => change_words::line_by(Some(&done.by), change, rooms),
        Did::Deleted { of, reason } => {
            change_words::deletions(&done.by, of.as_ref(), events, reason.as_deref())
        }
    }
}

/// What a press on name `name` of entry `entry` does.
fn press_name(panel: u64, entry: RowKey, name: usize) -> Box<dyn gpui::Action> {
    Box::new(actions::OpenNamed {
        panel,
        entry: usize::try_from(entry.0).unwrap_or(usize::MAX),
        name,
    })
}

impl Workspace {
    /// The focused Manage view's history.
    fn history_in_focus(&self) -> Option<(u64, &HistoryPage)> {
        let (panel, ..) = self.managed()?;
        Some((panel, self.manage.history(panel)?))
    }

    /// What can be done with a history in the focused panel.
    pub(super) fn history_offers(&self) -> Offers {
        let open = self.history_in_focus().map(|(_, history)| history);
        let entry = open.and_then(|history| history.log.entry(history.selected));
        Offers {
            toggle: self
                .managed()
                .and_then(|(panel, ..)| self.manage.panel(panel))
                .is_some_and(|state| !state.is_busy()),
            older: open.is_some_and(HistoryPage::goes_on),
            entry: entry.is_some_and(|(done, _)| done.href.is_some()),
        }
    }

    /// `manage::ToggleHistory`.
    fn toggle_history(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((panel, _, room)) = self.managed() else {
            self.refuse("Refused: go to a room's Manage view first", cx);
            return;
        };
        let Some(state) = self.manage.panel_mut(panel) else {
            return;
        };
        if state.history.is_some() {
            state.close_history();
        } else if let Some(why) = state.holds_up() {
            self.refuse(why, cx);
            return;
        } else {
            // A field that had the keys is not drawn any more.
            state.numbering = None;
            state.history = Some(HistoryPage::of(room, Choice::Everything));
            self.read_history(panel, cx);
        }
        self.status = None;
        self.data_revision += 1;
        self.sync_focus(window, cx);
        cx.notify();
    }

    /// Shows kind `kind` in the focused history, read afresh.
    fn choose_kind(&mut self, kind: usize, cx: &mut Context<'_, Self>) {
        let Some((panel, now)) = self.history_in_focus().map(|(p, h)| (p, h.kind())) else {
            self.refuse(NO_HISTORY, cx);
            return;
        };
        let Some((choice, ..)) = KINDS.get(kind) else {
            self.refuse("Refused: there is no such kind", cx);
            return;
        };
        if kind != now {
            self.restart_history(panel, *choice, cx);
        }
    }

    fn step_kind(&mut self, forward: bool, cx: &mut Context<'_, Self>) {
        let Some((_, history)) = self.history_in_focus() else {
            self.refuse(NO_HISTORY, cx);
            return;
        };
        let now = history.kind();
        let to = if forward {
            (now + 1).min(KINDS.len() - 1)
        } else {
            now.saturating_sub(1)
        };
        self.choose_kind(to, cx);
    }

    /// Reads panel `panel`'s history from the newest event again.
    fn restart_history(&mut self, panel: u64, choice: Choice, cx: &mut Context<'_, Self>) {
        let Some(state) = self.manage.panel_mut(panel) else {
            return;
        };
        let room = state.at().1;
        state.close_history();
        state.history = Some(HistoryPage::of(room, choice));
        self.read_history(panel, cx);
    }

    /// `manage::Refresh` while the history is open: whether it is.
    pub(super) fn refresh_history(&mut self, cx: &mut Context<'_, Self>) -> bool {
        let open = self.history_in_focus();
        let Some((panel, choice)) = open.map(|(panel, history)| (panel, history.log.choice()))
        else {
            return false;
        };
        self.restart_history(panel, choice, cx);
        true
    }

    /// `manage::LoadOlder`.
    fn load_older_history(&mut self, cx: &mut Context<'_, Self>) {
        match self.history_in_focus() {
            None => self.refuse(NO_HISTORY, cx),
            Some((_, history)) if history.reading.is_some() => {
                self.refuse("Refused: the history is being read", cx);
            }
            Some((_, history)) if !history.goes_on() => {
                self.refuse("Refused: your homeserver shows nothing older", cx);
            }
            Some((panel, _)) => self.read_history(panel, cx),
        }
    }

    /// Has the account read one step further back for panel `panel`.
    fn read_history(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        let Some(state) = self.manage.panel(panel) else {
            return;
        };
        let account = state.at().0;
        let Some(log) = state.history.as_ref().map(|history| history.log.clone()) else {
            return;
        };
        let (done, answer) = tokio::sync::oneshot::channel();
        let (stopper, stop) = unlisted();
        let command = ModerationCommand::ReadHistory { log, stop, done };
        let sent = self
            .accounts
            .get(account)
            .filter(|model| !model.removed)
            .is_some_and(|model| model.handle.command(Command::Moderation(command)).is_ok());
        let run = sent.then(|| self.manage.begin_run());
        if let Some(history) = self.history_of(panel) {
            history.failed = (!sent).then_some(Failure::Stopped);
            history.reading = run.map(|run| (run, stopper));
        }
        self.data_revision += 1;
        cx.notify();
        let Some(run) = run else {
            return;
        };
        cx.spawn(async move |this, cx| {
            let read = answer.await.unwrap_or(Err(Failure::Stopped));
            let _updated = this.update(cx, |this, cx| {
                this.manage.end_run();
                this.history_read(run, read);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    fn history_of(&mut self, panel: u64) -> Option<&mut HistoryPage> {
        self.manage.panel_mut(panel)?.history.as_mut()
    }

    /// What run `run` read, unless nobody waits for it any more.
    fn history_read(&mut self, run: u64, read: Result<Box<Log>, Failure>) {
        let mut open = self
            .manage
            .panels_mut()
            .filter_map(|(_, state)| state.history.as_mut());
        let waits =
            |history: &&mut HistoryPage| history.reading.as_ref().is_some_and(|(of, _)| *of == run);
        let Some(history) = open.find(waits) else {
            return;
        };
        history.reading = None;
        match read {
            Ok(log) => history.log = log,
            Err(failure) => history.failed = Some(failure),
        }
    }

    /// Selects the next or the previous entry of the focused history: whether
    /// one is open.
    pub(super) fn step_deed(&mut self, step: Step, cx: &mut Context<'_, Self>) -> bool {
        let Some((_, history)) = self.history_in_focus() else {
            return false;
        };
        let to = super::move_in(Some(history.selected), history.log.entries().len(), step);
        if let Some(to) = to {
            self.select_deed(to, cx);
        }
        true
    }

    /// Selects entry `entry` of the focused history: whether one is open.
    pub(super) fn select_deed(&mut self, entry: usize, cx: &mut Context<'_, Self>) -> bool {
        let panel = self.history_in_focus().map(|(panel, _)| panel);
        let Some(history) = panel.and_then(|panel| self.history_of(panel)) else {
            return false;
        };
        if history.log.entry(entry).is_none() {
            self.refuse("Refused: the history has no such entry", cx);
            return true;
        }
        history.selected = entry;
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// Whom the selected entry of panel `panel`'s history is about: whom it was
    /// done to, or who did it where that is nobody.
    pub(super) fn person_in_history(&self, panel: u64) -> Option<Whom> {
        let (account, room) = self.manage.panel(panel)?.at();
        let history = self.manage.history(panel)?;
        let (done, _) = history.log.entry(history.selected)?;
        let user = done.whom().unwrap_or(&done.by).user;
        Some((account, PersonIn { room, user }))
    }

    /// `manage::GoToEntry`.
    fn go_to_entry(
        &mut self,
        entry: Option<usize>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(entry) = entry {
            self.select_deed(entry, cx);
        }
        let Some((panel, history)) = self.history_in_focus() else {
            self.refuse(NO_HISTORY, cx);
            return;
        };
        let entry = history.log.entry(history.selected);
        let Some((done, _)) = entry else {
            self.refuse("Refused: no entry is selected", cx);
            return;
        };
        let Some(href) = done.href.as_deref().map(ToOwned::to_owned) else {
            self.refuse("Refused: nothing leads to this event", cx);
            return;
        };
        let Some((account, _)) = self.manage.panel(panel).map(PanelState::at) else {
            return;
        };
        self.send_link_from((panel, None), account, href, Agreed::No, window, cx);
    }

    /// `manage::OpenNamed`.
    fn open_named_in_history(
        &mut self,
        action: &actions::OpenNamed,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let found = self.manage.panel(action.panel).and_then(|state| {
            let account = state.at().0;
            let (done, events) = state.history.as_ref()?.log.entry(action.entry)?;
            let said = words(done, events, &|room| self.called(account, room));
            Some((account, said.named().get(action.name)?.clone()))
        });
        match found {
            Some((account, named)) => {
                self.open_named_from((action.panel, None), account, &named, window, cx);
            }
            None => self.refuse("Refused: the entry names nothing there", cx),
        }
    }

    /// The page, under the view's head.
    pub(super) fn render_history(
        &self,
        p: u64,
        history: &HistoryPage,
        (account, room): (usize, RoomKey),
        cx: &mut Context<'_, Self>,
    ) -> Vec<AnyElement> {
        let base = format!("kyubi.panel.{MANAGE_VIEW}.{p}.history");
        let t = &self.tokens;
        let entries = history.log.entries().enumerate();
        let mut children: Vec<AnyElement> = entries
            .map(|(at, (done, events))| {
                self.render_entry(
                    p,
                    &base,
                    history.selected == at,
                    (account, room),
                    at,
                    (done, events),
                    cx,
                )
            })
            .collect();
        let selected = (!children.is_empty()).then_some(history.selected);
        let told = history.told();
        let warns = history.failed.or(history.log.broke()).is_some() && history.reading.is_none();
        let more = history.goes_on().then(|| {
            let label = if warns { "Try again" } else { "Load more" };
            let load = Box::new(actions::LoadOlder);
            self.text_button(p, format!("{base}.more"), label, false, load)
        });
        children.push(
            div()
                .on_page(self.page_width)
                .px(scaled(8.))
                .py(spaced(10.))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(10.))
                .child(
                    div()
                        .id(SharedString::from(format!("manage-{p}-history-told")))
                        .role(Role::Status)
                        .aria_label(told.clone())
                        .accessibility_id(format!("{base}.told"))
                        .min_w_0()
                        .text_color(if warns { t.warning } else { t.text_muted })
                        .child(told),
                )
                .children(more)
                .into_any_element(),
        );
        let area = div()
            .id(SharedString::from(format!("manage-{p}-entries")))
            .role(Role::List)
            .aria_label("What moderators did, the newest first")
            .accessibility_id(format!("{base}.list"))
            .flex()
            .flex_col()
            .px(scaled(6.))
            .pt(spaced(4.))
            .pb(spaced(16.))
            .text_size(scaled(12.5))
            .children(children);
        vec![
            self.render_kinds(p, &base, history, (account, room)),
            scrolled(
                format!("manage-{p}-history-scroll"),
                div().flex_grow(1.).min_h_0(),
                area,
            )
            .track(&history.scroll)
            .follow(selected)
            .into_any_element(),
        ]
    }

    /// The way back to the lines, and what to show.
    fn render_kinds(
        &self,
        p: u64,
        base: &str,
        history: &HistoryPage,
        (account, room): (usize, RoomKey),
    ) -> AnyElement {
        let t = &self.tokens;
        let now = history.kind();
        let space = self
            .admin_of(account, room)
            .is_some_and(|admin| admin.space);
        let kinds = KINDS.iter().enumerate().map(|(at, (_, name, _))| {
            let id = format!("{base}.kind.{at}");
            let name = if space && *name == "Room" {
                "Space"
            } else {
                name
            };
            let chosen = at == now;
            div()
                .id(SharedString::from(id.clone()))
                .role(Role::RadioButton)
                .aria_label(name)
                .aria_toggled(chosen.into())
                .aria_position_in_set(at + 1)
                .aria_size_of_set(KINDS.len())
                .pressable(
                    id,
                    a11y::click_handler(Some(p), Box::new(actions::ChooseKind { kind: at })),
                )
                .cursor_pointer()
                .px(scaled(8.))
                .py(spaced(3.))
                .rounded(RADIUS_CONTROL)
                .text_color(if chosen { t.text } else { t.text_muted })
                .when(chosen, |d| d.bg(t.selection))
                .when(!chosen, |d| d.hover(|d| d.bg(t.hover)))
                .child(name)
        });
        div()
            .flex_none()
            .px(scaled(10.))
            .py(spaced(5.))
            .border_b(OUTLINE)
            .border_color(t.divider)
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .text_size(scaled(12.5))
            .child(self.icon_button(
                format!("{base}.back"),
                Icon::Back,
                "Back to what it is set to",
                false,
                Some(p),
                Box::new(actions::ToggleHistory),
            ))
            .child(
                div()
                    .id(SharedString::from(format!("manage-{p}-history-kinds")))
                    .role(Role::RadioGroup)
                    .aria_label("What to show")
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap(scaled(2.))
                    .children(kinds),
            )
            .into_any_element()
    }

    /// One entry: what was done, when, and the way to it.
    #[expect(clippy::too_many_arguments, reason = "all of them name the one entry")]
    fn render_entry(
        &self,
        p: u64,
        base: &str,
        selected: bool,
        (account, room): (usize, RoomKey),
        at: usize,
        (done, events): (&Done, usize),
        cx: &mut Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let said = words(done, events, &|room| self.called(account, room));
        let when = labels::moment(done.time);
        let label = match &when {
            Some(when) => format!("{}, {when}", said.label),
            None => said.label.clone(),
        };
        let group = SharedString::from(format!("manage-{p}-entry-{at}-pointed"));
        let workspace = cx.weak_entity();
        let spot = NameSpot {
            view: MANAGE_VIEW,
            p,
            key: RowKey(u64::try_from(at).unwrap_or(u64::MAX)),
            place: (account, room),
            came: LinkCame {
                encrypted: false,
                pooled: false,
            },
            group: &group,
            chosen: selected,
            workspace: &workspace,
            next: Cell::new(0),
            press: press_name,
        };
        let id = format!("{base}.entry.{at}");
        let go = done.href.as_ref().map(|_| {
            let show = Box::new(actions::GoToEntry { entry: Some(at) });
            div()
                .when(!selected, |d| {
                    d.invisible().group_hover(group.clone(), |d| d.visible())
                })
                .child(self.icon_button(
                    format!("{id}.go"),
                    Icon::Forward,
                    "Show in the timeline",
                    false,
                    Some(p),
                    show,
                ))
        });
        let time = when.map(|when| {
            let drawn = div()
                .flex_none()
                .font_family(fonts::code())
                .text_size(scaled(10.5))
                .text_color(t.text_muted)
                .child(when);
            whole_time::timed(drawn, format!("{id}-when"), "Done", Some(done.time))
        });
        div()
            .id(SharedString::from(format!("manage-{p}-entry-{at}")))
            .group(group.clone())
            .role(Role::ListItem)
            .aria_label(label)
            .keys_on(selected)
            .selectable(
                id,
                Some(p),
                Box::new(super::manage::actions::Select { line: at }),
            )
            .on_page(self.page_width)
            .min_h(scaled(30.))
            .px(scaled(8.))
            .py(spaced(2.))
            .rounded(RADIUS_CONTROL)
            .when(selected, |d| d.bg(t.hover))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .child(self.draw_names(&spot, &said, false).flex_1().min_w_0())
            .children(time)
            .child(div().flex_none().size(scaled(26.)).children(go))
            .into_any_element()
    }

    /// Whether panel `panel` shows a history.
    pub(super) fn shows_history(&self, panel: kyubi_core::layout::PanelId) -> bool {
        matches!(self.panel_kind(panel), PanelKind::Manage(..))
            && self.manage.history(panel.raw()).is_some()
    }
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(
        cx.listener(|this, _: &actions::ToggleHistory, w, cx| this.toggle_history(w, cx)),
    )
    .on_action(cx.listener(|this, _: &actions::NextKind, _, cx| this.step_kind(true, cx)))
    .on_action(cx.listener(|this, _: &actions::PrevKind, _, cx| this.step_kind(false, cx)))
    .on_action(cx.listener(|this, a: &actions::ChooseKind, _, cx| this.choose_kind(a.kind, cx)))
    .on_action(cx.listener(|this, _: &actions::LoadOlder, _, cx| this.load_older_history(cx)))
    .on_action(cx.listener(|this, a: &actions::GoToEntry, w, cx| this.go_to_entry(a.entry, w, cx)))
    .on_action(cx.listener(|this, a: &actions::OpenNamed, w, cx| {
        this.open_named_in_history(a, w, cx);
    }))
}
