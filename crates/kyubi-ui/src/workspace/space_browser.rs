// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The space browser
//! ([features-and-mscs.md, Spaces](../../../../docs/features-and-mscs.md#spaces);
//! [ui-and-keyboard.md, Views](../../../../docs/ui-and-keyboard.md#views)):
//! a navigation panel of context (account, space) that lists the space's
//! children from its hierarchy, page by page, and opens, joins or browses
//! into them through the panel's own account. The view is hosted here and
//! offered only where `kyubi-core` resolves the `spaces` module active for
//! the account (`kyubi-feature-spaces`). The actions are the module's
//! (`spaces::*`): their handlers, installed here on browsers and the
//! navigator only, hand a `HostRequest` to the view host, which passes it
//! to [`Workspace::space_request`] for the panel the handler ran on.
//!
//! Which account may load a page is `kyubi_core::space::hierarchy_permit`
//! (SH-1 to SH-4): this file asks it with the panel's context as the
//! layout holds it and the account whose actor holds the browser, and
//! sends the permit to the actor of the account it names, which takes it
//! by value. "Browse as" asks `kyubi_core::space::browse_as` for the next
//! context, replaces the panel through the layout's `replace_context`, and
//! from then on pages through the chosen account alone. Other accounts are
//! never asked for the hierarchy (D11).
//!
//! Each page is one space's direct children, as the SDK's `SpaceRoomList`
//! pages them (`max_depth` 1). Opening a subspace opens a browser of its
//! own, for (account, subspace), with its own permit. Expanding one
//! (`spaces::Expand`) shows its children in place, under it: the browser
//! keeps an [`Expansion`] for it, with the chain of children from the
//! panel's space down to it that pages listed, each with the account whose
//! page listed it, and asks `kyubi_core::space::descendant_permit` (SH-5,
//! SH-6) before each of its pages. The subspace pages under a number of its
//! own on the panel's account's actor, which checks the permit against it
//! as it does a browser's. "Browse as" and closing the panel drop every
//! expansion.
//!
//! What the browser does with the rows it shows is the core's too (SH-9 to
//! SH-13): this file converts its lists and rows to plain data and asks
//! `may_ask_page` before it asks for a page, `list_holding` for the list a
//! join goes through, `collapse_target` and `dropped_with` for what
//! `spaces::Collapse` drops, and `expand_answer` for what `spaces::Expand`
//! does on a row (`space_edit.rs` asks `may_remove`).

use eyeball_im::Vector;
use gpui::{
    AnyElement, App, Context, Div, Entity, IntoElement, KeyContext, ParentElement, Role,
    SharedString, Stateful, Styled, Toggled, Window, div, prelude::*,
};
use gpui_base::input::InputState;
use kyubi_core::knocking::{WayIn, way_in};
use kyubi_core::layout::{AcctRef, PanelAccounts, PanelFacts, PanelId, PanelRole};
use kyubi_core::membership::JoinRule as CoreRule;
use kyubi_core::navigator::{Entry, Step, kept_row};
use kyubi_core::room_list::Membership as CoreMembership;
use kyubi_core::space::{
    BrowserContext, ChildLink, CollapseTarget, ExpandAnswer, Expanded, HeldBy, JoinAnswer,
    ListPaging, OpenAnswer, SelectedChild, ShownRow, browse_as, collapse_target, descendant_permit,
    dropped_with, expand_answer, hierarchy_permit, join_answer, list_holding, may_ask_page,
    open_answer, select_asks_page,
};
use kyubi_feature_api::actions::ActionEntry;
use kyubi_feature_api::host::{HostError, HostRequest};
use kyubi_matrix::account::actor::{Command, Tab};
use kyubi_matrix::account::knocking::Place;
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::spaces::{
    ChildPreview, HierarchyError, HierarchyUpdate, JoinRule, LeaveRoom, Membership, Paging,
    SpaceChild, SpaceRef, SpaceTarget, join_reply, space_reply,
};
use kyubi_matrix::reason::Reason;

use super::key_tip::key_cap;
use super::knocking::{From, Wish};
use super::questions::Answer;
use super::reason_field::{chars, reason_field, typed};
use super::space_edit::{EditKind, EditUi};
use super::space_rows::{BrowserRow, dotted, members_text, standing};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::timeline_view::click_all;
use super::typed_in::Stand;
use super::{PanelKind, Workspace, move_in};
use crate::a11y::Pressable as _;
use crate::accounts::{Reader, Text};
use crate::features::ModulesGlobal;
use crate::scroll::scrolled;
use crate::snapshot::{LeaveRoomSnap, ModelSnap, SpaceEntrySnap, SpaceLeaveSnap, SpacePreviewSnap};
use crate::theme::{RADIUS_CONTROL, scaled, spaced};
use crate::views::ViewKind;

/// What the box says that writes the room's `m.space.parent` (D81).
const HOME_SPACE: &str = "Also make this space the room's home space";

/// The ID of the module whose resolution enables the view.
pub(super) const MODULE: &str = "spaces";

/// A child's join rule as the core names it; `None` where the homeserver
/// gave none that is known.
pub(super) const fn core_rule(rule: JoinRule) -> Option<CoreRule> {
    match rule {
        JoinRule::Public => Some(CoreRule::Public),
        JoinRule::Invite => Some(CoreRule::Invite),
        JoinRule::Knock => Some(CoreRule::Knock),
        JoinRule::Restricted => Some(CoreRule::Restricted),
        JoinRule::KnockRestricted => Some(CoreRule::KnockRestricted),
        JoinRule::Private => Some(CoreRule::Private),
        JoinRule::Other => None,
    }
}

/// A child's membership as the core names it (SH-15): the variant of the
/// same name, and none for a room the account's client does not hold.
pub(super) const fn core_membership(membership: Membership) -> Option<CoreMembership> {
    match membership {
        Membership::Joined => Some(CoreMembership::Joined),
        Membership::Invited => Some(CoreMembership::Invited),
        Membership::Knocked => Some(CoreMembership::Knocked),
        Membership::Left => Some(CoreMembership::Left),
        Membership::Banned => Some(CoreMembership::Banned),
        Membership::None => None,
    }
}

/// How the browser's account gets into `child`, before anything is tried.
pub(super) fn way_of(child: &SpaceChild) -> WayIn {
    way_in(
        core_rule(child.join_rule),
        core_membership(child.membership),
        false,
    )
}

/// The browser's absolute selects (D25): what selecting a row or a room of
/// the leave question through the accessibility tree does. The spaces
/// module's actions carry no arguments (`HostRequest`), so these are the
/// host's; `j` and `k` (`spaces::SelectNext` and `SelectPrev`) reach the
/// same selection from the keyboard.
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// Select a row of the focused space browser by its interned (account,
    /// room) key and, for a row shown in place under an expanded subspace,
    /// the number that expansion pages under: the `<k>` and `<n>` of its
    /// `.entry.<k>` or `.entry.<k>.<n>` ID.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = space_browser)]
    pub struct Select {
        /// The row's interned (account, room) key.
        pub entry: u64,
        /// The expansion the row is shown in; none for a child of the
        /// browser's own space.
        #[serde(default)]
        pub list: Option<u64>,
    }

    /// Select a room of the focused space browser's leave question by its
    /// interned (account, room) key, as in its `.leave.<k>` ID. It selects
    /// and does not choose: `spaces::ToggleLeaveRoom` (`x`) chooses the
    /// selected room. UIA's Toggle on the room's check box reaches the same
    /// accessibility Click as Select does (`accesskit_windows` 0.34
    /// `Toggle` calls `click`), so through the OS tree it selects too.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = space_browser)]
    pub struct SelectLeaveRoom {
        /// The room's interned (account, room) key.
        pub room: u64,
    }
}

/// One space browser's state, by its context key. The browser's number on
/// the account's actor is that key.
pub(super) struct BrowserUi {
    /// The account whose actor holds the browser, by its index in
    /// `Workspace::accounts`.
    pub(super) account: usize,
    /// The space, as this window interns it for `kyubi_core::space`: kept
    /// when the panel browses as another account.
    pub(super) space: u64,
    /// The space's key in the account's interner, once known.
    pub(super) room: Option<RoomKey>,
    /// The space's handle, once the actor opened the browser.
    pub(super) handle: Option<SpaceRef>,
    /// The space's name, from its first page.
    pub(super) name: String,
    /// The children, in the space's order.
    pub(super) rows: Vector<SpaceChild>,
    /// How many more rooms the space names, of which nothing is known yet.
    pub(super) waiting: usize,
    /// Where paging stands.
    pub(super) paging: Paging,
    /// The selected child's place.
    pub(super) selection: usize,
    /// A child the browser asks to join, waiting for the user.
    pub(super) confirm: Option<RoomKey>,
    /// A child's summary, while the browser shows it.
    pub(super) preview: Option<PreviewUi>,
    /// The leave question, while it waits for the user.
    pub(super) leave: Option<LeaveUi>,
    /// An edit of the space's children, while it waits for the user
    /// (`space_edit.rs`).
    pub(super) edit: Option<EditUi>,
    /// The subspaces shown in place, in the order they were expanded.
    pub(super) expanded: Vec<Expansion>,
}

impl BrowserUi {
    /// A browser that has loaded nothing yet.
    fn new(account: usize, space: u64, room: Option<RoomKey>, handle: Option<SpaceRef>) -> Self {
        Self {
            account,
            space,
            room,
            handle,
            name: String::new(),
            rows: Vector::new(),
            waiting: 0,
            paging: Paging::Idle { end: false },
            selection: 0,
            confirm: None,
            preview: None,
            leave: None,
            edit: None,
            expanded: Vec::new(),
        }
    }
}

/// What is kept of a space browser that closed, for a panel that comes back
/// (`history.rs`).
pub(super) struct ClosedBrowser {
    /// The account whose actor held it, by its index.
    account: usize,
    /// The space, as this window interns it.
    space: u64,
    /// The space's key in the account's interner, if it was known.
    room: Option<RoomKey>,
    /// How to open it again.
    target: SpaceTarget,
}

/// A subspace a browser shows in place, under the row that lists it
/// (`spaces::Expand`).
pub(super) struct Expansion {
    /// The number the panel's account's actor pages it under.
    pub(super) browser: u64,
    /// The expansion whose page listed it, by its number; `None` for the
    /// browser's own space.
    pub(super) parent: Option<u64>,
    /// Its key in the account's interner, as its parent's row names it.
    pub(super) room: RoomKey,
    /// The subspace, as this window interns it for `kyubi_core::space`.
    pub(super) space: u64,
    /// The account whose actor pages it, by its index.
    pub(super) account: usize,
    /// What the core reads: from the panel's space down to this subspace,
    /// each child a page listed, with the account whose page it was.
    pub(super) chain: Vec<ChildLink>,
    /// Its children, in its own order.
    pub(super) rows: Vector<SpaceChild>,
    /// How many more rooms it names, of which nothing is known yet.
    pub(super) waiting: usize,
    /// Where its paging stands.
    pub(super) paging: Paging,
}

/// One row a browser shows: which list holds it, how deep it stands, and
/// the child.
#[derive(Clone, Copy)]
pub(super) struct Shown<'a> {
    /// The expansion whose page listed it, by its number; `None` for a
    /// child of the browser's own space.
    pub(super) list: Option<u64>,
    /// 0 for a child of the browser's own space, one more for each
    /// subspace above it.
    pub(super) depth: usize,
    /// The child.
    pub(super) child: &'a SpaceChild,
}

/// The chain to a subspace interned as `space`, which a page of the space
/// interned as `parent`, loaded through account `lister` (by its index),
/// listed; `above` is the chain to `parent`, empty for the browser's own
/// space. It records what happened and decides nothing: the core reads it
/// (SH-5).
fn chain_below(
    parent: u64,
    above: &[ChildLink],
    lister: usize,
    space: u64,
) -> Option<Vec<ChildLink>> {
    let listed_by = AcctRef::new(u32::try_from(lister.checked_add(1)?).ok()?);
    let mut chain = above.to_vec();
    chain.push(ChildLink {
        parent,
        child: space,
        listed_by,
    });
    Some(chain)
}

/// A shown row as the core places a selection by it.
fn entry(row: &Shown<'_>) -> Entry {
    Entry {
        room: row.child.room.0,
        under: row.list,
    }
}

/// What the browser says below its rows: whether a list is loading, its own or
/// one shown in place, and how many more rooms are to come.
fn paging_text(paging: Paging, waiting: usize, unfolding: bool) -> String {
    let more = match waiting {
        1 => "1 more room".to_owned(),
        n => format!("{n} more rooms"),
    };
    match (paging, waiting) {
        (Paging::Failed, 0) => "Loading failed.".to_owned(),
        (Paging::Failed, _) => format!("Loading failed. {more} could not be read."),
        (Paging::Loading, 1..) => format!("Loading {more}…"),
        (Paging::Loading, 0) => "Asking the homeserver…".to_owned(),
        (Paging::Idle { .. }, 1..) => more,
        (Paging::Idle { .. }, 0) if unfolding => "Loading…".to_owned(),
        (Paging::Idle { .. }, 0) => String::new(),
    }
}

/// Where a list's paging stands, as the core names it: the variant of the
/// same name.
fn list_paging(paging: Paging) -> ListPaging {
    match paging {
        Paging::Idle { end } => ListPaging::Idle { end },
        Paging::Loading => ListPaging::Loading,
        Paging::Failed => ListPaging::Failed,
    }
}

/// A child's summary in a browser (`spaces::Preview`).
pub(super) struct PreviewUi {
    /// The child.
    room: RoomKey,
    /// The summary, once the account's actor answered.
    state: PreviewState,
}

/// Where a summary stands.
enum PreviewState {
    /// Asked for.
    Loading,
    /// Shown.
    Shown(ChildPreview),
    /// The server gave none.
    Failed,
}

/// The leave question (`spaces::Leave`): the space and the rooms under it
/// that the account has joined, each chosen to leave with it or not.
#[derive(Default)]
pub(super) struct LeaveUi {
    /// The rooms, in the SDK's order, once the actor listed them.
    rooms: Vec<LeaveRoom>,
    /// Whether each is chosen. The space itself always is.
    chosen: Vec<bool>,
    /// The selected room's place.
    cursor: usize,
    /// Whether the actor has not listed them yet.
    loading: bool,
    /// The field for a reason and the panel it is drawn in: a field can
    /// stand in one panel only, and a space may be browsed in two.
    reason: Option<(PanelId, Entity<InputState>)>,
}

impl LeaveUi {
    /// The question for `rooms`: only the space chosen, the first room
    /// selected.
    pub(super) fn listing(rooms: Vec<LeaveRoom>) -> Self {
        let chosen = rooms.iter().map(|r| r.is_target).collect();
        Self {
            rooms,
            chosen,
            cursor: 0,
            loading: false,
            reason: None,
        }
    }

    /// Chooses the selected room, or no longer; the space itself stays
    /// chosen. Whether it changed anything.
    fn toggle(&mut self) -> bool {
        let target = self.rooms.get(self.cursor).is_none_or(|r| r.is_target);
        if target {
            return false;
        }
        if let Some(chosen) = self.chosen.get_mut(self.cursor) {
            *chosen = !*chosen;
        }
        true
    }

    /// The rooms to leave with the space: the chosen ones but the space.
    fn to_leave(&self) -> Vec<RoomKey> {
        self.rooms
            .iter()
            .zip(&self.chosen)
            .filter(|(r, chosen)| **chosen && !r.is_target)
            .map(|(r, _)| r.room)
            .collect()
    }
}

/// The button that opens the room's messages (D730).
fn read_first() -> Answer {
    Answer::plain(
        "read",
        "Read messages".to_owned(),
        super::room_preview::actions::Open,
    )
}

impl BrowserUi {
    /// The rows the browser shows, in order: each child of its space, and
    /// under each expanded subspace, that subspace's children.
    pub(super) fn shown(&self) -> Vec<Shown<'_>> {
        let mut out = Vec::new();
        self.walk(None, &self.rows, 0, &mut out);
        out
    }

    fn walk<'a>(
        &'a self,
        list: Option<u64>,
        rows: &'a Vector<SpaceChild>,
        depth: usize,
        out: &mut Vec<Shown<'a>>,
    ) {
        for child in rows {
            out.push(Shown { list, depth, child });
            // An expansion's parent is always an earlier one, so the walk
            // ends.
            if let Some(expansion) = self.expansion_at(list, child.room) {
                self.walk(Some(expansion.browser), &expansion.rows, depth + 1, out);
            }
        }
    }

    /// The expansion of child `room` of list `parent`, if it is expanded.
    fn expansion_at(&self, parent: Option<u64>, room: RoomKey) -> Option<&Expansion> {
        self.expanded
            .iter()
            .find(|e| e.parent == parent && e.room == room)
    }

    /// The selected row.
    pub(super) fn selected(&self) -> Option<Shown<'_>> {
        self.shown().get(self.selection).copied()
    }

    /// Which list holds `room`: the core's `list_holding` (SH-10) over the
    /// rows shown, in their order. The actor finds the child's `via`
    /// servers in that list.
    fn list_of(&self, room: RoomKey) -> HeldBy {
        let rows: Vec<ShownRow> = self
            .shown()
            .iter()
            .map(|s| ShownRow {
                list: s.list,
                room: s.child.room.0,
            })
            .collect();
        list_holding(&rows, room.0)
    }

    /// The expansion of the selected row's subspace, numbered `browser` and
    /// interned as `space`, for the actor of the browser's account: the
    /// chain is its parent's, and one link more, listed by the account
    /// whose page listed the row. Whether the row expands at all is the
    /// core's `expand_answer`, which the caller asks first (SH-13). `None`
    /// without a selection, or when the list that holds the row is gone.
    fn expansion_of_selected(&self, browser: u64, space: u64) -> Option<Expansion> {
        let selected = self.selected()?;
        let chain = match selected.list {
            None => chain_below(self.space, &[], self.account, space)?,
            Some(list) => {
                let parent = self.expanded.iter().find(|e| e.browser == list)?;
                chain_below(parent.space, &parent.chain, parent.account, space)?
            }
        };
        Some(Expansion {
            browser,
            parent: selected.list,
            room: selected.child.room,
            space,
            account: self.account,
            chain,
            rows: Vector::new(),
            waiting: 0,
            paging: Paging::Idle { end: false },
        })
    }

    /// Drops expansion `browser` and every expansion under it, and returns
    /// their numbers, for their actors to close. Which expansions go is
    /// the core's `dropped_with` (SH-11), over the expansions in the order
    /// they were made: each stands after the one that lists its row.
    fn collapse(&mut self, browser: u64) -> Vec<u64> {
        let expanded: Vec<Expanded> = self
            .expanded
            .iter()
            .map(|e| Expanded {
                number: e.browser,
                parent: e.parent,
            })
            .collect();
        let gone = dropped_with(&expanded, browser);
        self.expanded.retain(|e| !gone.contains(&e.browser));
        gone
    }

    /// The selected row, as the core keeps the selection on it: a room under
    /// the subspace whose list holds it.
    fn selected_entry(&self) -> Option<Entry> {
        self.selected().map(|s| entry(&s))
    }

    /// Takes in new rows, by `change`. The selection stays on its room, also
    /// where others come above it (the core's `kept_row`, NV-9), and a
    /// question or a summary about a room that has no row any more goes.
    fn change_rows(&mut self, change: impl FnOnce(&mut Self)) {
        let was = self.selected_entry();
        change(self);
        let (place, listed): (Option<usize>, Vec<RoomKey>) = {
            let shown = self.shown();
            let rows: Vec<Entry> = shown.iter().map(entry).collect();
            (
                was.and_then(|was| kept_row(&rows, was, self.selection)),
                shown.iter().map(|s| s.child.room).collect(),
            )
        };
        if let Some(place) = place {
            self.selection = place;
        }
        self.clamp_selection();
        if self.confirm.is_some_and(|room| !listed.contains(&room)) {
            self.confirm = None;
        }
        if (self.preview.as_ref()).is_some_and(|preview| !listed.contains(&preview.room)) {
            self.preview = None;
        }
    }

    /// Keeps the selection on a row.
    fn clamp_selection(&mut self) {
        let len = self.shown().len();
        if self.selection >= len {
            self.selection = len.saturating_sub(1);
        }
    }

    /// The panel's key context: `confirming` while a join waits,
    /// `previewing` while a summary shows, `leaving` while the leave
    /// question waits, and `editing` while an edit does, with `home` while
    /// it asks about the room's home space.
    pub(super) fn key_context(&self) -> &'static str {
        if self.leave.is_some() {
            "Navigation SpaceBrowser leaving"
        } else if let Some(edit) = &self.edit {
            if edit.home().is_some() {
                "Navigation SpaceBrowser editing home"
            } else {
                "Navigation SpaceBrowser editing"
            }
        } else if self.confirm.is_some() {
            "Navigation SpaceBrowser confirming"
        } else if self.preview.is_some() {
            "Navigation SpaceBrowser previewing"
        } else {
            "Navigation SpaceBrowser"
        }
    }

    /// What stands below the rows. Rooms waited for under a subspace that is
    /// shown in place count too.
    fn footer(&self) -> String {
        let unfolding = self.expanded.iter().any(|e| e.paging == Paging::Loading);
        let under = self.expanded.iter().filter(|e| e.paging == Paging::Loading);
        // What failed to load is the browser's own list, and no other's.
        let under: usize = match self.paging {
            Paging::Failed => 0,
            _ => under.map(|e| e.waiting).sum(),
        };
        let paging = match self.paging {
            Paging::Idle { .. } if under > 0 => Paging::Loading,
            paging => paging,
        };
        paging_text(paging, self.waiting + under, unfolding)
    }

    /// Paging's written-out state, for snapshots and the panel.
    pub(super) fn paging_name(&self) -> &'static str {
        match self.paging {
            Paging::Idle { end: false } => "more",
            Paging::Idle { end: true } => "end",
            Paging::Loading => "loading",
            Paging::Failed => "failed",
        }
    }
}

/// Whether a space browser takes module action `entry`'s handler: every
/// action of the spaces module, whose actions are the browser's own, and
/// another module's whose palette entry is meant for `here`, the
/// browser's key context, as `ActionEntry::meant_for` evaluates its `when`
/// predicate. A predicate that names the navigator or a timeline does
/// not match a browser, so no module of this release but spaces puts an
/// action there.
fn browser_keeps(entry: &ActionEntry, here: &KeyContext) -> bool {
    entry.module.as_str() == MODULE || entry.meant_for(here)
}

/// A summary's snapshot, also what the panel draws.
fn preview_snap(preview: &PreviewUi) -> SpacePreviewSnap {
    let found = match &preview.state {
        PreviewState::Shown(found) => Some(found),
        PreviewState::Loading | PreviewState::Failed => None,
    };
    SpacePreviewSnap {
        room: preview.room.0,
        state: match preview.state {
            PreviewState::Loading => "loading",
            PreviewState::Shown(_) => "shown",
            PreviewState::Failed => "failed",
        },
        name: found.and_then(|f| f.name.clone()),
        topic: found.and_then(|f| f.topic.clone()),
        members: found.map_or(0, |f| f.members),
        join_rule: found.map_or("other", |f| f.join_rule.name()),
        is_space: found.is_some_and(|f| f.is_space),
        world_readable: found.and_then(|f| f.world_readable),
        membership: found.map_or("none", |f| f.membership.name()),
    }
}

impl Workspace {
    /// Puts the module action handlers a space browser or the navigator
    /// takes on a panel's element, for the panel's account and where the
    /// core resolves each module active for the account: on a space
    /// browser, through the browser's account, every one of the spaces
    /// module's and every other module's whose palette entry is meant for
    /// the browser's key context ([`browser_keeps`]); on the navigator,
    /// through the browsed account, the spaces module's meant for it
    /// (`spaces::OpenBrowser`). Elsewhere they have no handler, so the
    /// palette and the which-key overlay leave them out. A browser is no
    /// room's panel, so a module with a room predicate is installed by its
    /// account-level resolution, as on the members view.
    pub(super) fn install_space_actions(
        &self,
        element: Stateful<Div>,
        kind: PanelKind,
        panel: u64,
        cx: &App,
    ) -> Stateful<Div> {
        let (account, context, navigator) = match kind {
            PanelKind::SpaceBrowser(context) => match self.browsers.get(&context) {
                Some(ui) => (ui.account, ui.key_context(), false),
                None => return element,
            },
            PanelKind::View(ViewKind::Navigator) => {
                (self.nav.account, ViewKind::Navigator.key_context(), true)
            }
            _ => return element,
        };
        let (Some(modules), Some(model)) =
            (cx.try_global::<ModulesGlobal>(), self.accounts.get(account))
        else {
            return element;
        };
        let here = KeyContext::parse(context).unwrap_or_default();
        let resolutions = self.features.resolutions(account, None);
        if navigator {
            let spaces: Vec<_> = resolutions
                .iter()
                .filter(|(id, _)| id.as_str() == MODULE)
                .copied()
                .collect();
            return modules.0.install_actions_where(
                element,
                &spaces,
                &model.handle,
                None,
                panel,
                |entry| entry.meant_for(&here),
            );
        }
        modules
            .0
            .install_actions_where(element, resolutions, &model.handle, None, panel, |entry| {
                browser_keeps(entry, &here)
            })
    }

    /// Puts the handlers of the modules active for a room panel's (account,
    /// room) on its element, except the spaces module's: its actions act on
    /// space browsers and the navigator alone, which take them from
    /// [`Self::install_space_actions`].
    pub(super) fn install_room_actions(
        &self,
        element: Stateful<Div>,
        account: usize,
        room: RoomKey,
        panel: u64,
        cx: &App,
    ) -> Stateful<Div> {
        let (Some(modules), Some(model)) =
            (cx.try_global::<ModulesGlobal>(), self.accounts.get(account))
        else {
            return element;
        };
        modules.0.install_actions_where(
            element,
            self.features.resolutions(account, Some(room)),
            &model.handle,
            Some(room),
            panel,
            |entry| entry.module.as_str() != MODULE,
        )
    }

    /// Whether `request` is the spaces module's, which
    /// [`Self::space_request`] carries out.
    pub(super) fn is_space_request(request: HostRequest) -> bool {
        matches!(
            request,
            HostRequest::OpenSpaceBrowser
                | HostRequest::SelectNextSpaceChild
                | HostRequest::SelectPrevSpaceChild
                | HostRequest::OpenSpaceChild
                | HostRequest::LoadMoreSpaceChildren
                | HostRequest::JoinSpaceChild
                | HostRequest::ConfirmJoinSpaceChild
                | HostRequest::CancelJoinSpaceChild
                | HostRequest::BrowseSpaceAsNext
                | HostRequest::BrowseSpaceAsPrev
                | HostRequest::PreviewSpaceChild
                | HostRequest::CloseSpacePreview
                | HostRequest::LeaveSpace
                | HostRequest::ToggleLeaveRoom
                | HostRequest::ConfirmLeaveSpace
                | HostRequest::CancelLeaveSpace
                | HostRequest::AddSpaceChild
                | HostRequest::RemoveSpaceChild
                | HostRequest::NextSpaceEditor
                | HostRequest::ToggleHomeSpace
                | HostRequest::ConfirmSpaceEdit
                | HostRequest::CancelSpaceEdit
                | HostRequest::ExpandSpaceChild
                | HostRequest::CollapseSpaceChild
        )
    }

    /// Carries out a spaces module request for `panel`, the panel its
    /// handler ran on: the navigator for `spaces::OpenBrowser`, a space
    /// browser for the rest. A refusal says why in the status line.
    pub(super) fn space_request(
        &mut self,
        request: HostRequest,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        // A refusal left from an earlier request is not this one's.
        self.status = None;
        let kind = self.panel_kind(panel);
        let context = match kind {
            PanelKind::SpaceBrowser(context) => Some(context),
            PanelKind::View(ViewKind::Navigator) if request == HostRequest::OpenSpaceBrowser => {
                None
            }
            _ => {
                self.refuse("Refused: this panel is not a space browser", cx);
                return Err(HostError::NotHere);
            }
        };
        // While the leave question waits, only its own requests and moves
        // through its rooms are taken.
        let leaving = context
            .and_then(|c| self.browsers.get(&c))
            .is_some_and(|ui| ui.leave.is_some());
        let answers_leave = matches!(
            request,
            HostRequest::SelectNextSpaceChild
                | HostRequest::SelectPrevSpaceChild
                | HostRequest::ToggleLeaveRoom
                | HostRequest::ConfirmLeaveSpace
                | HostRequest::CancelLeaveSpace
        );
        if leaving && !answers_leave {
            self.refuse(
                "Refused: answer the leave question first (y leave, escape cancel)",
                cx,
            );
            return Err(HostError::NotHere);
        }
        match (request, context) {
            (HostRequest::OpenSpaceBrowser, _) => self.open_space_browser(panel, window, cx),
            (
                HostRequest::SelectNextSpaceChild | HostRequest::SelectPrevSpaceChild,
                Some(context),
            ) if leaving => {
                let step = if request == HostRequest::SelectNextSpaceChild {
                    Step::Next
                } else {
                    Step::Prev
                };
                if let Some(leave) = self
                    .browsers
                    .get_mut(&context)
                    .and_then(|ui| ui.leave.as_mut())
                {
                    leave.cursor =
                        move_in(Some(leave.cursor), leave.rooms.len(), step).unwrap_or(0);
                }
                Ok(())
            }
            (HostRequest::SelectNextSpaceChild, Some(context)) => {
                self.browser_select(context, Step::Next, cx);
                Ok(())
            }
            (HostRequest::SelectPrevSpaceChild, Some(context)) => {
                self.browser_select(context, Step::Prev, cx);
                Ok(())
            }
            (HostRequest::OpenSpaceChild, Some(context)) => self.browser_open(context, window, cx),
            (HostRequest::LoadMoreSpaceChildren, Some(context)) => {
                let list = self
                    .browsers
                    .get(&context)
                    .and_then(BrowserUi::selected)
                    .and_then(|s| s.list);
                match list {
                    Some(browser) => self.page_expansion(context, browser, cx),
                    None => self.page(context, cx),
                }
                Ok(())
            }
            (HostRequest::JoinSpaceChild, Some(context)) => self.browser_join(context, window, cx),
            (HostRequest::ConfirmJoinSpaceChild, Some(context)) => {
                self.browser_confirm_join(context, window, cx)
            }
            (HostRequest::CancelJoinSpaceChild, Some(context)) => {
                self.browser_cancel_join(context, cx);
                Ok(())
            }
            (HostRequest::BrowseSpaceAsNext, Some(_)) => {
                self.browser_browse_as(panel, Step::Next, window, cx)
            }
            (HostRequest::BrowseSpaceAsPrev, Some(_)) => {
                self.browser_browse_as(panel, Step::Prev, window, cx)
            }
            (HostRequest::PreviewSpaceChild, Some(context)) => self.browser_preview(context, cx),
            (HostRequest::CloseSpacePreview, Some(context)) => {
                if let Some(ui) = self.browsers.get_mut(&context) {
                    ui.preview = None;
                }
                Ok(())
            }
            (HostRequest::LeaveSpace, Some(context)) => self.browser_leave(context, window, cx),
            (HostRequest::ToggleLeaveRoom, Some(context)) => self.browser_toggle_leave(context, cx),
            (HostRequest::ConfirmLeaveSpace, Some(context)) => {
                // What stands on screen, and nothing typed in a panel that
                // is hidden or gone.
                let reason = self
                    .leaving_space_reason(self.layout.focused_panel())
                    .and_then(|field| typed(field, cx));
                self.keys_from_reason(window, cx);
                self.browser_confirm_leave(context, reason, cx)
            }
            (HostRequest::CancelLeaveSpace, Some(context)) => {
                self.keys_from_reason(window, cx);
                self.browser_cancel_leave(context);
                Ok(())
            }
            (HostRequest::AddSpaceChild, Some(context)) => self.browser_edit(context, true, cx),
            (HostRequest::RemoveSpaceChild, Some(context)) => self.browser_edit(context, false, cx),
            (HostRequest::NextSpaceEditor, Some(context)) => self.browser_next_editor(context, cx),
            (HostRequest::ToggleHomeSpace, Some(context)) => self.browser_toggle_home(context, cx),
            (HostRequest::ConfirmSpaceEdit, Some(context)) => {
                self.browser_confirm_edit(context, window, cx)
            }
            (HostRequest::CancelSpaceEdit, Some(context)) => {
                self.browser_cancel_edit(context);
                Ok(())
            }
            (HostRequest::ExpandSpaceChild, Some(context)) => self.browser_expand(context, cx),
            (HostRequest::CollapseSpaceChild, Some(context)) => self.browser_collapse(context, cx),
            _ => Err(HostError::NotHere),
        }
    }

    /// Whether the spaces module is active for account `index`'s
    /// account-level context, as the core resolved it; why not, as the
    /// status line says it.
    fn spaces_active(&self, index: usize, cx: &App) -> Result<(), &'static str> {
        let linked = cx
            .try_global::<ModulesGlobal>()
            .is_some_and(|m| m.0.get(MODULE).is_some());
        if !linked {
            return Err("Refused: the spaces module is not in this build");
        }
        match self
            .features
            .resolutions(index, None)
            .iter()
            .find(|(id, _)| id.as_str() == MODULE)
        {
            Some((_, r)) if r.active => Ok(()),
            Some(_) => Err("Refused: this account's server cannot list a space's rooms"),
            None => Err("Refused: the account's server has not been read yet"),
        }
    }

    /// The context key of the space browser a panel shows, if it shows one.
    pub(super) fn browser_of(&self, panel: PanelId) -> Option<u64> {
        let context = self.layout.facts(panel)?.context.raw();
        self.browsers.contains_key(&context).then_some(context)
    }

    pub(super) fn refuse(&mut self, why: impl Into<StatusLine>, cx: &mut Context<'_, Self>) {
        self.status = Some(why.into());
        cx.notify();
    }

    /// `spaces::OpenBrowser` on `panel`: the browser of the navigator's
    /// space tab, through the browsed account, or of the subspace selected
    /// in a space browser, through that browser's account.
    fn open_space_browser(
        &mut self,
        panel: PanelId,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let target = match self.panel_kind(panel) {
            PanelKind::View(ViewKind::Navigator) => match self.nav.tab {
                Tab::Space(space) => Some((self.nav.account, space)),
                Tab::Outside | Tab::Direct => None,
            },
            PanelKind::SpaceBrowser(context) => self.browsers.get(&context).and_then(|ui| {
                ui.selected()
                    .filter(|s| s.child.is_space)
                    .map(|s| (ui.account, s.child.room))
            }),
            _ => None,
        };
        let Some((account, space)) = target else {
            self.refuse("Refused: choose a space in the room list first", cx);
            return Err(HostError::NothingSelected);
        };
        self.open_browser(panel, account, space, window, cx)
    }

    /// Opens, or focuses, the browser of (`account`, `space`) from `from`,
    /// and loads its first page through that account.
    pub(super) fn open_browser(
        &mut self,
        from: PanelId,
        account: usize,
        space: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        if let Err(why) = self.spaces_active(account, cx) {
            self.refuse(why, cx);
            return Err(HostError::NotHere);
        }
        let Ok(raw) = u32::try_from(account + 1) else {
            return Err(HostError::NotHere);
        };
        let existing = self
            .browsers
            .iter()
            .find(|(_, ui)| ui.account == account && ui.room == Some(space))
            .map(|(k, _)| *k);
        let (context, fresh) = if let Some(context) = existing {
            (context, false)
        } else {
            // A panel that showed it before is the same panel, so that it
            // is not opened beside itself when the old one comes back.
            let before = self
                .closed_browsers
                .iter()
                .find(|(_, closed)| closed.account == account && closed.room == Some(space))
                .map(|(context, closed)| (*context, closed.space));
            let (context, space_key) = before.unwrap_or_else(|| {
                let context = self.next_context;
                self.next_context += 2;
                (context, context + 1)
            });
            self.closed_browsers.remove(&context);
            self.browsers.insert(
                context,
                BrowserUi::new(account, space_key, Some(space), None),
            );
            (context, true)
        };
        let facts = PanelFacts {
            context: kyubi_core::layout::ContextKey::new(context),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.open_like_a_room(from, facts, window, cx);
        if fresh {
            self.start_browser(context, SpaceTarget::Room(space), cx);
        }
        Ok(())
    }

    /// Makes closed space browser `context` again, if it was one, and loads
    /// its first page through its account.
    pub(super) fn revive_browser(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        let Some(closed) = self.closed_browsers.remove(&context) else {
            return;
        };
        let handle = match &closed.target {
            SpaceTarget::Ref(handle) => Some(handle.clone()),
            SpaceTarget::Room(_) => None,
        };
        self.browsers.insert(
            context,
            BrowserUi::new(closed.account, closed.space, closed.room, handle),
        );
        // Spaces may have been turned off for the account since.
        match self.spaces_active(closed.account, cx) {
            Ok(()) => self.start_browser(context, closed.target, cx),
            Err(why) => self.refuse(why, cx),
        }
    }

    /// The account and the space of space browser `context`; no space where
    /// the account knows it only by an address, as one it is not in.
    pub(super) fn browsed_space(&self, context: u64) -> Option<(usize, Option<RoomKey>)> {
        self.browsers.get(&context).map(|ui| (ui.account, ui.room))
    }

    /// Makes `context`, a restored panel's, a closed space browser of
    /// (`account`, `space`), which [`Self::revive_browser`] then opens.
    pub(super) fn adopt_browser_context(&mut self, context: u64, account: usize, space: RoomKey) {
        let key = self.next_context;
        self.next_context += 1;
        let closed = ClosedBrowser {
            account,
            space: key,
            room: Some(space),
            target: SpaceTarget::Room(space),
        };
        self.closed_browsers.insert(context, closed);
    }

    /// Forgets account `index`'s closed space browsers.
    pub(super) fn forget_closed_browsers(&mut self, index: usize) {
        self.closed_browsers.retain(|_, b| b.account != index);
    }

    /// Asks the browser's account to open it, then loads the first page.
    fn start_browser(&mut self, context: u64, target: SpaceTarget, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.browsers.get(&context) else {
            return;
        };
        let Some(model) = self.accounts.get(ui.account) else {
            return;
        };
        let Ok(raw) = u32::try_from(ui.account + 1) else {
            return;
        };
        let _sent = model.handle.command(Command::OpenHierarchy {
            browser: context,
            target,
            account: AcctRef::new(raw),
            space: ui.space,
        });
        self.page(context, cx);
    }

    /// Opens account `index`'s space browsers with its actor, which is
    /// another than before, and folds the subspaces it was asked for in the
    /// browsers of other accounts.
    pub(super) fn browsers_again(&mut self, index: usize, cx: &mut Context<'_, Self>) {
        let mut own = Vec::new();
        for (context, ui) in &mut self.browsers {
            if ui.account == index {
                let room = ui.handle.is_none().then_some(ui.room).flatten();
                own.push((*context, room));
                continue;
            }
            while let Some(browser) = ui
                .expanded
                .iter()
                .find(|e| e.account == index)
                .map(|e| e.browser)
            {
                let _ended_with_its_actor = ui.collapse(browser);
            }
            ui.clamp_selection();
        }
        for (context, room) in own {
            match room {
                Some(room) => self.start_browser(context, SpaceTarget::Room(room), cx),
                None => self.reload_browser(context, cx),
            }
        }
    }

    /// Loads browser `context`'s hierarchy again from its first page,
    /// after its space's children changed (`spaces::AddChild`,
    /// `RemoveChild`): its actor opens a fresh list under the same number,
    /// whose first update replaces the rows, and the first page loads under
    /// the core's permit as at the start. The expansions are closed, as the
    /// pages that listed their chains are gone.
    pub(super) fn reload_browser(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.browsers.get_mut(&context) else {
            return;
        };
        let Some(handle) = ui.handle.clone() else {
            return;
        };
        let expanded = std::mem::take(&mut ui.expanded);
        ui.paging = Paging::Idle { end: false };
        ui.confirm = None;
        ui.preview = None;
        for expansion in expanded {
            if let Some(model) = self.accounts.get(expansion.account) {
                let _sent = model.handle.command(Command::CloseHierarchy {
                    browser: expansion.browser,
                });
            }
        }
        self.start_browser(context, SpaceTarget::Ref(handle), cx);
    }

    /// Loads the next page of a browser's hierarchy, under the core's
    /// permit (SH-1): the panel's context is read from the layout, the
    /// asking account is the one whose actor holds the browser, and the
    /// permit goes to the actor of the account it names.
    pub(super) fn page(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        // Which local accounts have joined each child: their local room
        // lists, asked again with each page (no request, D11).
        self.refresh_joined(cx);
        let Some(ui) = self.browsers.get(&context) else {
            return;
        };
        // Whether the list is asked at all is the core's answer (SH-9).
        if !may_ask_page(list_paging(ui.paging)) {
            return;
        }
        let panel_context = self.panel_browser_context(context, ui.space);
        let Ok(raw) = u32::try_from(ui.account + 1) else {
            return;
        };
        let Some(permit) = hierarchy_permit(panel_context, AcctRef::new(raw), ui.space) else {
            self.refuse(
                "Refused: only the panel's own account may load this space",
                cx,
            );
            return;
        };
        let through = (permit.account().raw() as usize).saturating_sub(1);
        let Some(model) = self.accounts.get(through) else {
            return;
        };
        if model
            .handle
            .command(Command::PageHierarchy {
                browser: context,
                permit,
            })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.paging = Paging::Loading;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// The space-browser context the layout gives the panel of browser
    /// `context`, whose space is `space`: what the core reads as `panel`.
    fn panel_browser_context(&self, context: u64, space: u64) -> Option<BrowserContext> {
        self.layout
            .panels()
            .into_iter()
            .filter_map(|p| self.layout.facts(p))
            .find(|f| f.context.raw() == context)
            .and_then(|f| match f.accounts {
                PanelAccounts::One(account) => Some(BrowserContext { account, space }),
                _ => None,
            })
    }

    /// Loads the next page of expansion `browser` of browser `context`,
    /// under the core's permit for a descendant (SH-5): the panel's context
    /// from the layout, the browser's account, and the chain the expansion
    /// holds. The permit goes to the actor of the account it names.
    fn page_expansion(&mut self, context: u64, browser: u64, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.browsers.get(&context) else {
            return;
        };
        let Some(expansion) = ui.expanded.iter().find(|e| e.browser == browser) else {
            return;
        };
        // Whether the list is asked at all is the core's answer (SH-9).
        if !may_ask_page(list_paging(expansion.paging)) {
            return;
        }
        let panel_context = self.panel_browser_context(context, ui.space);
        let Ok(raw) = u32::try_from(ui.account + 1) else {
            return;
        };
        let Some(permit) = descendant_permit(
            panel_context,
            AcctRef::new(raw),
            expansion.space,
            &expansion.chain,
        ) else {
            self.refuse(
                "Refused: only the panel's own account may load this subspace",
                cx,
            );
            return;
        };
        let through = (permit.account().raw() as usize).saturating_sub(1);
        let Some(model) = self.accounts.get(through) else {
            return;
        };
        if model
            .handle
            .command(Command::PageHierarchy { browser, permit })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        if let Some(expansion) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.expanded.iter_mut().find(|e| e.browser == browser))
        {
            expansion.paging = Paging::Loading;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `spaces::Expand`: shows the selected subspace's children in place,
    /// paged through the panel's account under the core's permit.
    fn browser_expand(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let browser = self.next_context;
        let space = self.next_context + 1;
        let Some(ui) = self.browsers.get(&context) else {
            return Err(HostError::NotHere);
        };
        let Some(selected) = ui.selected() else {
            self.refuse("Refused: select a room first", cx);
            return Err(HostError::NothingSelected);
        };
        // What `Expand` does on the row is the core's answer (SH-13).
        let shown = ui
            .expansion_at(selected.list, selected.child.room)
            .is_some();
        match expand_answer(selected.child.is_space, shown) {
            ExpandAnswer::NotASpace => {
                self.refuse("Refused: only a subspace expands", cx);
                return Err(HostError::NotHere);
            }
            ExpandAnswer::AlreadyShown => return Ok(()),
            ExpandAnswer::Expand => {}
        }
        let Some(expansion) = ui.expansion_of_selected(browser, space) else {
            return Err(HostError::NotHere);
        };
        let Some(model) = self.accounts.get(expansion.account) else {
            return Err(HostError::NotHere);
        };
        let Ok(raw) = u32::try_from(expansion.account + 1) else {
            return Err(HostError::NotHere);
        };
        if model
            .handle
            .command(Command::OpenHierarchy {
                browser,
                target: SpaceTarget::Room(expansion.room),
                account: AcctRef::new(raw),
                space,
            })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return Err(HostError::NotHere);
        }
        self.next_context += 2;
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.expanded.push(expansion);
        }
        self.page_expansion(context, browser, cx);
        Ok(())
    }

    /// `spaces::Collapse`: on an expanded subspace, stops showing its
    /// children; on a child shown in place, collapses its parent and
    /// selects it. Every expansion dropped is closed on its actor.
    fn browser_collapse(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(ui) = self.browsers.get_mut(&context) else {
            return Err(HostError::NotHere);
        };
        let Some(selected) = ui.selected() else {
            self.refuse("Refused: select a room first", cx);
            return Err(HostError::NothingSelected);
        };
        // What `Collapse` on the row drops, and whether the selection
        // moves to the collapsed subspace's row, is the core's answer
        // (SH-11).
        let own = ui
            .expansion_at(selected.list, selected.child.room)
            .map(|e| e.browser);
        let Some(CollapseTarget {
            number: target,
            selects_parent: to_parent,
        }) = collapse_target(own, selected.list)
        else {
            self.refuse("Refused: nothing is expanded here", cx);
            return Err(HostError::NotHere);
        };
        let Some((parent, room, account)) = ui
            .expanded
            .iter()
            .find(|e| e.browser == target)
            .map(|e| (e.parent, e.room, e.account))
        else {
            return Err(HostError::NotHere);
        };
        let gone = ui.collapse(target);
        if to_parent
            && let Some(at) = ui
                .shown()
                .iter()
                .position(|s| s.list == parent && s.child.room == room)
        {
            ui.selection = at;
        }
        ui.clamp_selection();
        ui.confirm = None;
        ui.preview = None;
        if let Some(model) = self.accounts.get(account) {
            for browser in gone {
                let _sent = model.handle.command(Command::CloseHierarchy { browser });
            }
        }
        self.data_revision += 1;
        cx.notify();
        Ok(())
    }

    /// Closes every expansion of a browser on its actor.
    fn close_expansions(&self, ui: &BrowserUi) {
        for expansion in &ui.expanded {
            if let Some(model) = self.accounts.get(expansion.account) {
                let _sent = model.handle.command(Command::CloseHierarchy {
                    browser: expansion.browser,
                });
            }
        }
    }

    /// Applies what account `account`'s actor says about browser `browser`,
    /// or about an expansion of one. Updates from an account the browser
    /// no longer browses as are dropped.
    pub(super) fn apply_hierarchy(
        &mut self,
        account: usize,
        browser: u64,
        update: HierarchyUpdate,
    ) {
        if !self.browsers.contains_key(&browser) {
            self.apply_expansion(account, browser, update);
            return;
        }
        let Some(ui) = self.browsers.get_mut(&browser) else {
            return;
        };
        if ui.account != account {
            return;
        }
        match update {
            HierarchyUpdate::Opened { space, handle } => {
                ui.room = Some(space);
                ui.handle = Some(handle);
            }
            HierarchyUpdate::Space { name, .. } => ui.name = name,
            HierarchyUpdate::Waiting(waiting) => ui.waiting = waiting,
            HierarchyUpdate::Rooms(diffs) => ui.change_rows(|ui| {
                for diff in diffs {
                    diff.apply(&mut ui.rows);
                }
            }),
            HierarchyUpdate::Paging(paging) => ui.paging = paging,
        }
    }

    /// Applies an update for expansion `browser`, from the account whose
    /// actor pages it. Its own summary is its parent's row already.
    fn apply_expansion(&mut self, account: usize, browser: u64, update: HierarchyUpdate) {
        let Some(ui) = self
            .browsers
            .values_mut()
            .find(|ui| ui.expanded.iter().any(|e| e.browser == browser))
        else {
            return;
        };
        let Some(at) = ui
            .expanded
            .iter()
            .position(|e| e.browser == browser && e.account == account)
        else {
            return;
        };
        match update {
            HierarchyUpdate::Rooms(diffs) => ui.change_rows(|ui| {
                if let Some(expansion) = ui.expanded.get_mut(at) {
                    for diff in diffs {
                        diff.apply(&mut expansion.rows);
                    }
                }
            }),
            HierarchyUpdate::Waiting(waiting) => {
                if let Some(expansion) = ui.expanded.get_mut(at) {
                    expansion.waiting = waiting;
                }
            }
            HierarchyUpdate::Paging(paging) => {
                if let Some(expansion) = ui.expanded.get_mut(at) {
                    expansion.paging = paging;
                }
            }
            HierarchyUpdate::Opened { .. } | HierarchyUpdate::Space { .. } => {}
        }
    }

    /// Moves a browser's selection by one child (NV-2); reaching the last
    /// child loads the next page (the core's `select_asks_page`, SH-14).
    fn browser_select(&mut self, context: u64, step: Step, cx: &mut Context<'_, Self>) {
        let asks = if let Some(ui) = self.browsers.get_mut(&context) {
            let shown = ui.shown().len();
            ui.selection = move_in(Some(ui.selection), shown, step).unwrap_or(0);
            ui.confirm = None;
            ui.preview = None;
            select_asks_page(ui.selection, shown)
        } else {
            false
        };
        if asks {
            self.page(context, cx);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `space_browser::Select`: selects the focused browser's row of
    /// interned (account, room) key `entry` in list `list`, as `j` and `k`
    /// move the selection: the join question and the summary close, and
    /// selecting the last row loads the next page where the core says
    /// (`select_asks_page`, SH-14). While the leave question waits, the
    /// rows are not selected.
    pub(super) fn browser_select_entry(
        &mut self,
        entry: u64,
        list: Option<u64>,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let PanelKind::SpaceBrowser(context) = self.panel_kind(self.layout.focused_panel()) else {
            self.refuse("Refused: go to a space's list of rooms first", cx);
            return false;
        };
        let Some(leaving) = self.browsers.get(&context).map(|ui| ui.leave.is_some()) else {
            self.refuse("Refused: go to a space's list of rooms first", cx);
            return false;
        };
        if leaving {
            self.refuse(
                "Refused: answer the leave question first (y leave, escape cancel)",
                cx,
            );
            return false;
        }
        let at = self.browsers.get(&context).and_then(|ui| {
            ui.shown().iter().position(|s| {
                s.list == list && self.interned_context(ui.account, s.child.room) == Some(entry)
            })
        });
        let Some(at) = at else {
            self.refuse("Refused: that room is not listed any more", cx);
            return false;
        };
        let asks = if let Some(ui) = self.browsers.get_mut(&context) {
            ui.selection = at;
            ui.confirm = None;
            ui.preview = None;
            select_asks_page(at, ui.shown().len())
        } else {
            false
        };
        self.status = None;
        if asks {
            self.page(context, cx);
        }
        self.data_revision += 1;
        cx.notify();
        true
    }

    /// `space_browser::SelectLeaveRoom`: selects the room of interned
    /// (account, room) key `room` in the focused browser's leave question,
    /// as `j` and `k` move through its rooms. It chooses nothing.
    pub(super) fn browser_select_leave_room(&mut self, room: u64, cx: &mut Context<'_, Self>) {
        let PanelKind::SpaceBrowser(context) = self.panel_kind(self.layout.focused_panel()) else {
            self.refuse("Refused: go to a space's list of rooms first", cx);
            return;
        };
        let at = self.browsers.get(&context).and_then(|ui| {
            let account = ui.account;
            ui.leave
                .as_ref()?
                .rooms
                .iter()
                .position(|r| self.interned_context(account, r.room) == Some(room))
        });
        let Some(at) = at else {
            self.refuse("Refused: the leave question lists no such room", cx);
            return;
        };
        if let Some(leave) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.leave.as_mut())
        {
            leave.cursor = at;
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// The panel that shows browser `context`.
    fn browser_panel(&self, context: u64) -> Option<PanelId> {
        self.layout.panels().into_iter().find(|p| {
            self.layout
                .facts(*p)
                .is_some_and(|f| f.context.raw() == context)
        })
    }

    /// The selected row of browser `context` with the browsing account, and
    /// the row as the core reads it (SH-15), or none without a selection.
    fn selected_child(&self, context: u64) -> (Option<(usize, SpaceChild)>, Option<SelectedChild>) {
        let found = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.selected().map(|s| (ui.account, s.child.clone())));
        let selected = found.as_ref().map(|(_, child)| SelectedChild {
            is_space: child.is_space,
            membership: core_membership(child.membership),
        });
        (found, selected)
    }

    /// `spaces::Open`: does what the core's `open_answer` says (SH-15): a
    /// subspace opens in a browser of its own, a joined room's timeline
    /// opens through the panel's account, and any other room asks to join
    /// first.
    fn browser_open(
        &mut self,
        context: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let (found, selected) = self.selected_child(context);
        match (open_answer(selected), found) {
            (OpenAnswer::Browser, Some((account, child))) => {
                let from = self.browser_panel(context).ok_or(HostError::NotHere)?;
                self.open_browser(from, account, child.room, window, cx)
            }
            (OpenAnswer::Timeline, Some((account, child))) => {
                self.show_room(account, child.room, window, cx);
                Ok(())
            }
            (OpenAnswer::AskJoin, Some((_, child))) => {
                self.ask_join(context, &child, window, cx);
                Ok(())
            }
            // The core answers `NothingSelected` exactly when no row is.
            (OpenAnswer::NothingSelected, _) | (_, None) => {
                self.refuse("Refused: select a room first", cx);
                Err(HostError::NothingSelected)
            }
        }
    }

    /// `spaces::Join`: does what the core's `join_answer` says (SH-15):
    /// asks before joining, showing the account, and refuses a room the
    /// account has joined.
    fn browser_join(
        &mut self,
        context: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let (found, selected) = self.selected_child(context);
        match (join_answer(selected), found) {
            (JoinAnswer::AskJoin, Some((_, child))) => {
                self.ask_join(context, &child, window, cx);
                Ok(())
            }
            (JoinAnswer::AlreadyJoined, Some(_)) => {
                self.refuse("Refused: the account has joined it already", cx);
                Err(HostError::NotHere)
            }
            // The core answers `NothingSelected` exactly when no row is.
            (JoinAnswer::NothingSelected, _) | (_, None) => {
                self.refuse("Refused: select a room first", cx);
                Err(HostError::NothingSelected)
            }
        }
    }

    /// Asks before `child` is joined; for one that lets people in on request
    /// alone, before that request (D740). A request that waits already is
    /// shown.
    fn ask_join(
        &mut self,
        context: u64,
        child: &SpaceChild,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let room = child.room;
        let Some(ui) = self.browsers.get(&context) else {
            return;
        };
        let (account, list) = (ui.account, ui.list_of(room));
        match way_of(child) {
            WayIn::Ask => {
                return self.knock_child(context, account, (room, list), None, window, cx);
            }
            WayIn::Waiting => {
                return self.show_room(account, room, window, cx);
            }
            WayIn::Barred => {
                return self.refuse("Refused: this account is banned from the room", cx);
            }
            WayIn::Open | WayIn::Invitation | WayIn::Join | WayIn::Closed => {}
        }
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = Some(room);
        }
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Asks to join child `room` that `list` holds, from the browser
    /// `context`.
    fn knock_child(
        &mut self,
        context: u64,
        account: usize,
        (room, list): (RoomKey, HeldBy),
        // Where the user was when they pressed Join, if a join was refused.
        refused: Option<Stand>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let browser = match list {
            HeldBy::Own => context,
            HeldBy::Expansion(number) => number,
            HeldBy::Nothing => {
                return self.refuse("Refused: the room is no longer listed", cx);
            }
        };
        let Some(panel) = self.browser_panel(context) else {
            return;
        };
        let wish = Wish {
            panel: panel.raw(),
            account,
            place: Place::Child { browser, room },
            join_refused: refused.is_some(),
            reason: String::new(),
            from: From::Panel(Box::new(
                refused.unwrap_or_else(|| self.stand(panel, window, cx)),
            )),
        };
        self.ask_to_knock(wish, window, cx);
    }

    /// `spaces::CancelJoin`.
    fn browser_cancel_join(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = None;
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `spaces::ConfirmJoin`: joins through the browser's own account,
    /// over the child's `via` servers (the actor's choice).
    fn browser_confirm_join(
        &mut self,
        context: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some((account, room, list)) = self.browsers.get_mut(&context).and_then(|ui| {
            let room = ui.confirm.take()?;
            Some((ui.account, room, ui.list_of(room)))
        }) else {
            self.refuse("Refused: no join is waiting", cx);
            return Err(HostError::NothingSelected);
        };
        // The list the join goes through is the core's answer (SH-10);
        // where no row names the room any more, nothing is joined.
        let browser = match list {
            HeldBy::Own => context,
            HeldBy::Expansion(number) => number,
            HeldBy::Nothing => {
                self.refuse("Refused: the room is no longer listed", cx);
                return Err(HostError::NotHere);
            }
        };
        let Some(model) = self.accounts.get(account) else {
            return Err(HostError::NotHere);
        };
        let (done, joined) = join_reply();
        if model
            .handle
            .command(Command::JoinChild {
                browser,
                room,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return Err(HostError::NotHere);
        }
        self.data_revision += 1;
        cx.notify();
        let stand = self
            .browser_panel(context)
            .map(|p| self.stand(p, window, cx));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = joined.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                // A join is no edit: success is a notice, and a failure
                // the status line's refusal.
                match outcome {
                    Ok(Ok(())) => this.notice = Some("Joined".into()),
                    // It may be a room that takes requests to join.
                    Ok(Err(HierarchyError::Forbidden)) if stand.is_some() => {
                        this.knock_child(context, account, (room, list), stand, window, cx);
                    }
                    _ => this.status = Some(StatusLine::failed("Join failed")),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// The room of browser `context` that is asked about, or whose summary
    /// it shows, or else the selected one, with the browser's account and
    /// the number of the list that holds it.
    pub(super) fn browser_room(&self, context: u64) -> Option<(usize, u64, RoomKey)> {
        let ui = self.browsers.get(&context)?;
        let room = ui
            .confirm
            .or_else(|| ui.preview.as_ref().map(|preview| preview.room))
            .or_else(|| ui.selected().map(|s| s.child.room))?;
        let browser = match ui.list_of(room) {
            HeldBy::Own => context,
            HeldBy::Expansion(number) => number,
            HeldBy::Nothing => return None,
        };
        Some((ui.account, browser, room))
    }

    /// `spaces::Preview`: asks the browser's own account for a summary of
    /// the selected child (D11), and shows it when it comes.
    fn browser_preview(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some((account, room, list)) = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.selected().map(|s| (ui.account, s.child.room, s.list)))
        else {
            self.refuse("Refused: select a room first", cx);
            return Err(HostError::NothingSelected);
        };
        let Some(model) = self.accounts.get(account) else {
            return Err(HostError::NotHere);
        };
        let (done, answer) = space_reply();
        if model
            .handle
            .command(Command::PreviewChild {
                browser: list.unwrap_or(context),
                room,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return Err(HostError::NotHere);
        }
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = None;
            ui.preview = Some(PreviewUi {
                room,
                state: PreviewState::Loading,
            });
        }
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                if let Some(preview) = this
                    .browsers
                    .get_mut(&context)
                    .and_then(|ui| ui.preview.as_mut())
                    .filter(|p| p.room == room && matches!(p.state, PreviewState::Loading))
                {
                    preview.state = match outcome {
                        Ok(Ok(found)) => PreviewState::Shown(found),
                        _ => PreviewState::Failed,
                    };
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// `room::Leave` and `room::LeaveSpace` on a space of the navigator:
    /// opens its browser with the leave question, which lists the rooms
    /// under it (D280). A question that is open already stays as it is.
    pub(super) fn leave_space_of(
        &mut self,
        account: usize,
        space: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from = self.layout.focused_panel();
        if self.open_browser(from, account, space, window, cx).is_err() {
            return;
        }
        let context = self
            .browsers
            .iter()
            .find(|(_, ui)| ui.account == account && ui.room == Some(space))
            .filter(|(_, ui)| ui.leave.is_none())
            .map(|(context, _)| *context);
        if let Some(context) = context {
            let _asked = self.browser_leave(context, window, cx);
        }
    }

    /// `spaces::Leave`: asks the browser's own account which rooms under
    /// its space it has joined, and opens the leave question with them,
    /// only the space chosen.
    fn browser_leave(
        &mut self,
        context: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(account) = self.browsers.get(&context).map(|ui| ui.account) else {
            return Err(HostError::NotHere);
        };
        let Some(model) = self.accounts.get(account) else {
            return Err(HostError::NotHere);
        };
        let (done, answer) = space_reply();
        if model
            .handle
            .command(Command::PrepareLeave {
                browser: context,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return Err(HostError::NotHere);
        }
        let panel = [self.layout.focused_panel()]
            .into_iter()
            .chain(self.layout.panels())
            .find(|panel| self.browser_of(*panel) == Some(context));
        let reason = panel.map(|panel| {
            let question = format!("kyubi.panel.space_browser.{}.leave", panel.raw());
            (panel, reason_field(&question, "", window, cx))
        });
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = None;
            ui.preview = None;
            ui.leave = Some(LeaveUi {
                reason,
                loading: true,
                ..LeaveUi::default()
            });
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.in_place(cx, |this, window, cx| {
                if !matches!(outcome, Ok(Ok(_))) {
                    this.keys_from_reason(window, cx);
                }
                let Some(ui) = this.browsers.get_mut(&context) else {
                    return;
                };
                if !ui.leave.as_ref().is_some_and(|l| l.loading) {
                    return;
                }
                match outcome {
                    Ok(Ok(rooms)) => {
                        let reason = ui.leave.take().and_then(|leave| leave.reason);
                        ui.leave = Some(LeaveUi {
                            reason,
                            ..LeaveUi::listing(rooms)
                        });
                    }
                    Ok(Err(HierarchyError::NotJoined)) => {
                        ui.leave = None;
                        this.status = Some("Refused: the account has not joined this space".into());
                    }
                    _ => {
                        ui.leave = None;
                        this.status =
                            Some("Refused: the rooms to leave could not be listed".into());
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// `spaces::ToggleLeaveRoom`: chooses the leave question's selected
    /// room to leave with the space, or no longer. The space itself is
    /// always left.
    fn browser_toggle_leave(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(leave) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.leave.as_mut())
            .filter(|l| !l.loading)
        else {
            self.refuse("Refused: no leave question is open", cx);
            return Err(HostError::NothingSelected);
        };
        if !leave.toggle() {
            self.refuse("Refused: the space itself is always left", cx);
            return Err(HostError::NotHere);
        }
        Ok(())
    }

    /// `spaces::ConfirmLeave`: leaves the space and the chosen rooms
    /// through the browser's own account, and says how it went.
    fn browser_confirm_leave(
        &mut self,
        context: u64,
        reason: Option<Reason>,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some((account, rooms)) =
            self.browsers
                .get_mut(&context)
                .and_then(|ui| match ui.leave.take() {
                    Some(leave) if !leave.loading => Some((ui.account, leave.to_leave())),
                    waiting => {
                        ui.leave = waiting;
                        None
                    }
                })
        else {
            self.refuse("Refused: no leave question is ready", cx);
            return Err(HostError::NothingSelected);
        };
        let Some(model) = self.accounts.get(account) else {
            return Err(HostError::NotHere);
        };
        let count = rooms.len();
        let (done, answer) = space_reply();
        if model
            .handle
            .command(Command::LeaveSpace {
                browser: context,
                rooms,
                reason,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return Err(HostError::NotHere);
        }
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                match outcome {
                    Ok(Ok(())) if count == 0 => this.notice = Some("Left the space".into()),
                    Ok(Ok(())) => {
                        this.notice =
                            Some(format!("Left the space and {count} of its rooms").into());
                    }
                    // The SDK stops at the first failure: what came before
                    // it was left.
                    _ => {
                        this.status = Some(StatusLine::failed(
                            "Leave failed; rooms listed before the failure were left",
                        ));
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// The field for a reason of the leave question panel `panel` draws.
    pub(super) fn leaving_space_reason(&self, panel: PanelId) -> Option<&Entity<InputState>> {
        let leave = self
            .browsers
            .get(&self.browser_of(panel)?)?
            .leave
            .as_ref()?;
        let (drawn_in, field) = leave.reason.as_ref()?;
        (*drawn_in == panel).then_some(field)
    }

    /// `spaces::CancelLeave`: drops the leave question here and on the
    /// account's actor.
    fn browser_cancel_leave(&mut self, context: u64) {
        let Some(ui) = self.browsers.get_mut(&context) else {
            return;
        };
        ui.leave = None;
        if let Some(model) = self.accounts.get(ui.account) {
            let _sent = model
                .handle
                .command(Command::CancelLeave { browser: context });
        }
    }

    /// `spaces::NextAccount` and `PrevAccount` on browser panel `panel`:
    /// browse its space as the next account of the rail. The core gives
    /// the new context (SH-3); the layout replaces the panel; the old
    /// account's browser closes, and the new account's opens and pages.
    fn browser_browse_as(
        &mut self,
        panel: PanelId,
        step: Step,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(context) = self.browser_of(panel) else {
            return Err(HostError::NotHere);
        };
        let Some(ui) = self.browsers.get(&context) else {
            return Err(HostError::NotHere);
        };
        // Among the accounts that are not removed.
        let live = self.live_accounts();
        let at = live.iter().position(|&i| i == ui.account);
        let Some(&next) = move_in(at, live.len(), step).and_then(|place| live.get(place)) else {
            return Ok(());
        };
        if next == ui.account {
            return Ok(());
        }
        let Some(handle) = ui.handle.clone() else {
            self.refuse("Refused: the space has not opened yet", cx);
            return Err(HostError::NotHere);
        };
        if let Err(why) = self.spaces_active(next, cx) {
            self.refuse(why, cx);
            return Err(HostError::NotHere);
        }
        let (Ok(from_raw), Ok(to_raw)) = (u32::try_from(ui.account + 1), u32::try_from(next + 1))
        else {
            return Err(HostError::NotHere);
        };
        let now = BrowserContext {
            account: AcctRef::new(from_raw),
            space: ui.space,
        };
        let then = browse_as(now, AcctRef::new(to_raw));
        let new_context = self.next_context;
        self.next_context += 1;
        let facts = PanelFacts {
            context: kyubi_core::layout::ContextKey::new(new_context),
            role: PanelRole::Navigation,
            accounts: PanelAccounts::One(then.account),
            per_room: true,
        };
        let before = self.revision;
        let name = ui.name.clone();
        let old_account = ui.account;
        self.browsers.insert(
            new_context,
            BrowserUi {
                account: (then.account.raw() as usize).saturating_sub(1),
                space: then.space,
                room: None,
                handle: Some(handle.clone()),
                name,
                rows: Vector::new(),
                waiting: 0,
                paging: Paging::Idle { end: false },
                selection: 0,
                confirm: None,
                preview: None,
                leave: None,
                edit: None,
                expanded: Vec::new(),
            },
        );
        self.edited_in_place(panel, window, cx, |l| l.replace_context(panel, facts));
        if self.revision == before {
            self.browsers.remove(&new_context);
            return Err(HostError::NotHere);
        }
        // Its chains were listed through the old account: none carries over
        // (SH-6).
        self.close_browser(context, old_account);
        self.start_browser(new_context, SpaceTarget::Ref(handle), cx);
        Ok(())
    }

    /// Drops the state of browsers no panel shows any more, and closes them
    /// on their accounts.
    pub(super) fn reconcile_browsers(&mut self) {
        let live: Vec<u64> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| self.layout.facts(p))
            .map(|f| f.context.raw())
            .collect();
        let gone: Vec<(u64, usize)> = self
            .browsers
            .iter()
            .filter(|(k, _)| !live.contains(k))
            .map(|(k, ui)| (*k, ui.account))
            .collect();
        for (context, account) in gone {
            self.close_browser(context, account);
        }
    }

    /// Closes browser `context` on its `account`, with its expansions, and
    /// keeps what it takes to open it again.
    fn close_browser(&mut self, context: u64, account: usize) {
        if let Some(old) = self.browsers.remove(&context) {
            self.close_expansions(&old);
            // Nothing brings back a panel of a removed account (LT-32).
            let kept = self.accounts.get(account).is_some_and(|a| !a.removed);
            let room = old.room.map(SpaceTarget::Room);
            let target = old.handle.map(SpaceTarget::Ref).or(room);
            if let Some(target) = target.filter(|_| kept) {
                let closed = ClosedBrowser {
                    account,
                    space: old.space,
                    room: old.room,
                    target,
                };
                self.closed_browsers.insert(context, closed);
            }
        }
        if let Some(model) = self.accounts.get(account) {
            let _sent = model
                .handle
                .command(Command::CloseHierarchy { browser: context });
        }
    }

    /// The panel's title: the space and the account, so two browsers of one
    /// space through two accounts are told apart (D38).
    pub(super) fn browser_title(&self, reader: Reader, context: u64) -> String {
        let account = self.browsers.get(&context).map(|ui| ui.account);
        let name = self.browser_name(context);
        match account.and_then(|a| self.accounts.get(a)) {
            Some(account) => format!("{name} - {}", account.name(reader)),
            None => name,
        }
    }

    /// The name of the space a browser shows, as its tab has it.
    pub(super) fn browser_name(&self, context: u64) -> String {
        self.browsers
            .get(&context)
            .map(|ui| ui.name.clone())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Space".to_owned())
    }

    /// The browser's view model for the snapshot.
    pub(super) fn browser_model(&self, context: u64, cx: &App) -> Option<ModelSnap> {
        let marks: Vec<Vec<usize>> = match self.browsers.get(&context) {
            Some(ui) => {
                let handles: Vec<_> = ui.shown().iter().map(|s| s.child.handle.clone()).collect();
                handles.iter().map(|h| self.joined.joined(h)).collect()
            }
            None => Vec::new(),
        };
        let ui = self.browsers.get(&context)?;
        let account = ui.account;
        let label = self.accounts.get(account)?.label.clone();
        let shown: Vec<(usize, bool, SpaceChild)> = ui
            .shown()
            .iter()
            .map(|s| {
                let open = ui.expansion_at(s.list, s.child.room).is_some();
                (s.depth, open, s.child.clone())
            })
            .collect();
        let selection = ui.selection;
        let confirm = ui.confirm;
        let paging = ui.paging_name();
        let space = ui.space;
        let space_name = ui.name.clone();
        let waiting = ui.waiting;
        let preview = ui.preview.as_ref().map(preview_snap);
        let leave = ui.leave.as_ref().map(|l| SpaceLeaveSnap {
            loading: l.loading,
            reason_chars: l.reason.as_ref().map_or(0, |(_, field)| chars(field, cx)),
            rooms: l
                .rooms
                .iter()
                .zip(&l.chosen)
                .enumerate()
                .map(|(i, (r, chosen))| LeaveRoomSnap {
                    entry: self.interned_context(account, r.room).unwrap_or(0),
                    room: r.room.0,
                    name: r.name.clone(),
                    is_space: r.is_space,
                    target: r.is_target,
                    last_owner: r.last_owner,
                    chosen: *chosen,
                    selected: i == l.cursor,
                })
                .collect(),
        });
        let entries = shown
            .iter()
            .enumerate()
            .map(|(i, (depth, open, c))| SpaceEntrySnap {
                depth: *depth,
                expanded: *open,
                entry: self.interned_context(account, c.room).unwrap_or(0),
                room: c.room.0,
                name: c.name.clone(),
                topic: c.topic.clone(),
                is_space: c.is_space,
                members: c.members,
                join_rule: c.join_rule.name(),
                membership: c.membership.name(),
                suggested: c.suggested,
                selected: i == selection,
                joined_by: marks
                    .get(i)
                    .map_or_else(Vec::new, |m| m.iter().map(|a| a + 1).collect()),
            })
            .collect();
        let edit = ui.edit.as_ref().map(EditUi::snap);
        Some(ModelSnap::SpaceBrowser {
            account: account + 1,
            account_label: label,
            space,
            space_name,
            paging,
            waiting,
            entries,
            confirm: confirm.map(|r| r.0),
            preview,
            leave,
            edit,
        })
    }

    /// The box that makes the browser's space the home space of the room to
    /// add, ticked or not (`spaces::ToggleHomeSpace`).
    fn home_box(&self, p: u64, on: bool) -> AnyElement {
        let t = &self.tokens;
        let id = format!("kyubi.panel.space_browser.{p}.edit.home");
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(HOME_SPACE)
            .aria_toggled(on.into())
            .debug_selector(|| id.clone())
            .pressable(id, move |event, window, cx| {
                // The module's action, which this crate knows by name.
                if let Ok(toggle) = cx.build_action("spaces::ToggleHomeSpace", None) {
                    click_all(p, vec![toggle])(event, window, cx);
                }
            })
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .child(self.tick_mark(on))
            .child(HOME_SPACE)
            .child(key_cap(t, "x"))
            .into_any_element()
    }

    /// Draws a space browser: a header that names the space and the
    /// account it is browsed as, the children, the join question while it
    /// waits, and where paging stands.
    pub(super) fn render_space_browser(
        &mut self,
        panel: PanelId,
        context: u64,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = self.tokens.clone();
        let p = panel.raw();
        let marks: Vec<Vec<usize>> = match self.browsers.get(&context) {
            Some(ui) => {
                let handles: Vec<_> = ui.shown().iter().map(|s| s.child.handle.clone()).collect();
                handles.iter().map(|h| self.joined.joined(h)).collect()
            }
            None => Vec::new(),
        };
        let Some(ui) = self.browsers.get(&context) else {
            return div().into_any_element();
        };
        let (account, room) = (ui.account, ui.room);
        let shown: Vec<(usize, Option<bool>, Option<u64>)> = ui
            .shown()
            .iter()
            .map(|s| {
                let open = s
                    .child
                    .is_space
                    .then(|| ui.expansion_at(s.list, s.child.room).is_some());
                (s.depth, open, s.list)
            })
            .collect();
        let rows: Vec<SpaceChild> = ui.shown().iter().map(|s| s.child.clone()).collect();
        let selection = ui.selection;
        let confirm = ui.confirm;
        let paging = ui.paging_name();
        let footer = ui.footer();
        let preview = ui.preview.as_ref().map(|preview| {
            let said = match &preview.state {
                PreviewState::Loading => "Loading the summary…".to_owned(),
                PreviewState::Failed => "The server gave no summary.".to_owned(),
                PreviewState::Shown(found) => dotted(&[
                    if found.is_space { "Space" } else { "" },
                    &members_text(found.members),
                    standing(found.membership, found.join_rule),
                    match found.world_readable {
                        Some(true) => "anyone can read its history",
                        _ => "",
                    },
                ]),
            };
            (preview_snap(preview), said)
        });
        let leave = ui
            .leave
            .as_ref()
            .map(|l| (l.loading, l.rooms.clone(), l.chosen.clone(), l.cursor));
        let space_name = if ui.name.is_empty() {
            "Space".to_owned()
        } else {
            ui.name.clone()
        };
        let (label, drawn) = self.accounts.get(account).map_or_else(
            || (String::new(), String::new()),
            |a| (a.label.clone(), a.drawn_name().to_owned()),
        );
        // The account's user ID where it is drawn by it (D123), owned so
        // that the row closures below may borrow `self` uniquely.
        let own_id: Option<String> = self
            .accounts
            .get(account)
            .and_then(crate::accounts::AccountModel::drawn_id)
            .map(str::to_owned);
        let leave = leave.map(|(loading, rooms, chosen, cursor)| {
            let places: Vec<u64> = rooms
                .iter()
                .map(|r| self.timeline_context(account, r.room).raw())
                .collect();
            (loading, rooms, chosen, cursor, places)
        });
        let asking = leave.is_some();
        let places: Vec<u64> = rows
            .iter()
            .map(|c| self.timeline_context(account, c.room).raw())
            .collect();
        let entries: Vec<AnyElement> = rows
            .iter()
            .zip(places)
            .enumerate()
            .map(|(i, (child, k))| {
                let (depth, open, list) = shown.get(i).copied().unwrap_or((0, None, None));
                let row = BrowserRow {
                    child,
                    list,
                    depth,
                    open,
                    joined: marks.get(i).map_or(&[], Vec::as_slice),
                    selected: i == selection,
                    // The keys move the leave question's choice while it
                    // waits.
                    keyed: !asking,
                    at: (i, rows.len()),
                };
                self.browser_row(panel, account, &row, k, cx)
            })
            .collect();
        let base = format!("kyubi.panel.space_browser.{p}");
        let asked = |text: &str, name: &str| {
            super::navigator_view::id_wrap(text, own_id.as_deref().as_slice(), name)
        };
        let question = confirm.and_then(|room| {
            rows.iter().find(|c| c.room == room).map(|c| {
                let id = format!("{base}.confirm");
                let answers = vec![
                    Answer::module("join", "Join", true, "spaces::ConfirmJoin", cx),
                    Some(read_first()),
                    Answer::module("cancel", "Cancel", false, "spaces::CancelJoin", cx),
                ];
                self.question(
                    Role::AlertDialog,
                    &id,
                    format!("Join {} as {label}?", c.name),
                )
                .child(asked(
                    &format!("Join {} as {drawn}?", c.name),
                    &format!("sbconfirm-{p}-text"),
                ))
                .child(self.answers(
                    p,
                    &id,
                    answers.into_iter().flatten().collect(),
                    &[],
                ))
            })
        });
        let summary = preview.map(|(s, text)| {
            let title = s.name.clone().unwrap_or_else(|| "Unnamed room".to_owned());
            let id = format!("{base}.preview");
            let close = Answer::module("close", "Close", false, "spaces::ClosePreview", cx);
            let answers = [Some(read_first()), close];
            self.question(
                Role::Group,
                &id,
                format!("Summary of {title}, as {label}: {text}"),
            )
            .child(
                div()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(crate::emoji::text(title)),
            )
            .child(self.question_note(text))
            .children(s.topic.clone().map(crate::emoji::text))
            .child(self.answers(p, &id, answers.into_iter().flatten().collect(), &[]))
        });
        let leaving = leave.map(|(loading, rooms, chosen, cursor, places)| {
            let size = rooms.len();
            let items: Vec<AnyElement> = rooms
                .iter()
                .zip(&chosen)
                .zip(places)
                .enumerate()
                .map(|(i, ((r, chosen), k))| {
                    let selected = i == cursor;
                    let mut press: Vec<Box<dyn gpui::Action>> =
                        vec![Box::new(actions::SelectLeaveRoom { room: k })];
                    press.extend(cx.build_action("spaces::ToggleLeaveRoom", None).ok());
                    let note = match (r.is_target, r.last_owner) {
                        (true, true) => " (this space; you are its last owner)",
                        (true, false) => " (this space)",
                        (false, true) => " (you are its last owner)",
                        (false, false) => "",
                    };
                    div()
                        .id(SharedString::from(format!("sbleave-{p}-{k}")))
                        .role(Role::CheckBox)
                        .aria_label(format!("Leave {}{note}", r.name))
                        .aria_toggled(if *chosen {
                            Toggled::True
                        } else {
                            Toggled::False
                        })
                        .keys_on(selected)
                        .aria_position_in_set(i + 1)
                        .aria_size_of_set(size)
                        .debug_selector(|| format!("{base}.leave.{k}"))
                        .pressable(format!("{base}.leave.{k}"), click_all(p, press))
                        .cursor_pointer()
                        .px(scaled(6.))
                        .py(spaced(3.))
                        .rounded(RADIUS_CONTROL)
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(8.))
                        .when(selected, |d| d.bg(t.selection))
                        .child(self.tick_mark(*chosen))
                        .child(crate::emoji::text(format!("{}{note}", r.name)))
                        .into_any_element()
                })
                .collect();
            let id = format!("{base}.leave");
            let mut answers = vec![Answer::module(
                "cancel",
                "Cancel",
                false,
                "spaces::CancelLeave",
                cx,
            )];
            if !loading {
                answers.insert(
                    0,
                    Answer::module("leave", "Leave", true, "spaces::ConfirmLeave", cx),
                );
            }
            let note = if loading {
                "Listing its rooms…"
            } else {
                "The ticked rooms are left with it."
            };
            self.question(
                Role::AlertDialog,
                &id,
                format!("Leave {space_name} as {label}?"),
            )
            .child(asked(
                &format!("Leave {space_name} as {drawn}?"),
                &format!("sbleave-{p}-text"),
            ))
            .child(self.question_note(note))
            .child(div().flex().flex_col().children(items))
            .children(
                self.leaving_space_reason(panel)
                    .map(|field| self.render_reason(field)),
            )
            .child(self.answers(p, &id, answers.into_iter().flatten().collect(), &[]))
        });
        let editing = self
            .browsers
            .get(&context)
            .and_then(|ui| ui.edit.as_ref())
            .map(|e| {
                let editor = e.snap().account.and_then(|n| self.accounts.get(n - 1));
                let prompt =
                    Text::new(|reader| e.prompt(&space_name, editor.map(|a| a.name(reader))));
                let id = format!("{base}.edit");
                let (ready, others) = e.offers();
                let go = match e.kind {
                    EditKind::Add { chosen: None } => "Choose the room",
                    EditKind::Add { chosen: Some(_) } => "Add",
                    EditKind::Remove { .. } => "Remove",
                };
                let answers = [
                    ready.then(|| Answer::module("go", go, true, "spaces::ConfirmEdit", cx)),
                    others.then(|| {
                        Answer::module("other", "Other account", false, "spaces::NextEditor", cx)
                    }),
                    Some(Answer::module(
                        "cancel",
                        "Cancel",
                        false,
                        "spaces::CancelEdit",
                        cx,
                    )),
                ];
                self.question(Role::AlertDialog, &id, prompt.label)
                    .child(super::navigator_view::id_wrap(
                        &prompt.drawn,
                        editor
                            .and_then(crate::accounts::AccountModel::drawn_id)
                            .as_slice(),
                        &format!("sbedit-{p}-text"),
                    ))
                    .children(e.home().map(|on| self.home_box(p, on)))
                    .child(self.answers(
                        p,
                        &id,
                        answers.into_iter().flatten().flatten().collect(),
                        &[],
                    ))
            });
        let more = match paging {
            "more" => Some("Load more"),
            "failed" => Some("Try again"),
            _ => None,
        };
        let more =
            more.and_then(|text| Answer::module("more", text, false, "spaces::LoadMore", cx));
        div()
            .id(SharedString::from(format!("space-browser-{p}")))
            .role(Role::Navigation)
            .aria_label(format!("Space browser, {space_name}, as {label}"))
            .flex()
            .flex_col()
            .size_full()
            .child(self.browser_header(p, (account, room), &space_name, cx))
            .child(
                scrolled(
                    format!("sbtree-{p}-scroll"),
                    div().min_h_0(),
                    div()
                        .id(SharedString::from(format!("sbtree-{p}")))
                        .role(Role::ListBox)
                        .aria_label(format!("Rooms of {space_name}, as {label}"))
                        .flex()
                        .flex_col()
                        .py(spaced(6.))
                        .children(entries),
                )
                .follow(Some(selection)),
            )
            .children(
                [question, summary, leaving, editing]
                    .into_iter()
                    .flatten()
                    .map(|asked| {
                        div()
                            .flex_none()
                            .px(scaled(12.))
                            .pb(spaced(8.))
                            .child(asked)
                    }),
            )
            .child(
                div()
                    .id(SharedString::from(format!("sbpaging-{p}")))
                    .role(Role::Status)
                    .aria_label(if footer.is_empty() {
                        SharedString::from(paging)
                    } else {
                        footer.clone().into()
                    })
                    .accessibility_id(format!("kyubi.panel.space_browser.{p}.paging"))
                    .text_color(t.text_muted)
                    .text_size(scaled(12.))
                    .flex_none()
                    .px(scaled(12.))
                    .when(more.is_some() || !footer.is_empty(), |d| d.pb(spaced(8.)))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(8.))
                    .child(footer)
                    .children(more.map(|more| self.answers(p, &base, vec![more], &[]))),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::layout::AcctRef;
    use kyubi_core::space::{
        BrowserContext, ChildLink, HeldBy, ListPaging, descendant_permit, may_ask_page,
    };
    use kyubi_matrix::account::rows::RoomKey;
    use kyubi_matrix::account::spaces::{LeaveRoom, Paging};

    use super::{
        BrowserUi, Expansion, LeaveUi, browser_keeps, chain_below, list_paging, paging_text,
    };

    /// An action of `module` whose palette entry is meant for `when`.
    fn entry(module: &'static str, when: &'static str) -> kyubi_feature_api::actions::ActionEntry {
        kyubi_feature_api::actions::ActionEntry {
            module: kyubi_feature_api::ModuleId::new(module),
            name: "test::Action",
            palette: kyubi_feature_api::actions::PaletteEntry {
                title: "Action",
                description: "An action",
                category: "Test",
                when,
            },
            install: std::rc::Rc::new(
                |element: gpui::Stateful<gpui::Div>, _: kyubi_feature_api::actions::ActionCx| {
                    element
                },
            ),
        }
    }

    /// A space browser takes every action of the spaces module, and
    /// another module's only where its `when` predicate matches the
    /// browser's key context, in any of its states; a predicate for the
    /// navigator, a timeline or the members view does not.
    #[test]
    fn a_browser_takes_the_actions_meant_for_it() {
        for context in [
            "Navigation SpaceBrowser",
            "Navigation SpaceBrowser previewing",
            "Navigation SpaceBrowser leaving",
        ] {
            let here = gpui::KeyContext::parse(context).unwrap();
            assert!(browser_keeps(&entry("spaces", "Navigator"), &here));
            assert!(browser_keeps(&entry("kyubi_test", "SpaceBrowser"), &here));
            assert!(browser_keeps(
                &entry("kyubi_test", "Timeline || Navigation"),
                &here
            ));
            assert!(!browser_keeps(
                &entry("reporting", "Timeline || Navigator"),
                &here
            ));
            assert!(!browser_keeps(
                &entry("reporting", "Timeline || Members"),
                &here
            ));
            assert!(!browser_keeps(
                &entry("kyubi_test", "not a predicate (("),
                &here
            ));
        }
        let leaving = gpui::KeyContext::parse("Navigation SpaceBrowser leaving").unwrap();
        let idle = gpui::KeyContext::parse("Navigation SpaceBrowser").unwrap();
        let only_leaving = entry("kyubi_test", "SpaceBrowser && leaving");
        assert!(browser_keeps(&only_leaving, &leaving));
        assert!(!browser_keeps(&only_leaving, &idle));
    }

    fn room(key: u64, is_target: bool) -> LeaveRoom {
        LeaveRoom {
            room: RoomKey(key),
            name: format!("room {key}"),
            is_space: is_target,
            is_target,
            last_owner: false,
        }
    }

    /// The leave question starts with the space alone chosen; a room can
    /// be chosen and unchosen, the space never; and only the chosen rooms
    /// but the space are sent, as the space is always left.
    #[test]
    fn the_leave_question_keeps_the_space_chosen() {
        let mut leave = LeaveUi::listing(vec![room(1, false), room(2, false), room(9, true)]);
        assert_eq!(leave.chosen, [false, false, true]);
        assert_eq!(leave.to_leave(), Vec::<RoomKey>::new());
        assert!(leave.toggle(), "the first room");
        leave.cursor = 2;
        assert!(!leave.toggle(), "the space stays chosen");
        assert_eq!(leave.chosen, [true, false, true]);
        assert_eq!(leave.to_leave(), [RoomKey(1)]);
        leave.cursor = 0;
        assert!(leave.toggle());
        assert_eq!(leave.to_leave(), Vec::<RoomKey>::new());
        leave.cursor = 7;
        assert!(!leave.toggle(), "no room there");
    }

    /// A browser's key context names the question that waits, the leave
    /// question first.
    #[test]
    fn the_key_context_names_what_waits() {
        let mut ui = BrowserUi {
            account: 0,
            space: 1,
            room: None,
            handle: None,
            name: String::new(),
            rows: eyeball_im::Vector::new(),
            paging: Paging::Idle { end: false },
            waiting: 0,
            selection: 0,
            confirm: None,
            preview: None,
            leave: None,
            edit: None,
            expanded: Vec::new(),
        };
        assert_eq!(ui.key_context(), "Navigation SpaceBrowser");
        ui.confirm = Some(RoomKey(3));
        assert_eq!(ui.key_context(), "Navigation SpaceBrowser confirming");
        ui.leave = Some(LeaveUi::default());
        assert_eq!(ui.key_context(), "Navigation SpaceBrowser leaving");
    }

    fn browser() -> BrowserUi {
        BrowserUi {
            account: 0,
            space: 1,
            room: None,
            handle: None,
            name: String::new(),
            rows: eyeball_im::Vector::new(),
            paging: Paging::Idle { end: false },
            waiting: 0,
            selection: 0,
            confirm: None,
            preview: None,
            leave: None,
            edit: None,
            expanded: Vec::new(),
        }
    }

    fn expansion(browser: u64, parent: Option<u64>, room: u64, chain: Vec<ChildLink>) -> Expansion {
        Expansion {
            browser,
            parent,
            room: RoomKey(room),
            space: browser + 1,
            account: 0,
            chain,
            rows: eyeball_im::Vector::new(),
            paging: Paging::Idle { end: false },
            waiting: 0,
        }
    }

    /// What stands below the rows says what is going on, for the browser's own
    /// list and for a subspace shown in place.
    #[test]
    fn the_footer_says_what_is_still_to_come() {
        let (idle, end) = (Paging::Idle { end: false }, Paging::Idle { end: true });
        for (paging, waiting, text) in [
            (Paging::Loading, 0, "Asking the homeserver…"),
            (Paging::Loading, 1, "Loading 1 more room…"),
            (Paging::Loading, 5, "Loading 5 more rooms…"),
            (Paging::Failed, 0, "Loading failed."),
            (
                Paging::Failed,
                2,
                "Loading failed. 2 more rooms could not be read.",
            ),
            (idle, 3, "3 more rooms"),
            (idle, 0, ""),
            (end, 0, ""),
        ] {
            assert_eq!(paging_text(paging, waiting, false), text);
        }
        let mut ui = browser();
        ui.paging = end;
        let mut under = expansion(3, None, 5, Vec::new());
        under.paging = Paging::Loading;
        ui.expanded.push(under);
        assert_eq!(ui.footer(), "Loading…");
        ui.expanded[0].waiting = 4;
        assert_eq!(ui.footer(), "Loading 4 more rooms…");
        ui.paging = Paging::Failed;
        assert_eq!(ui.footer(), "Loading failed.");
        ui.paging = end;
        ui.expanded[0].paging = end;
        assert_eq!(ui.footer(), "");
    }

    /// The chain the browser records for a subspace two levels down leads
    /// from the panel's space through pages of the panel's account, so the
    /// core grants each level a page (SH-5); a link another account's page
    /// listed, or another account asking, gets none (SH-6).
    #[test]
    fn a_subspace_pages_only_through_the_panels_own_listing() {
        let one = AcctRef::new(1);
        let panel = Some(BrowserContext {
            account: one,
            space: 1,
        });
        // Account index 0 is `AcctRef` 1. A subspace (interned 11) listed
        // by the panel's space, and one under it (interned 21).
        let first = chain_below(1, &[], 0, 11).expect("a chain");
        assert!(descendant_permit(panel, one, 11, &first).is_some());
        let second = chain_below(11, &first, 0, 21).expect("a chain");
        assert!(descendant_permit(panel, one, 21, &second).is_some());
        // The same subspace as the second account's page listed it.
        let theirs = chain_below(11, &first, 1, 21).expect("a chain");
        assert!(descendant_permit(panel, one, 21, &theirs).is_none());
        assert!(descendant_permit(panel, AcctRef::new(2), 11, &first).is_none());
        // The chain names the subspace it leads to, and no other.
        assert!(descendant_permit(panel, one, 21, &first).is_none());
        assert!(descendant_permit(None, one, 11, &first).is_none());
    }

    /// A join goes through the list of the first row that names the room,
    /// and through none when no row does (SH-10); a page is asked only of
    /// a list that has more and is not loading (SH-9).
    #[test]
    fn a_join_goes_through_the_list_that_holds_the_room() {
        let ui = browser();
        assert_eq!(ui.list_of(RoomKey(5)), HeldBy::Nothing);
        for (paging, asks) in [
            (Paging::Idle { end: false }, true),
            (Paging::Failed, true),
            (Paging::Loading, false),
            (Paging::Idle { end: true }, false),
        ] {
            assert_eq!(may_ask_page(list_paging(paging)), asks, "{paging:?}");
        }
        assert_eq!(
            list_paging(Paging::Idle { end: true }),
            ListPaging::Idle { end: true }
        );
    }

    /// Collapsing an expansion drops every expansion under it and nothing
    /// else, and names them all for their actors to close.
    #[test]
    fn collapsing_drops_what_is_under_it() {
        let mut ui = browser();
        ui.expanded = vec![
            expansion(10, None, 5, Vec::new()),
            expansion(20, Some(10), 6, Vec::new()),
            expansion(30, Some(20), 7, Vec::new()),
            expansion(40, None, 8, Vec::new()),
        ];
        let mut gone = ui.collapse(10);
        gone.sort_unstable();
        assert_eq!(gone, [10, 20, 30]);
        let left: Vec<u64> = ui.expanded.iter().map(|e| e.browser).collect();
        assert_eq!(left, [40]);
        assert!(ui.expansion_at(None, RoomKey(8)).is_some());
        assert!(ui.expansion_at(None, RoomKey(5)).is_none());
    }
}
