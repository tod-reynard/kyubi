// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Context menus
//! ([D161](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Context menus](../../../../docs/ui-and-keyboard.md#context-menus)).
//!
//! A right click on a message, a room, a space's tab, an account, a panel's
//! tab, a member or a dock dispatches `context_menu::Open` with that
//! subject and the pointer's place; `shift-f10` and the menu key dispatch
//! it with neither, for what is selected. The menu lists actions that a key
//! or the palette also reaches, each with its key, and holds no rule of its
//! own: an entry dispatches its action, and what the action may do is
//! decided where it always is.
//!
//! Most of those actions act on what is selected or focused, and a sync may
//! move or remove a row while the menu is open. So the menu keeps its
//! subject by the interned keys the select actions use, and selects it again
//! before the action runs ([`Workspace::choose`]). A subject that is gone
//! stops the action.

use gpui::{
    Action, AnyElement, AnyWindowHandle, App, AppContext as _, Context, FocusHandle, FontWeight,
    InteractiveElement, IntoElement, MouseButton, ParentElement as _, Pixels, Point, Render, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Subscription,
    WeakEntity, Window, div, point, prelude::FluentBuilder as _, px,
};
use gpui_base::ElementExt as _;
use kyubi_core::changes::Place;
use kyubi_core::completion::GridStep;
use kyubi_core::inbox::removal::rejoins;
use kyubi_core::layout::{NodeView, PanelId, Region, Visibility};
use kyubi_core::levels::everyone::RoomMentions;
use kyubi_core::moderation::Act;
use kyubi_core::quick_reactions::{MenuPlace, menu_start, menu_step};
use kyubi_core::replied::ReplyBell;
use kyubi_core::room_sidebar::SidebarList;
use kyubi_core::thread_rules;
use kyubi_core::ticks::MenuBy;
use kyubi_matrix::account::actor::Tab;
use kyubi_matrix::account::rows::{
    FileKind, Membership, QuoteShown, RoomKey, RowContent, RowKey, TimelineRow,
};
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_settings::groups::{AccountRail, RoomSort};

use self::actions::{At, Subject};
use super::account_page::actions as account_actions;
use super::buttons::actions::PressButton;
use super::changes::actions::ToggleFold;
use super::forward::actions::Forward;
use super::inbox::Line;
use super::members::MemberAct;
use super::membership::actions as membership;
use super::menu_window::Lift;
use super::message_edit::actions as edits;
use super::message_ticks::Taken;
use super::message_ticks::actions as marks;
use super::messages_at::MessagesAt;
use super::motions::actions::PlayImage;
use super::navigator::tab_key;
use super::network_map::actions::{ShowPerson, ShowRoom};
use super::pointed::{Thing, pointed};
use super::put_out::join_words;
use super::quiet::actions as quiet_actions;
use super::rails::OnRail;
use super::rich_rows::actions::ToggleDetails;
use super::status_bar::actions::Part;
use super::threads::wants_reading;
use super::timeline_view::{SHOW_THREADS, THREADS};
use super::unsent::actions as unsent;
use super::{PanelKind, Workspace, node_name, region_name};
use crate::a11y::{self, Pressable as _, Pressables};
use crate::accounts::{self, Text, navigator};
use crate::actions::{self as workspace_actions, RegionArg, Side, panel};
use crate::features::{self, PaletteOffer};
use crate::notify::actions::{RowArg, Select};
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, Tokens, fonts, scaled, shape::Depth as _, spaced,
};
use crate::views::ViewKind;
use crate::workspace::quick_reactions::{self, Quick};

/// Copies the message of a menu as `timeline::CopyText` does, plain.
const COPY_PLAIN: accounts::CopyPlain = accounts::CopyPlain { message: true };

/// The context menu's actions (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold integers, strings and enums"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    use crate::actions::Side;
    use crate::notify::actions::RowArg;

    /// What a menu is of. Each is named as the actions that select it name
    /// it, and by nothing of Matrix.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum Subject {
        /// A message of a timeline panel.
        Row {
            /// The timeline panel's number.
            panel: u64,
            /// The row's interned key, as in its `.row.<k>` ID.
            row: u64,
        },
        /// A room or a subspace of the navigator.
        Room {
            /// The entry's interned (account, room) key, as in its
            /// `.entry.<k>` ID.
            entry: u64,
            /// The subspace it stands under, by its interned key.
            #[serde(default)]
            under: Option<u64>,
        },
        /// A tab of the navigator's strip of spaces.
        Space {
            /// The account whose strip it is, by its number (its `acct:<n>`).
            account: usize,
            /// `outside`, `direct` or the space's interned key, as in its
            /// `.tab.<k>` ID.
            tab: String,
        },
        /// The navigator's button for the order of its rooms.
        RoomOrder {
            /// The navigator's panel number.
            panel: u64,
        },
        /// The navigator's button that shows the open room.
        OpenRoom {
            /// The navigator's panel number.
            panel: u64,
        },
        /// An account of the navigator's rail.
        Account {
            /// Its number (its `acct:<n>`).
            account: usize,
        },
        /// An open panel, by its tab, its header or its row under *On
        /// screen*.
        Panel {
            /// The panel's number.
            panel: u64,
        },
        /// The tabs of a group, each of which it goes to (D962).
        Tabs {
            /// The number of any panel of the group.
            panel: u64,
        },
        /// A member of a members view or of a timeline's member sidebar.
        Member {
            /// The panel's number.
            panel: u64,
            /// The member's interned key, as in their `.member.<k>` ID.
            member: u64,
        },
        /// A thread of a thread list, in a panel of its own or at a
        /// timeline's side.
        Thread {
            /// The panel's number.
            panel: u64,
            /// The thread's interned key, as in its `.entry.<k>` ID.
            thread: u64,
        },
        /// A row of the inbox: a room's, or a message's under it.
        Inbox {
            /// The room's interned (account, room) key, as in its
            /// `.room.<k>` ID.
            #[serde(default)]
            room: Option<u64>,
            /// The message's number, as in its `.message.<n>` ID.
            #[serde(default)]
            message: Option<u64>,
            /// Who asks to join the room, by their interned key.
            #[serde(default)]
            user: Option<u64>,
            /// A line that is of no one room, other than that of the bans.
            #[serde(default)]
            row: Option<RowArg>,
        },
        /// A row of the background tasks: a task's, or one of its steps'.
        Task {
            /// The task's number, as in its `.task.<n>` ID.
            task: u64,
            /// The step's place, from 0, as in its `.step.<n>` ID.
            #[serde(default)]
            step: Option<usize>,
        },
        /// The composer of a timeline or a thread panel.
        Composer {
            /// The panel's number.
            panel: u64,
        },
        /// A dock.
        Dock {
            /// Which.
            side: Side,
        },
        /// A profile (D240).
        Profile {
            /// Its name; none for the one shown.
            #[serde(default)]
            name: Option<String>,
        },
        /// The records of a log panel.
        Log {
            /// The panel's number.
            panel: u64,
            /// The record under the pointer, by its number.
            #[serde(default)]
            record: Option<u64>,
        },
        /// The status bar.
        StatusBar,
        /// Kyubi as a whole, by the mark in the window bar (D810).
        App,
    }

    /// A place in the window, in pixels from its top left corner.
    #[derive(Clone, Copy, PartialEq, Debug, Deserialize, JsonSchema)]
    pub struct At {
        /// From the left.
        pub x: f32,
        /// From the top.
        pub y: f32,
    }

    /// Open the menu of what is selected: the actions that exist for it.
    /// What a right click does for what lies under it.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = context_menu)]
    pub struct Open {
        /// What the menu is of; what is selected in the focused panel when
        /// absent, or the panel where it selects nothing.
        #[serde(default)]
        pub on: Option<Subject>,
        /// Where the menu opens; at its subject when absent.
        #[serde(default)]
        pub at: Option<At>,
    }

    gpui::actions!(
        context_menu,
        [
            /// Select the next entry of the open context menu.
            SelectNext,
            /// Select the previous entry of the open context menu.
            SelectPrev,
            /// Select the quick reaction to the left in a message's menu.
            SelectLeft,
            /// Select the quick reaction to the right in a message's menu.
            SelectRight,
            /// Run the selected entry of the open context menu.
            Confirm,
            /// Close the context menu and do nothing.
            Close,
        ]
    );
}

/// The key context of an open menu.
pub(super) const CONTEXT: &str = "ContextMenu";
/// The least and the greatest width of a menu, in pixels.
const WIDTH: (f32, f32) = (200., 360.);
/// How far a menu stays from the window's edges.
const MARGIN: f32 = 8.;
/// How far into its subject a menu opened by a key stands.
const INSET: f32 = 24.;

/// The feature modules' actions a menu offers, where their module does.
const THREAD: &str = "threads::Open";
pub(super) const PIN: &str = "pins::Pin";
pub(super) const UNPIN: &str = "pins::Unpin";
pub(super) const REPORT_EVENT: &str = "reporting::ReportEvent";
pub(super) const REPORT_USER: &str = "reporting::ReportUser";
const BROWSE_SPACE: &str = "spaces::OpenBrowser";
const BROADCAST: &str = "broadcast::Open";

const REPORT_ROOM: &str = "reporting::ReportRoom";
const POLL: &str = "polls::Create";
/// The reporting module's ID.
const REPORTING: &str = "reporting";

/// The mark in the window bar, whose click opens the menu of Kyubi as a
/// whole.
pub(super) const APP_MENU: &str = "kyubi.bar.menu";

/// The way back from a space's own order (D450).
const USUAL_ORDER: &str = "Use the usual order";
/// To a room's, a space's or a person's node of the map.
const SHOW_IN_MAP: &str = "Show in network map";
/// Takes a space off the space rail (D940).
const UNPIN_SPACE: &str = "Unpin from the space rail";
/// Ticks every room in a space, or takes their ticks off.
const SELECT_ROOMS: &str = "Select the rooms in this space";

/// One entry of a menu.
struct Item {
    /// Names it in its accessibility ID, `kyubi.menu.item.<id>`.
    id: &'static str,
    /// Its place among several entries of one `id`, from 1.
    place: Option<usize>,
    /// What it says, as drawn and in its label.
    label: Text,
    /// What it does; none for a line that only says something.
    action: Option<Box<dyn Action>>,
    /// Whether the action acts on what is selected or focused, so that the
    /// subject is chosen again before it runs. Otherwise the action names
    /// its object itself.
    on_chosen: bool,
    /// Whether a line stands above it.
    starts_group: bool,
    /// The tab it goes to, in the menu of a group's tabs.
    tab: Option<TabEntry>,
}

/// What an entry of the menu of a group's tabs shows of its tab.
#[derive(Clone, Copy)]
struct TabEntry {
    panel: PanelId,
    /// Whether the group shows it.
    shown: bool,
    /// Whether the group's tabs are of more than one account.
    mixed: bool,
}

/// The entries of a menu as they are gathered.
#[derive(Default)]
struct Items {
    all: Vec<Item>,
    /// Whether the next entry starts a group.
    line: bool,
}

impl Item {
    /// Its name among the menu's entries, the end of its ID: `id`, with its
    /// place among several of one, and in the menu of a group's tabs, whose
    /// entries share one, with the panel's number.
    fn name(&self) -> String {
        match (self.place, self.tab) {
            (Some(place), _) => format!("{}_{place}", self.id),
            (None, Some(tab)) => format!("{}.{}", self.id, tab.panel.raw()),
            (None, None) => self.id.to_owned(),
        }
    }
}

impl Items {
    fn push(
        &mut self,
        id: &'static str,
        label: impl Into<SharedString>,
        action: Box<dyn Action>,
        on: bool,
    ) {
        self.add(id, &label.into(), Some(action), on);
    }

    /// A line that says something and does nothing.
    fn says(&mut self, id: &'static str, label: impl Into<SharedString>) {
        self.add(id, &label.into(), None, false);
    }

    fn add(
        &mut self,
        id: &'static str,
        label: &SharedString,
        action: Option<Box<dyn Action>>,
        on: bool,
    ) {
        self.all.push(Item {
            id,
            place: None,
            label: Text::from(label.to_string()),
            action,
            on_chosen: on,
            starts_group: std::mem::take(&mut self.line) && !self.all.is_empty(),
            tab: None,
        });
    }

    /// An action on the menu's subject once that is chosen.
    fn on_chosen(&mut self, id: &'static str, label: impl Into<SharedString>, action: impl Action) {
        self.push(id, label, Box::new(action), true);
    }

    /// The `buttons` that a bot put under the menu's message (D921): what
    /// presses each, and what it is called.
    fn buttons(&mut self, buttons: Vec<(PressButton, Text)>) {
        for (at, (press, name)) in buttons.into_iter().enumerate() {
            self.push("button", "", Box::new(press), true);
            if let Some(item) = self.all.last_mut() {
                item.place = Some(at + 1);
                item.label = Text {
                    drawn: format!("Press “{}”", name.drawn),
                    label: format!("Press “{}”", name.label),
                };
            }
        }
    }

    /// The words that a misspelled one may have been meant to be (D1386).
    fn suggestions(&mut self, suggestions: &[String]) {
        for (at, word) in suggestions.iter().enumerate() {
            let place = at + 1;
            let action = accounts::composer::UseSuggestion { place };
            self.push("suggestion", word.clone(), Box::new(action), true);
            if let Some(item) = self.all.last_mut() {
                item.place = Some(place);
            }
        }
        if suggestions.is_empty() {
            self.says("no_suggestions", "No suggestions");
        }
    }

    /// An action that names its object itself.
    fn named(&mut self, id: &'static str, label: &'static str, action: impl Action) {
        self.push(id, label, Box::new(action), false);
    }

    /// A feature module's action on the chosen subject, where the palette
    /// would list it too: its module is active and answers it from the
    /// focused panel.
    fn module(
        &mut self,
        id: &'static str,
        label: impl Into<SharedString>,
        name: &str,
        window: &Window,
        cx: &App,
    ) {
        if let PaletteOffer::Module { .. } = features::palette_offer(name, window, cx)
            && let Ok(action) = cx.build_action(name, None)
        {
            self.push(id, label, action, true);
        }
    }

    /// What follows stands apart from what came before.
    fn line(&mut self) {
        self.line = true;
    }
}

/// The side of the window a dock is on, as an action names it.
pub(super) const fn side_of(dock: Region) -> Option<Side> {
    match dock {
        Region::Left => Some(Side::Left),
        Region::Right => Some(Side::Right),
        Region::Bottom => Some(Side::Bottom),
        Region::Centre => None,
    }
}

/// Opens the menu of a subject on a right click.
pub(super) trait HasMenu: InteractiveElement + Sized {
    /// A right click opens the menu of `subject` at the pointer.
    fn menu_of(self, subject: Subject) -> Self {
        self.on_mouse_down(MouseButton::Right, move |event, window, cx| {
            // The innermost subject under the pointer is meant.
            cx.stop_propagation();
            let at = At {
                x: event.position.x.into(),
                y: event.position.y.into(),
            };
            let open = actions::Open {
                on: Some(subject.clone()),
                at: Some(at),
            };
            window.dispatch_action(Box::new(open), cx);
        })
    }
}

impl<E: InteractiveElement> HasMenu for E {}

/// A quick reaction of a message's menu.
struct QuickCell {
    /// The end of its accessibility ID.
    id: String,
    quick: Quick,
    /// Whether the account sent it, so that a press takes it back.
    own: bool,
}

/// The open context menu.
pub(super) struct ContextMenu {
    pub(super) workspace: WeakEntity<Workspace>,
    subject: Subject,
    /// The panel and the row's key where the menu is about its row alone,
    /// whatever else is ticked.
    alone: Option<(u64, u64)>,
    /// Whether it is about what is ticked.
    ticked: bool,
    label: &'static str,
    /// The quick reactions above the entries of a message's menu, and where
    /// they are sent (D515).
    quick: Option<(MessagesAt, Vec<QuickCell>)>,
    /// The selected one of them. Then `selected` is the first entry.
    quick_at: Option<usize>,
    items: Vec<Item>,
    selected: usize,
    /// What it points at.
    at: Thing,
    tokens: Tokens,
    focus: FocusHandle,
    /// What had the focus when the menu opened, and gets it back.
    back: Option<FocusHandle>,
    /// How far a menu taller than the window is scrolled.
    scroll: ScrollHandle,
    /// The window it is of.
    pub(super) home: AnyWindowHandle,
    /// Where it is drawn (D1225).
    pub(super) lift: Lift,
    /// How large a letter is in the window it is of.
    pub(super) rem: Pixels,
    /// The keys of its entries, as the window it is of has them.
    keys: Vec<Option<SharedString>>,
    _watching: Vec<Subscription>,
}

/// The row a menu of the inbox is of where it names no room and no message:
/// the one that is named, or else the folded line of bans.
fn inbox_row(
    room: Option<u64>,
    message: Option<u64>,
    user: Option<u64>,
    row: Option<RowArg>,
) -> Select {
    Select {
        room,
        message,
        row: (room.is_none() && message.is_none()).then(|| row.unwrap_or(RowArg::Bans)),
        user,
    }
}

impl Workspace {
    /// What the menu of a composer offers for spelling: for the misspelled
    /// word it is of, and the way to the user's own words where there are
    /// any. A language that is set and cannot be checked is named.
    fn spelling_items(&self, items: &mut Items, panel: u64, cx: &App) {
        let suggestions = self.suggestions_for_menu(panel);
        if let Some(suggestions) = suggestions {
            items.suggestions(suggestions);
            items.line();
            let add = accounts::composer::AddToDictionary;
            items.on_chosen("add_to_dictionary", "Add to your dictionary", add);
        }
        if suggestions.is_some() || self.has_own_words() {
            let list = accounts::composer::OpenDictionary;
            items.on_chosen("dictionary", "Your dictionary\u{2026}", list);
        }
        for lacking in self.languages_lacking(panel, cx) {
            items.says("no_dictionary", lacking);
        }
        items.line();
    }

    /// `context_menu::Open`: opens the menu of `on`, or of what is selected,
    /// at `at`, or at its subject. What the menu is of is selected first, as
    /// a click on it selects it, where a menu's actions act on a selection.
    pub(super) fn open_menu(
        &mut self,
        open: &actions::Open,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.forget_spelling_wish();
        if let Some(Subject::Composer { panel }) = &open.on {
            self.open_composer_menu(*panel, open.clone(), window, cx);
        } else {
            self.show_menu(open, window, cx);
        }
    }

    /// Opens the menu of `open` with what is known now.
    pub(super) fn show_menu(
        &mut self,
        open: &actions::Open,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.viewer_covers(cx) {
            return;
        }
        self.leave_overlay(window, cx);
        let subject = open.on.clone().unwrap_or_else(|| self.selected_subject());
        // A panel's tab, an account, a space's tab and a dock are shown by a
        // click, which the menu is not.
        let selects = matches!(
            subject,
            Subject::Row { .. }
                | Subject::Room { .. }
                | Subject::Member { .. }
                | Subject::Thread { .. }
                | Subject::Inbox { .. }
                | Subject::Task { .. }
        );
        // One opened with the pointer is about the row under it, unless that
        // is ticked (D1010). A key's takes what the key of an act would.
        let by = if open.on.is_some() {
            MenuBy::Pointer
        } else {
            MenuBy::Key
        };
        if selects && !self.choose(&subject, window, cx) {
            return;
        }
        let alone = self.menu_alone(&subject, by);
        let ticked = self.menu_on_ticks(&subject, alone);
        if let Some((account, room)) = self.room_acted_on() {
            // For the next menu; this one offers by the last answer.
            self.read_rights(account, room, cx);
        }
        let (label, items) = self.about_alone(alone, |this| this.menu_items(&subject, window, cx));
        let quick = self.about_alone(alone, |this| this.menu_reactions(&subject, &items, cx));
        let entries = items.iter().filter(|item| item.action.is_some()).count();
        let start = menu_start(quick.as_ref().map_or(0, |(_, q)| q.len()), entries);
        let first = items.iter().position(|item| item.action.is_some());
        let Some(selected) = first else {
            self.status = Some("Refused: there is nothing to do with that".into());
            cx.notify();
            return;
        };
        // Among a group's tabs, the one that it shows.
        let shown = items
            .iter()
            .position(|item| item.tab.is_some_and(|tab| tab.shown));
        let selected = shown.unwrap_or(selected);
        let at = open.at.map_or_else(
            || self.menu_place(&subject, None, window, cx),
            |at| self.menu_place(&subject, Some(point(px(at.x), px(at.y))), window, cx),
        );
        let workspace = cx.entity().downgrade();
        let tokens = self.tokens.clone();
        let lift = if self.lifts_menus(cx) {
            Lift::Wanted
        } else {
            Lift::Within
        };
        let menu = cx.new(|cx| {
            let focus = cx.focus_handle();
            // A menu that lost the keys, to the palette or a dialog, is over.
            let blur = cx.on_blur(&focus, window, |this: &mut ContextMenu, _, cx| {
                let menu = cx.entity_id();
                let _gone = this.workspace.update(cx, |w, cx| {
                    if w.menu.as_ref().is_some_and(|m| m.entity_id() == menu) {
                        w.menu = None;
                        cx.notify();
                    }
                });
            });
            let mut watching = vec![blur];
            if matches!(lift, Lift::Wanted) {
                // It would lie over the other program, or over the place where
                // the window was.
                watching.push(cx.observe_window_activation(window, |this, window, cx| {
                    if !window.is_window_active() && !this.is_pointed_outside(cx) {
                        this.close(window, cx);
                    }
                }));
                watching.push(cx.observe_window_bounds(window, ContextMenu::close));
            }
            let menu = ContextMenu {
                workspace,
                subject,
                alone,
                ticked,
                label,
                quick,
                quick_at: match start {
                    MenuPlace::Quick(ix) => Some(ix),
                    MenuPlace::Entry(_) => None,
                },
                items,
                selected,
                at,
                tokens,
                back: window.focused(cx),
                focus,
                scroll: ScrollHandle::new(),
                home: window.window_handle(),
                lift,
                rem: window.rem_size(),
                keys: Vec::new(),
                _watching: watching,
            };
            menu.show_selected();
            menu
        });
        let focus = menu.read(cx).focus.clone();
        window.focus(&focus, cx);
        self.menu = Some(menu);
        cx.notify();
    }

    /// Closes an open menu or dialog of the window for the one that takes its place:
    /// the focus is to come back to where it was before either.
    pub(super) fn leave_overlay(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let menu = self.menu.take().and_then(|m| m.read(cx).back.clone());
        let dialog = self.quiet.dialog.take();
        let dialog = dialog.and_then(|d| d.read(cx).back());
        let reports = self.freeze_reports.take();
        let reports = reports.and_then(|r| r.read(cx).back());
        if let Some(back) = menu.or(dialog).or(reports) {
            window.focus(&back, cx);
        }
    }

    /// What a menu that `by` opened on `subject` is about alone, whatever is
    /// ticked: the panel and the row's key.
    fn menu_alone(&self, subject: &Subject, by: MenuBy) -> Option<(u64, u64)> {
        match subject {
            Subject::Member { panel, member } => self
                .menu_is_alone(*panel, *member, by)
                .then_some((*panel, *member)),
            Subject::Row { panel, row } => self
                .message_menu_is_alone(*panel, *row, by)
                .then_some((*panel, *row)),
            Subject::Room { entry, under } => {
                let panel = self.layout.find(ViewKind::Navigator.key())?;
                let room = self.entry_menu_alone(*entry, *under, by)?;
                Some((panel.raw(), room.0))
            }
            _ => None,
        }
    }

    /// Whether a menu on `subject`, about its row `alone` or not, is about
    /// what is ticked.
    fn menu_on_ticks(&self, subject: &Subject, alone: Option<(u64, u64)>) -> bool {
        alone.is_none()
            && match subject {
                Subject::Member { panel, .. } => self.members_ticked(*panel),
                Subject::Row { panel, .. } => self.messages_ticked(*panel),
                Subject::Room { .. } => self.entries_ticked(),
                _ => false,
            }
    }

    /// What the focused panel has selected, or the panel.
    fn selected_subject(&self) -> Subject {
        let focused = self.layout.focused_panel();
        let p = focused.raw();
        let panel = Subject::Panel { panel: p };
        let member = || {
            self.members_selected(p).map(|member| Subject::Member {
                panel: p,
                member: member.0,
            })
        };
        let thread = || {
            let thread = self.threads.selected_entry(p)?.0;
            Some(Subject::Thread { panel: p, thread })
        };
        match self.panel_kind(focused) {
            PanelKind::View(ViewKind::Navigator) => self.selected_place().unwrap_or(panel),
            PanelKind::View(ViewKind::Notifications) => self.selected_in_inbox().unwrap_or(panel),
            PanelKind::View(ViewKind::Tasks) => {
                self.tasks
                    .selected_row()
                    .map_or(panel, |row| Subject::Task {
                        task: row.task,
                        step: row.step,
                    })
            }
            PanelKind::Timeline(..) if self.active_list(p) == Some(SidebarList::Members) => {
                member().unwrap_or(panel)
            }
            PanelKind::Timeline(..) if self.active_list(p) == Some(SidebarList::Threads) => {
                thread().unwrap_or(panel)
            }
            PanelKind::ThreadList(..) => thread().unwrap_or(panel),
            PanelKind::Timeline(..) => self
                .timeline_ui
                .get(&p)
                .and_then(|ui| ui.selected)
                .map(|row| row.0)
                .or_else(|| self.first_ticked(p))
                .map_or(panel, |row| Subject::Row { panel: p, row }),
            PanelKind::Members(..) => member().unwrap_or(panel),
            PanelKind::Thread(..) => {
                self.threads
                    .selected_row(p)
                    .map_or(panel, |row| Subject::Row {
                        panel: p,
                        row: row.0,
                    })
            }
            _ => panel,
        }
    }

    /// The inbox's selected row.
    fn selected_in_inbox(&self) -> Option<Subject> {
        Some(match self.inbox_line()? {
            Line::Room { at, .. }
            | Line::More { at, .. }
            | Line::Older { at, .. }
            | Line::Ban { at, .. } => Subject::Inbox {
                room: self.interned_context(at.0, at.1),
                message: None,
                user: None,
                row: None,
            },
            Line::Request { at, user, .. } => Subject::Inbox {
                room: self.interned_context(at.0, at.1),
                message: None,
                user: Some(user.0),
                row: None,
            },
            Line::Note { event, .. } => Subject::Inbox {
                room: None,
                message: Some(event),
                user: None,
                row: None,
            },
            Line::Bans { .. } | Line::Unchecked { .. } => Subject::Inbox {
                room: None,
                message: None,
                user: None,
                row: matches!(self.inbox_line(), Some(Line::Unchecked { .. }))
                    .then_some(RowArg::Unchecked),
            },
        })
    }

    /// The navigator's selected entry, or the space it shows where that has
    /// none.
    fn selected_place(&self) -> Option<Subject> {
        let account = self.nav.account;
        let key = |room| self.interned_context(account, room);
        if let Some(row) = self.nav_rows().get(self.nav.selection) {
            return key(row.room).map(|entry| Subject::Room {
                entry,
                under: row.parent.and_then(key),
            });
        }
        self.accounts.get(account).map(|_| Subject::Space {
            account: account + 1,
            tab: tab_key(self.nav.tab),
        })
    }

    /// Selects or shows `subject`, as a click on it does, so that the
    /// actions on what is selected or focused act on it. False, with the
    /// reason in the status line, when it is gone.
    fn choose(
        &mut self,
        subject: &Subject,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        self.status = None;
        match subject {
            Subject::Row { panel, row } => {
                self.activate_sidebar(*panel, false);
                self.activate_panel(*panel, window, cx);
                if self.status.is_none() {
                    match self.panel_kind(self.layout.focused_panel()) {
                        PanelKind::Thread(..) => self.select_thread_row(*row, cx),
                        _ => self.select_row(*row, cx),
                    }
                }
            }
            Subject::Room { entry, under } => {
                self.focus_navigator(window, cx);
                if self.status.is_none() {
                    let _listed = self.select_entry(*entry, *under, cx);
                }
            }
            Subject::Space { account, tab } => {
                if self.nav.account + 1 == *account {
                    self.focus_navigator(window, cx);
                    if self.status.is_none() {
                        self.show_tab(tab, cx);
                    }
                } else {
                    self.status = Some("Refused: the navigator shows another account".into());
                }
            }
            Subject::Panel { panel } => self.activate_panel(*panel, window, cx),
            Subject::Member { panel, member } => {
                self.activate_sidebar(*panel, true);
                self.activate_panel(*panel, window, cx);
                if self.status.is_none() {
                    self.select_member(*member, cx);
                }
            }
            Subject::Thread { panel, thread } => {
                self.activate_sidebar(*panel, true);
                self.activate_panel(*panel, window, cx);
                if self.status.is_none() {
                    let _listed = self.select_thread_entry(*thread, cx);
                }
            }
            Subject::Inbox {
                room,
                message,
                user,
                row,
            } => {
                self.focus_view(ViewKind::Notifications, window, cx);
                if self.status.is_none() {
                    self.select_inbox_row(&inbox_row(*room, *message, *user, *row), cx);
                }
            }
            Subject::Task { task, step } => {
                self.focus_view(ViewKind::Tasks, window, cx);
                if self.status.is_none() {
                    self.select_task_row(*task, *step, cx);
                }
            }
            Subject::Composer { panel } => {
                self.activate_panel(*panel, window, cx);
                if self.status.is_none() {
                    self.focus_composer_of(*panel, window, cx);
                }
            }
            Subject::Log { panel, record } => {
                self.activate_panel(*panel, window, cx);
                if let Some(seq) = record
                    && self.status.is_none()
                {
                    self.keep_or_select_log(*seq, cx);
                }
            }
            // Their actions name them.
            Subject::RoomOrder { .. }
            | Subject::OpenRoom { .. }
            | Subject::Account { .. }
            | Subject::Dock { .. }
            | Subject::Profile { .. }
            | Subject::Tabs { .. }
            | Subject::StatusBar
            | Subject::App => {}
        }
        cx.notify();
        self.status.is_none()
    }

    /// Focuses the navigator, whose actions act from there.
    fn focus_navigator(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.focus_view(ViewKind::Navigator, window, cx);
    }

    /// Focuses the panel of `view`, whose actions act from there.
    fn focus_view(&mut self, view: ViewKind, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self
            .layout
            .panels()
            .into_iter()
            .find(|p| self.panel_kind(*p) == PanelKind::View(view));
        if let Some(panel) = panel {
            self.activate_panel(panel.raw(), window, cx);
        } else {
            let name = view.title().to_lowercase();
            self.status = Some(format!("Refused: the {name} is not open").into());
        }
    }

    /// The quick reactions at the top of `subject`'s menu, whose entries are
    /// `items`: where it is of a message that takes reactions.
    fn menu_reactions(
        &self,
        subject: &Subject,
        items: &[Item],
        cx: &App,
    ) -> Option<(MessagesAt, Vec<QuickCell>)> {
        let Subject::Row { panel, row } = subject else {
            return None;
        };
        let panel = self.panel_numbered(*panel)?;
        if !items.iter().any(|item| item.id == "react") || self.reads_only(panel) {
            return None;
        }
        let at = self.messages_at(panel)?;
        let row = self.row_of(at, RowKey(*row))?;
        let ticked = match self.messages_taken(panel.raw()) {
            Taken::Ticked(rows) => Some(rows),
            Taken::Selected | Taken::Nothing => None,
        };
        // Of several, what a press would take back from all (D1011).
        let own = |key: &str| match &ticked {
            Some(rows) => Self::takes_back(key, rows),
            None => row.reactions.iter().any(|r| r.own && r.key == key),
        };
        let quick = self.quick_reactions(at, std::iter::empty(), cx);
        let ids = quick_reactions::ids(&quick);
        let cells = ids.into_iter().zip(quick).map(|(id, quick)| QuickCell {
            id,
            own: own(&quick.key),
            quick,
        });
        let cells: Vec<QuickCell> = cells.collect();
        (!cells.is_empty()).then_some((at, cells))
    }

    /// The entries of `subject`'s menu, and what a screen reader calls it.
    /// None for a subject that is gone.
    fn menu_items(
        &self,
        subject: &Subject,
        window: &Window,
        cx: &App,
    ) -> (&'static str, Vec<Item>) {
        let mut items = Items::default();
        let label = match subject {
            Subject::Row { panel, row } => {
                self.row_items(&mut items, *panel, RowKey(*row), window, cx);
                "Message"
            }
            Subject::Room { entry, under } => {
                if self.room_items(&mut items, *entry, *under, cx) {
                    "Space"
                } else {
                    "Room"
                }
            }
            Subject::Space { account, tab } => {
                let show = navigator::ShowTab { tab: tab.clone() };
                items.on_chosen("show", "Show its rooms", show);
                // The pinned tabs are no space, and a space's is its key.
                if let Ok(space) = tab.parse::<u64>() {
                    let messages = navigator::OpenMessages { space: true };
                    items.on_chosen("messages", "Open its messages", messages);
                    if self.usual_order_offered(Tab::Space(RoomKey(space))) {
                        items.on_chosen("usual", USUAL_ORDER, navigator::UseUsualOrder);
                    }
                    let mark = if self.entry_is_ticked(RoomKey(space)) {
                        "Unselect"
                    } else {
                        "Select"
                    };
                    let tab = tab.clone();
                    items.on_chosen("mark", mark, navigator::MarkTab { tab });
                    items.on_chosen("mark_rooms", SELECT_ROOMS, navigator::MarkSpaceRooms);
                    items.module("browse", "Browse space", BROWSE_SPACE, window, cx);
                    items.on_chosen(
                        "members",
                        "Members",
                        super::members::actions::OpenSpaceMembers,
                    );
                    items.on_chosen("manage", "Manage space", super::manage::actions::OpenSpace);
                    items.on_chosen(
                        "invite",
                        "Invite someone…",
                        super::invites::actions::OpenSpace,
                    );
                    items.on_chosen(
                        "levels",
                        "Notifications…",
                        quiet_actions::Levels { space: true },
                    );
                    Self::settings_items(&mut items, true);
                    // These name the space by its key alone, which is another
                    // space in another account.
                    if self.nav.account + 1 == *account {
                        let show = ShowRoom { space: Some(space) };
                        items.named("map", SHOW_IN_MAP, show);
                        items.line();
                        let on_rail = OnRail::Space(RoomKey(space));
                        self.step_items(&mut items, on_rail, ["Move up", "Move down"]);
                        let unpin = navigator::UnpinSpace { space: Some(space) };
                        items.named("unpin", UNPIN_SPACE, unpin);
                    }
                    items.line();
                    items.on_chosen("leave", "Leave space", membership::LeaveSpace);
                }
                "Space"
            }
            Subject::RoomOrder { .. } => {
                self.order_items(&mut items);
                "Room order"
            }
            Subject::OpenRoom { .. } => {
                items.named("show", "Show the open room", navigator::RevealFocused);
                if self.browses_an_account() {
                    let label = if self.nav_style().follow_open_room {
                        "Stop always showing the open room"
                    } else {
                        "Always show the open room"
                    };
                    items.named("follow", label, navigator::ToggleFollow);
                }
                "Open room"
            }
            Subject::Account { account } => {
                self.account_items(&mut items, *account);
                "Account"
            }
            Subject::Panel { panel } => {
                self.panel_items(&mut items, *panel, cx);
                "Panel"
            }
            Subject::Tabs { panel } => {
                self.tab_items(&mut items, *panel);
                "Tabs"
            }
            Subject::Member { panel, member } => {
                use super::members::actions as members;
                use super::person::actions as person;
                use super::verification::actions as verification;
                // What is about one person has no place in a menu of several.
                if !self.takes_several(*panel) {
                    items.on_chosen("profile", "Show profile", person::Open::default());
                    items.on_chosen(
                        "profile_right",
                        "Show profile to the right",
                        person::OpenRight::default(),
                    );
                    items.on_chosen("map", SHOW_IN_MAP, ShowPerson);
                    items.line();
                    items.on_chosen("chat", "Open direct chat", members::OpenChat);
                    items.on_chosen("verify", "Verify", verification::RequestVerification);
                    if self.may_share_with_member(*panel) {
                        items.on_chosen(
                            "share_history",
                            "Share older messages…",
                            super::share_history::actions::Open,
                        );
                    }
                    items.line();
                }
                let acts = self.member_acts(*panel);
                if self.members_have_boxes(*panel) {
                    let label = if self.member_is_ticked(*panel, *member) {
                        "Unselect"
                    } else {
                        "Select"
                    };
                    items.on_chosen("mark", label, members::Mark);
                }
                let role = self.chosen_role(*panel).map(|role| role.exact);
                // Whoever may not change it is told it all the same.
                if let Some(role) = &role
                    && !acts.iter().any(|offer| offer.act == MemberAct::SetRole)
                {
                    items.says("role", format!("Role: {role}"));
                }
                for offer in acts {
                    let label = match &role {
                        Some(role) if offer.act == MemberAct::SetRole => {
                            format!("{} (now: {role})", offer.said())
                        }
                        _ => offer.said(),
                    };
                    items.push(offer.act.id(), label, offer.act.action(), true);
                }
                "Member"
            }
            Subject::Thread { panel, thread } => {
                self.thread_items(&mut items, *panel, ThreadKey(*thread), window, cx);
                "Thread"
            }
            Subject::Inbox {
                room,
                message,
                user,
                row,
            } => {
                self.inbox_items(&mut items, &inbox_row(*room, *message, *user, *row));
                match (room, message, user) {
                    (_, Some(_), _) => "Message",
                    (Some(_), None, Some(_)) => "Request to join",
                    (Some(_), None, None) => "Room",
                    (None, None, _) if row.is_some() => "Rooms not checked",
                    (None, None, _) => "Bans",
                }
            }
            Subject::Task { task, step } => {
                self.task_items(&mut items, *task, *step);
                if step.is_some() { "Step" } else { "Task" }
            }
            Subject::Composer { panel } => {
                self.spelling_items(&mut items, *panel, cx);
                if let Some(at) = self.messages_in(*panel) {
                    self.reply_items(&mut items, at);
                }
                let emoji = accounts::composer::PickEmoji;
                items.on_chosen("emoji", "Insert an emoji", emoji);
                let sticker = accounts::composer::PickSticker;
                items.on_chosen("sticker", "Send a sticker", sticker);
                let paste = accounts::composer::PastePlain;
                items.on_chosen("paste_plain", "Paste as plain text", paste);
                let attach = accounts::composer::Attach::default();
                items.on_chosen("attach", "Attach a file", attach);
                let timeline = self
                    .panel_numbered(*panel)
                    .is_some_and(|p| matches!(self.panel_kind(p), PanelKind::Timeline(..)));
                if timeline {
                    items.module("poll", "Create a poll", POLL, window, cx);
                }
                items.module(
                    "broadcast",
                    "Send to several rooms\u{2026}",
                    BROADCAST,
                    window,
                    cx,
                );
                "Composer"
            }
            Subject::Dock { side } => {
                self.dock_items(&mut items, *side);
                "Dock"
            }
            Subject::Profile { name } => {
                use crate::actions::profile;
                let (rename, unload, delete) = (name.clone(), name.clone(), name.clone());
                items.named("switch", "Switch profile", profile::OpenSwitcher);
                items.named(
                    "rename",
                    "Rename profile",
                    profile::Rename {
                        name: rename,
                        label: None,
                    },
                );
                items.named("new", "New profile", profile::Create { label: None });
                items.line();
                items.named("disconnect", "Disconnect", profile::Unload { name: unload });
                if self.profile_number != 0 {
                    items.named("delete", "Delete profile", profile::Delete { name: delete });
                }
                "Profile"
            }
            Subject::StatusBar => {
                for part in Part::ALL {
                    if part == Part::Shown {
                        items.line();
                    }
                    let (id, label, _) = part.words(part.is_on(&self.status_bar));
                    items.named(id, label, super::status_bar::actions::Toggle { part });
                }
                "Status bar"
            }
            Subject::Log { panel, record } => {
                self.log_items(&mut items, *panel, record.is_some());
                "Log"
            }
            Subject::App => {
                self.app_items(&mut items, cx);
                "Kyubi"
            }
        };
        (label, items.all)
    }

    /// The IDs of the entries `subject`'s menu would have.
    #[cfg(test)]
    pub(super) fn menu_entries(
        &self,
        subject: &Subject,
        window: &Window,
        cx: &App,
    ) -> Vec<&'static str> {
        let (_, items) = self.menu_items(subject, window, cx);
        items.into_iter().map(|item| item.id).collect()
    }

    /// What can be done with the reply that the composer of `at` holds.
    fn reply_items(&self, items: &mut Items, at: MessagesAt) {
        let bell = match self.bell_at(at) {
            ReplyBell::Hidden => None,
            ReplyBell::Notifies => Some("Reply without notifying them"),
            ReplyBell::Silent => Some("Notify the person you reply to"),
        };
        if let Some(label) = bell {
            items.on_chosen("bell", label, accounts::composer::ToggleReplyBell);
        }
        if self.leads_to_answered(at) {
            let to = accounts::composer::GoToReplied;
            items.on_chosen("to_replied", "Go to the message you are replying to", to);
        }
        if self.replies_at(at) {
            let cancel = accounts::composer::CancelReply;
            items.on_chosen("cancel_reply", "Cancel the reply", cancel);
            items.line();
        }
    }

    /// The entries of a listed thread: what its list's keys do with the
    /// selected one.
    fn thread_items(
        &self,
        items: &mut Items,
        panel: u64,
        thread: ThreadKey,
        window: &Window,
        cx: &App,
    ) {
        let Some((account, room, info)) = self.listed_thread(panel, thread) else {
            return;
        };
        items.module("open", "Open thread", THREAD, window, cx);
        // Beside its timeline a thread has two places to open in.
        if self.threads_shown(panel) {
            let label = if self.threads_open_in_tab(account, cx) {
                "Open in a split"
            } else {
                "Open in a tab"
            };
            items.module("open_other", label, "threads::OpenOther", window, cx);
        }
        items.line();
        if wants_reading(thread_rules::thread_badge(
            info.facts(self.room_mentions(account, room)),
        )) {
            items.module("read", "Mark as read", "threads::MarkRead", window, cx);
        }
        if thread_rules::subscription_offered(info.subscription) {
            let label = if info.subscription == thread_rules::Subscription::Subscribed {
                "Stop following"
            } else {
                "Follow"
            };
            items.module("follow", label, "threads::ToggleSubscription", window, cx);
        }
    }

    /// What the entry that ticks message `key` of panel `panel` says.
    fn mark_label(&self, panel: u64, key: RowKey) -> &'static str {
        if self.message_is_ticked(panel, key.0) {
            "Unselect"
        } else {
            "Select"
        }
    }

    /// The entries of a message: those of its row buttons, and the rest of
    /// what the timeline's keys do with the selected message.
    fn row_items(&self, items: &mut Items, panel: u64, key: RowKey, window: &Window, cx: &App) {
        let found = self
            .panel_numbered(panel)
            .and_then(|panel| self.messages_at(panel))
            .and_then(|at| Some((at, self.row_of(at, key)?)));
        let Some((at, row)) = found else {
            return;
        };
        // What is about one message has no place in a menu of several.
        if let Some(offers) = self.several_offered(panel) {
            let label = self.mark_label(panel, key);
            items.on_chosen("mark", label, marks::Mark);
            items.line();
            for offer in offers {
                if offer.act.starts_group() {
                    items.line();
                }
                let id = offer.act.id();
                match offer.act.action() {
                    Ok(action) => items.push(id, offer.said(), action, true),
                    Err(name) => items.module(id, offer.said(), name, window, cx),
                }
            }
            return;
        }
        if matches!(row.content, RowContent::Change(_)) {
            self.change_items(items, at, row, window, cx);
            return;
        }
        let edit = super::message_edit::editable(row);
        let delete = self.offers_deletion(at, row);
        let forward = super::forward::forwardable(row);
        if let Some(failed) = Self::failed_of(row) {
            items.on_chosen("send_again", "Send again", unsent::SendAgain);
            items.on_chosen("give_up", failed, unsent::GiveUp);
            items.line();
        }
        if row
            .reply
            .as_deref()
            .is_some_and(|reply| reply.shown == QuoteShown::Failed)
        {
            items.on_chosen(
                "load_replied",
                "Load the message it answers",
                super::quotes::actions::LoadReplied::default(),
            );
            items.line();
        }
        if super::key_lookup::lacks_key(row) {
            items.on_chosen(
                "look_for_key",
                "Look for the key in the backup",
                super::key_lookup::actions::LookForKey::default(),
            );
            items.line();
        }
        let link = super::rich_rows::actions::OpenLink {
            panel: Some(panel),
            row: Some(key.0),
            link: Self::link_under(panel, key, window, cx),
            ask: true,
        };
        let found = self.find_link(&link);
        if found.is_ok_and(|found| super::link_opener::is_web(&found.href)) {
            items.on_chosen("open_link_with", "Open link with\u{2026}", link);
            items.line();
        }
        if let Some(file) = super::media::file_of(row) {
            use super::file_facts::actions as facts;
            use super::media::actions as media;
            if file.kind == FileKind::Image {
                items.on_chosen("open", "Open image", media::Open::default());
                if let Some(play) = self.play_offered(panel, key) {
                    items.on_chosen("play", play, PlayImage::default());
                }
            } else if super::texts::claims_text(file) {
                items.on_chosen("open", "Open file", media::Open::default());
            }
            items.on_chosen("save", "Save file", media::Save::default());
            items.on_chosen("metadata", "Metadata", facts::ShowDetails::default());
            items.line();
        }
        let buttons = self.button_names(at, row);
        if !buttons.is_empty() {
            items.buttons(buttons);
            items.line();
        }
        let has_emoji = !self.emoji_of(panel, (at.account, at.room), row).is_empty();
        let has_links = !self.links_of(panel, row).is_empty();
        // A thread panel's rows take only these of the rest.
        if at.thread.is_some() {
            items.on_chosen("react", "React", accounts::PickReaction);
            if !row.reactions.is_empty() {
                items.on_chosen("reacted", "Who reacted", accounts::ShowReactions);
            }
            if has_emoji {
                items.on_chosen("emoji", "Emoji in this message", accounts::ShowEmoji);
            }
            if has_links {
                items.on_chosen("links", "Links in this message", accounts::ShowLinks);
            }
            if super::completion::may_mention(row) {
                items.on_chosen("mention", "Mention the sender", accounts::MentionSender);
            }
            if edit {
                items.on_chosen("edit", "Edit", edits::EditMessage);
            }
            if matches!(row.content, RowContent::Message { .. }) {
                items.on_chosen("copy", "Copy text", accounts::CopyText);
                items.on_chosen("copy_plain", "Copy as plain text", COPY_PLAIN);
            }
            if forward {
                items.on_chosen("forward", "Forward", Forward);
            }
            if delete {
                items.on_chosen("delete", "Delete", edits::DeleteMessage);
            }
            return;
        }
        items.on_chosen("reply", "Reply", accounts::Reply);
        items.module("thread", "Reply in thread", THREAD, window, cx);
        items.on_chosen("react", "React", accounts::PickReaction);
        if super::completion::may_mention(row) {
            items.on_chosen("mention", "Mention the sender", accounts::MentionSender);
        }
        if !row.reactions.is_empty() {
            items.on_chosen("reacted", "Who reacted", accounts::ShowReactions);
        }
        if has_emoji {
            items.on_chosen("emoji", "Emoji in this message", accounts::ShowEmoji);
        }
        if has_links {
            items.on_chosen("links", "Links in this message", accounts::ShowLinks);
        }
        let read = |panel| !self.readers_at(panel, key, cx).is_empty();
        if self.panel_numbered(panel).is_some_and(read) {
            items.on_chosen("read_by", "Who has read it", accounts::ShowReaders);
        }
        let readable = !matches!(row.content, RowContent::Undecryptable);
        if readable {
            items.on_chosen("quote", "Quote", accounts::Quote);
        }
        if edit {
            items.on_chosen("edit", "Edit", edits::EditMessage);
        }
        if forward {
            items.on_chosen("forward", "Forward", Forward);
        }
        items.on_chosen("mark", self.mark_label(panel, key), marks::Mark);
        items.line();
        if readable {
            let part = self.picked.takes_in(panel, key);
            let label = if part {
                "Copy selected text"
            } else {
                "Copy text"
            };
            items.on_chosen("copy", label, accounts::CopyText);
            items.on_chosen("copy_plain", "Copy as plain text", COPY_PLAIN);
            items.on_chosen("select_text", "Select text", accounts::SelectText);
        }
        items.on_chosen(
            "link",
            "Copy link",
            super::link_opener::actions::CopyPermalink,
        );
        items.on_chosen("source", "View source", accounts::ViewSource);
        items.on_chosen(
            "source_redacted",
            "View source redacted",
            accounts::ViewRedactedSource,
        );
        items.on_chosen("why", "Did this notify?", quiet_actions::Why::default());
        if row.everyone {
            let label = match self.room_mentions(at.account, at.room) {
                RoomMentions::Mention => "Don't count @room as a mention here",
                RoomMentions::Ordinary => "Count @room as a mention here",
            };
            let other = quiet_actions::SetRoomMentions::default();
            items.on_chosen("room_mentions", label, other);
        }
        items.line();
        items.on_chosen(
            "profile",
            "Show sender's profile",
            super::person::actions::Open::default(),
        );
        items.on_chosen(
            "profile_right",
            "Show it to the right",
            super::person::actions::OpenRight::default(),
        );
        items.on_chosen("sender_map", "Show sender in network map", ShowPerson);
        items.line();
        if row.pinned {
            items.module("unpin", "Unpin", UNPIN, window, cx);
        } else {
            items.module("pin", "Pin", PIN, window, cx);
        }
        if !row.own {
            items.module("report", "Report message", REPORT_EVENT, window, cx);
            items.module("report_sender", "Report sender", REPORT_USER, window, cx);
            self.sender_items(items, panel);
        }
        if delete {
            items.line();
            items.on_chosen("delete", "Delete", edits::DeleteMessage);
        }
    }

    /// The entries of a change of the room, or of a run of them, which is
    /// opened and closed and looked at, and is no message to answer (D1031).
    fn change_items(
        &self,
        items: &mut Items,
        at: MessagesAt,
        row: &TimelineRow,
        window: &Window,
        cx: &App,
    ) {
        let place = self.change_place(at.account, at.room, row.key, cx);
        let run = match place {
            Some(Place::Closed { .. }) => Some("Show each change"),
            Some(Place::Opened { .. } | Place::Below { .. }) => Some("Fold into one line"),
            _ => None,
        };
        if let Some(label) = run {
            items.on_chosen("fold", label, ToggleFold::default());
        }
        let deleted = super::changes::is_deletion(row);
        if let Some(failed) = Self::failed_of(row) {
            items.on_chosen("send_again", "Send again", unsent::SendAgain);
            items.on_chosen("give_up", failed, unsent::GiveUp);
            items.line();
        }
        if row.thread.is_some() && at.thread.is_none() {
            items.module("thread", "Open thread", THREAD, window, cx);
        }
        if !deleted && !matches!(place, Some(Place::Closed { .. })) {
            let open = self.details_open(at.panel.raw(), row.key, 0);
            let label = if open {
                "Hide what changed"
            } else {
                "Show what changed"
            };
            items.on_chosen("details", label, ToggleDetails::default());
        }
        let found = self.message_row(Some(at.panel.raw()), Some(row.key.0));
        let named = found.ok().and_then(|found| self.named_at(found, cx));
        if named.is_some_and(|named| !named.is_empty()) {
            items.on_chosen("links", "Named in this line", accounts::ShowLinks);
        }
        items.line();
        items.on_chosen(
            "link",
            "Copy link",
            super::link_opener::actions::CopyPermalink,
        );
        items.on_chosen("source", "View source", accounts::ViewSource);
        items.line();
        items.on_chosen(
            "profile",
            if deleted {
                "Show sender's profile"
            } else {
                "Show who did it"
            },
            super::person::actions::Open::default(),
        );
        if !row.own {
            items.module("report", "Report", REPORT_EVENT, window, cx);
        }
    }

    /// The entries of a room of the navigator, or of a subspace. Whether it
    /// is a subspace. An invitation has no settings of its own yet.
    fn room_items(&self, items: &mut Items, entry: u64, under: Option<u64>, cx: &App) -> bool {
        let account = self.nav.account;
        let key = |room| self.interned_context(account, room);
        let rows = self.nav_rows();
        let Some(row) = rows
            .iter()
            .find(|r| key(r.room) == Some(entry) && r.parent.and_then(key) == under)
        else {
            return false;
        };
        let several = self.alone.is_none() && self.entries_ticked();
        let mark = if self.entry_is_ticked(row.room) {
            "Unselect"
        } else {
            "Select"
        };
        if several {
            let count = self.entries_acted_on().len();
            items.on_chosen("mark", mark, navigator::Mark);
            items.on_chosen("unmark", "Clear the selection", navigator::ClearMarks);
            items.line();
            let (read, open) = self.room_act_labels();
            if let Some(open) = open {
                items.on_chosen("open_tab", open, navigator::OpenMarked);
            }
            if let Some(read) = read {
                items.on_chosen("read", read, navigator::ReadMarked);
            }
            items.line();
            let settings = super::room_settings::actions::OpenSettings { space: false };
            items.on_chosen(
                "manage",
                format!("Manage ({count})"),
                super::manage::actions::Open,
            );
            items.on_chosen("settings", format!("Settings ({count})"), settings);
            items.line();
            items.on_chosen("leave", format!("Leave ({count})…"), membership::Leave);
            return row.space;
        }
        if row.space {
            let label = if row.open { "Fold" } else { "Unfold" };
            items.on_chosen("fold", label, navigator::ToggleFold);
            let messages = navigator::OpenMessages::default();
            items.on_chosen("messages", "Open its messages", messages);
            items.on_chosen("mark", mark, navigator::Mark);
            items.on_chosen("mark_rooms", SELECT_ROOMS, navigator::MarkRoomsUnder);
            items.on_chosen("manage", "Manage space", super::manage::actions::Open);
            items.on_chosen("invite", "Invite someone…", super::invites::actions::Open);
            items.on_chosen("levels", "Notifications…", quiet_actions::Levels::default());
            Self::settings_items(items, false);
            items.on_chosen("map", SHOW_IN_MAP, ShowRoom::default());
            items.line();
            if self.rail_place(OnRail::Space(row.room)).is_some() {
                let space = Some(row.room.0);
                items.named("unpin", UNPIN_SPACE, navigator::UnpinSpace { space });
            } else {
                let pin = navigator::PinSpace::default();
                items.on_chosen("pin", "Pin to the space rail", pin);
            }
            items.line();
            items.on_chosen("leave", "Leave space", membership::Leave);
            return true;
        }
        items.on_chosen("open", "Open", navigator::Write);
        items.on_chosen("open_tab", "Open in new tab", navigator::OpenTab);
        items.on_chosen("open_right", "Open to the right", navigator::OpenRight);
        items.on_chosen("open_below", "Open below", navigator::OpenBelow);
        items.line();
        items.on_chosen("mark", mark, navigator::Mark);
        items.line();
        if self.membership_of(account, row.room) == Some(Membership::Joined) {
            items.on_chosen("members", "Members", super::members::actions::OpenMembers);
            items.on_chosen("invite", "Invite someone", super::invites::actions::Open);
            items.on_chosen("manage", "Manage room", super::manage::actions::Open);
            items.line();
        }
        self.about_room(items, account, row.room);
        items.line();
        // A room the account is not in yet sends it no messages.
        let offered = self.offers_for(account, row.room);
        if !offered.accept && !offered.withdraw {
            self.quiet_items(items, account, row.room);
        }
        if !self.not_joined_yet(account, row.room) {
            Self::settings_items(items, false);
        }
        items.line();
        self.report_room_item(items, account, cx);
        self.membership_items(items, account, row.room);
        false
    }

    /// The entries for how loud the chosen room is.
    fn quiet_items(&self, items: &mut Items, account: usize, room: RoomKey) {
        items.on_chosen("levels", "Notifications…", quiet_actions::Levels::default());
        if self.room_is_muted(account, room) {
            let unmute = quiet_actions::Unmute::default();
            items.on_chosen("unmute", "Take the mute off", unmute);
        } else {
            items.on_chosen("mute", "Mute…", quiet_actions::Mute::default());
        }
        let why = quiet_actions::Why { room: true };
        items.on_chosen("why", "Does this room notify?", why);
    }

    /// The acts on a message's sender, where the account could act on
    /// anybody in the room. Whether it may act on this one is asked when it
    /// is chosen.
    fn sender_items(&self, items: &mut Items, panel: u64) {
        use super::members::actions as members;
        let place = self
            .panel_numbered(panel)
            .and_then(|panel| match self.panel_kind(panel) {
                PanelKind::Timeline(account, room) => Some((account, room)),
                _ => None,
            });
        let Some((account, room)) = place else {
            return;
        };
        let Some(rights) = self.rights_of(account, room) else {
            return;
        };
        items.line();
        if rights.refuses_anyone(room, Act::Remove).is_none() {
            items.on_chosen("remove_sender", "Remove from room", members::RemoveSender);
        }
        if rights.refuses_anyone(room, Act::Ban).is_none() {
            items.on_chosen("ban_sender", "Ban from room", members::BanSender);
        }
    }

    /// The entries of a row of the inbox.
    fn inbox_items(&self, items: &mut Items, row: &Select) {
        use crate::notify::actions::{
            CheckRooms, MarkRead, MarkReadAlone, OpenAs, SplitArg, SplitSelected, ToggleBans,
            WriteSelected,
        };
        let Some(line) = self
            .inbox_place(row)
            .and_then(|at| self.inbox.lines.get(at).copied())
        else {
            return;
        };
        if matches!(line, Line::Unchecked { .. }) {
            items.on_chosen("check", "Look through these rooms", CheckRooms);
            return;
        }
        let Some((account, room)) = line.place() else {
            let open = matches!(line, Line::Bans { open: true, .. });
            let label = if open {
                "Hide the bans"
            } else {
                "Show the bans"
            };
            items.on_chosen("bans", label, ToggleBans);
            if self.inbox_marks(line) {
                items.on_chosen("mark_read", "Mark read", MarkRead::default());
            }
            return;
        };
        if let Line::Request { at, user, .. } = line {
            self.request_items(items, at, user);
            return;
        }
        items.on_chosen("open", "Open", WriteSelected);
        let split = |direction| SplitSelected { direction };
        items.on_chosen("open_right", "Open to the right", split(SplitArg::Right));
        items.on_chosen("open_below", "Open below", split(SplitArg::Down));
        let others = self.others_of(line);
        for (other, _) in &others {
            if let Some(model) = self.accounts.get(*other) {
                let number = u64::try_from(other + 1).ok();
                let label = format!("Open as {}", model.label);
                items.on_chosen("open_as", label, OpenAs { account: number });
            }
        }
        if self.inbox_marks(line) {
            items.line();
            let label = match line {
                Line::Ban { .. } => "Mark read",
                _ => "Mark the room read",
            };
            items.on_chosen("mark_read", label, MarkRead::default());
            if self.reads_alone(line) {
                let label = "Mark read for this account only";
                items.on_chosen("mark_read_alone", label, MarkReadAlone::default());
            }
        }
        items.line();
        if line.is_invitation() {
            self.membership_items(items, account, room);
        } else if let Some(out) = self.put_out_of(account, room) {
            if rejoins(&out.removal) {
                items.on_chosen("join_again", join_words(out), membership::JoinAgain);
            }
        } else {
            self.quiet_items(items, account, room);
        }
    }

    /// The entries of the menu of a request.
    fn request_items(
        &self,
        items: &mut Items,
        at: (usize, RoomKey),
        user: kyubi_matrix::account::rows::UserKey,
    ) {
        use super::person::actions as person;
        use crate::notify::actions::{
            BanAsker, LetIn, PreviewSelected, SplitArg, SplitSelected, TurnDown, WriteSelected,
        };
        let Some(asks) = self.request_of(at, user) else {
            return;
        };
        if asks.lets_in {
            items.on_chosen("let_in", "Let in", LetIn);
        }
        if asks.turns_down {
            items.on_chosen("turn_down", "Turn down", TurnDown);
        }
        if asks.bans {
            items.on_chosen("ban", "Ban from room", BanAsker);
        }
        items.line();
        items.on_chosen("profile", "Show profile", person::Open::default());
        items.on_chosen("open", "Show who asks to join", WriteSelected);
        items.line();
        items.on_chosen("preview", "Show the room", PreviewSelected);
        let split = |direction| SplitSelected { direction };
        items.on_chosen(
            "open_right",
            "Open the room to the right",
            split(SplitArg::Right),
        );
        items.on_chosen("open_below", "Open the room below", split(SplitArg::Down));
    }

    /// The entries of a row of the background tasks.
    fn task_items(&self, items: &mut Items, id: u64, step: Option<usize>) {
        use super::tasks::actions::{Cancel, Clear, Fold, OpenSelected, TogglePause, TryAgain};
        let (Some(task), Some((offers, clears))) =
            (self.tasks.task(id), self.task_offers(Some(id)))
        else {
            return;
        };
        if step.is_none() && task.folds() {
            let label = if task.is_open() {
                "Hide the steps"
            } else {
                "Show the steps"
            };
            items.on_chosen("open", label, OpenSelected);
        } else if self.task_room(task, step).is_some() {
            items.on_chosen("open", "Open the room", OpenSelected);
        }
        if step.is_some() {
            items.on_chosen("fold", "Hide the steps", Fold);
        }
        items.line();
        if offers.hold {
            items.on_chosen("pause", "Pause", TogglePause::default());
        }
        if offers.go_on {
            items.on_chosen("go_on", "Go on", TogglePause::default());
        }
        if offers.again {
            items.on_chosen("try_again", self.again_words(id), TryAgain::default());
        }
        if offers.end {
            items.on_chosen("cancel", "Cancel", Cancel::default());
        }
        if clears {
            items.on_chosen("clear", "Take off the list", Clear::default());
        }
    }

    /// The entries for the own settings of the chosen room or subspace, or
    /// of the space whose `tab` was chosen (D146).
    fn settings_items(items: &mut Items, tab: bool) {
        use super::room_settings::actions as room;
        let (open, reset) = if tab {
            ("Space settings", "Reset space settings")
        } else {
            ("Settings", "Reset settings")
        };
        items.line();
        items.on_chosen("settings", open, room::OpenSettings { space: tab });
        items.on_chosen("reset_settings", reset, room::ResetSettings { space: tab });
    }

    /// The entries that say more of `room`. Without a membership there are
    /// no messages to search.
    fn about_room(&self, items: &mut Items, account: usize, room: RoomKey) {
        if !self.not_joined_yet(account, room) {
            items.on_chosen("search", "Search messages", super::search::actions::InRoom);
        }
        items.on_chosen("info", "Room info", super::room_info::actions::Open);
        if !self.not_joined_yet(account, room) {
            items.on_chosen("map", SHOW_IN_MAP, ShowRoom::default());
        }
    }

    /// What the account can do about its membership of `room`, as the core
    /// offers it (D280).
    fn membership_items(&self, items: &mut Items, account: usize, room: RoomKey) {
        let offered = self.offers_for(account, room);
        if offered.accept {
            items.on_chosen("accept", "Accept invitation", membership::AcceptInvitation);
        }
        if offered.decline {
            items.on_chosen(
                "decline",
                "Decline invitation",
                membership::DeclineInvitation,
            );
            items.on_chosen(
                "decline_why",
                "Decline with a reason…",
                membership::DeclineWithReason,
            );
        }
        let direct = self
            .membership
            .invitation((account, room))
            .is_some_and(|read| read.direct);
        if (offered.accept || offered.withdraw) && !direct {
            items.on_chosen("preview", "Preview", super::room_preview::actions::Open);
        }
        if offered.withdraw {
            items.on_chosen(
                "withdraw",
                "Withdraw request to join",
                membership::WithdrawRequest,
            );
        }
        if offered.leave {
            items.on_chosen("leave", "Leave room", membership::Leave);
        }
    }

    /// The entries of the order button: the orders the list is not in, and
    /// the way back from a space's own (D450).
    fn order_items(&self, items: &mut Items) {
        if !self.browses_an_account() {
            return;
        }
        let now = self.nav_style().sort;
        for (sort, id, label) in [
            (RoomSort::Recent, "recent", "Sort by latest activity"),
            (RoomSort::Name, "name", "Sort by name"),
            (
                RoomSort::SpaceOrder,
                "space_order",
                "Sort as the space does",
            ),
        ] {
            if sort != now {
                items.named(id, label, navigator::SetSort { sort });
            }
        }
        if self.usual_order_offered(self.nav.tab) {
            items.line();
            items.named("usual", USUAL_ORDER, navigator::UseUsualOrder);
        }
    }

    /// The entries that move `what` one step along its rail, back and on, as
    /// `labels` calls them, where there is one to take.
    fn step_items(&self, items: &mut Items, what: OnRail, labels: [&'static str; 2]) {
        for ((forward, id), label) in [(false, "back"), (true, "on")].into_iter().zip(labels) {
            if let Some(step) = self.step_action(what, forward) {
                items.push(id, label, step, false);
            }
        }
    }

    /// The entries of the account at `account` on the rail, from 1: the same
    /// menu on the rail and in the status bar. It has what is done every
    /// day, and removing, which asks first. Deactivating is not in it
    /// (D540).
    fn account_items(&self, items: &mut Items, account: usize) {
        let signed_in = account
            .checked_sub(1)
            .and_then(|i| self.accounts.get(i))
            .is_some_and(|a| !a.removed);
        if !signed_in {
            return;
        }
        let verify = super::verification::actions::Open {
            account: Some(account),
        };
        items.named(
            "browse",
            "Show its rooms",
            navigator::BrowseAccount { account },
        );
        let of = Some(account);
        items.line();
        if self.rests(account - 1) {
            let connect = account_actions::Resume { account: of };
            items.named("resume", "Connect", connect);
        } else if self.can_pause(account - 1) {
            let pause = account_actions::Pause { account: of };
            items.named("pause", "Pause", pause);
        }
        if self.uses_tor(account - 1) {
            let show = account_actions::TorCircuit { account: of };
            items.named("circuit", "Show the Tor circuit", show);
            let circuit = account_actions::NewTorCircuit { account: of };
            items.named("new_circuit", "New Tor circuit", circuit);
        }
        items.named(
            "connection",
            "Change the connection…",
            account_actions::Connection { account: of },
        );
        items.named(
            "devices",
            "Show devices",
            account_actions::Devices {
                account: of,
                device: None,
            },
        );
        items.named("verify", "Verification and recovery", verify);
        items.named(
            "settings",
            "Settings",
            super::settings::actions::OpenSettings { account: of },
        );
        if self.account_mute_holds(account - 1) {
            let unmute = quiet_actions::Unmute { account: of };
            items.named("unmute", "Take the mute off", unmute);
        } else {
            let mute = quiet_actions::Mute {
                account: of,
                length: None,
            };
            items.named("mute", "Mute…", mute);
        }
        items.line();
        let on_rail = OnRail::Account(account - 1);
        self.step_items(items, on_rail, ["Move left", "Move right"]);
        let to = match self.account_rail() {
            AccountRail::Top => "Show the accounts at the bottom",
            AccountRail::Bottom => "Show the accounts at the top",
        };
        items.named("rail", to, navigator::ToggleAccountRail);
        items.line();
        items.named(
            "manage",
            "Edit account",
            account_actions::Edit { account: of },
        );
        if self.stage().is_some() {
            items.named(
                "move",
                "Move to another profile",
                crate::actions::profile::MoveAccount {
                    account: Some(account),
                    ..Default::default()
                },
            );
        }
        items.named(
            "remove",
            "Remove from Kyubi…",
            account_actions::Remove { account: of },
        );
    }

    /// The entries of panel `raw`, by where it is: a dock's panel is not
    /// split and has the dock's own entries (D160).
    fn panel_items(&self, items: &mut Items, raw: u64, cx: &App) {
        let Some(panel) = self.panel_numbered(raw) else {
            return;
        };
        let Some(group) = self.layout.group_of(panel) else {
            return;
        };
        let kind = self.panel_kind(panel);
        let dock = self.dock_of(group).and_then(side_of);
        // The navigator is only shown and hidden (D94), and the start panel
        // only gives way to what is opened.
        if kind == PanelKind::View(ViewKind::Navigator) {
            if let Some(side) = dock {
                self.dock_items(items, side);
            }
            return;
        }
        if kind == PanelKind::View(ViewKind::Start) {
            return;
        }
        let (tabs, collapsed) = match self.layout.node(group) {
            Some(NodeView::TabGroup {
                panels, collapsed, ..
            }) => (panels.len(), collapsed),
            _ => (0, false),
        };
        if self.is_not_kept(panel) {
            let keep = panel::KeepOpen { panel: Some(raw) };
            items.named("keep", "Keep open", keep);
        }
        if self.may_pin(panel) {
            let pin = panel::TogglePin { panel: Some(raw) };
            let label = if self.is_pinned(panel) {
                "Unpin tab"
            } else {
                "Pin tab"
            };
            items.named("pin_tab", label, pin);
        }
        if let PanelKind::Timeline(account, room) = kind {
            if !self.not_joined_yet(account, room) {
                let unread = accounts::GoToUnread;
                items.on_chosen("unread", "Go to the first unread message", unread);
                items.on_chosen("mark_read", "Mark the room read", accounts::MarkRead);
            }
            if !self.not_joined_yet(account, room) && self.topic_text(account, room).is_some() {
                let show = super::topic::actions::ShowTopic;
                items.on_chosen("topic", "Show the topic", show);
            }
            self.about_room(items, account, room);
            // What a narrow header leaves out is here (`header_fit`), the
            // members further down.
            if !self.not_joined_yet(account, room) {
                if self.pins_active(account) {
                    items.on_chosen("pins", "Pinned messages", super::pins_actions::ShowPinned);
                }
                if self.features.account_active(account, THREADS) == Some(true)
                    && let Ok(open) = cx.build_action(SHOW_THREADS, None)
                {
                    items.push("threads", "Threads", open, true);
                }
            }
            items.line();
        }
        items.named("close", "Close", panel::Close { panel: raw });
        if dock.is_none() {
            use workspace_actions as ws;
            if tabs > 1 {
                items.on_chosen("close_others", "Close other tabs", ws::CloseOtherTabs);
                items.on_chosen("close_group", "Close the group", ws::CloseGroup);
            }
            // With nothing to bring back it says so: the core tells only by
            // trying.
            items.on_chosen("reopen", "Reopen closed tab", ws::ReopenClosed);
            if tabs > 1 {
                items.line();
                items.on_chosen("split_right", "Move to a split right", ws::SplitOutRight);
                items.on_chosen("split_down", "Move to a split below", ws::SplitOutDown);
            } else if matches!(kind, PanelKind::Timeline(..)) {
                items.line();
                items.on_chosen("split_right", "Split right", ws::SplitRight);
                items.on_chosen("split_down", "Split down", ws::SplitDown);
            }
            items.line();
            let zoomed = self.layout.zoomed() == Some(group);
            let label = if zoomed { "Unzoom" } else { "Zoom" };
            items.on_chosen("zoom", label, ws::ToggleZoom);
            if collapsed {
                items.on_chosen("collapse", "Keep expanded", ws::Restore);
            } else if self.layout.reading_order(Region::Centre).len() > 1 {
                items.on_chosen("collapse", "Collapse to a strip", ws::Collapse);
            }
        }
        items.line();
        Self::layout_items(items);
        items.line();
        // Nothing moves to the left dock, which is the navigator's (D94).
        for (region, here, id, label) in [
            (RegionArg::Centre, None, "to_centre", "Move to the centre"),
            (
                RegionArg::Right,
                Some(Side::Right),
                "to_right",
                "Move to the right dock",
            ),
            (
                RegionArg::Bottom,
                Some(Side::Bottom),
                "to_bottom",
                "Move to the bottom dock",
            ),
        ] {
            if here != dock {
                items.on_chosen(id, label, workspace_actions::MoveToRegion { region });
            }
        }
        if let Some(side) = dock {
            items.line();
            self.dock_items(items, side);
        }
        if let PanelKind::Timeline(account, room) = kind {
            items.line();
            if self.membership_of(account, room) == Some(Membership::Joined) {
                items.on_chosen("members", "Members", super::members::actions::OpenMembers);
                if self.requests_waiting(account, room) > 0 {
                    items.on_chosen(
                        "requests",
                        "Who asks to join",
                        super::members::actions::OpenRequests,
                    );
                }
                items.on_chosen("invite", "Invite someone", super::invites::actions::Open);
                items.on_chosen("manage", "Manage room", super::manage::actions::Open);
            }
            self.report_room_item(items, account, cx);
            self.membership_items(items, account, room);
        }
    }

    /// The entries of the menu of the tabs of panel `raw`'s group: each goes
    /// to its tab.
    fn tab_items(&self, items: &mut Items, raw: u64) {
        let group = self
            .panel_numbered(raw)
            .and_then(|p| self.layout.group_of(p));
        let Some(NodeView::TabGroup { panels, active, .. }) =
            group.and_then(|group| self.layout.node(group))
        else {
            return;
        };
        let mixed = self.of_several_accounts(&panels);
        for (i, panel) in panels.iter().enumerate() {
            let go = crate::actions::ActivatePanel { panel: panel.raw() };
            items.push("tab", self.listed_title(*panel, mixed), Box::new(go), false);
            if let Some(item) = items.all.last_mut() {
                item.tab = Some(TabEntry {
                    panel: *panel,
                    shown: i == active,
                    mixed,
                });
            }
        }
    }

    /// The entries for the whole window's layout (D480).
    fn layout_items(items: &mut Items) {
        use workspace_actions as ws;
        items.named("save_layout", "Save this layout", ws::SaveLayout::default());
        items.named("layouts", "Layouts", ws::OpenLayout::default());
    }

    /// What acts on Kyubi as a whole and is of no one room, account or
    /// panel (D810): what would otherwise take a key, or its name in the
    /// palette. Left out is what the palette leaves out too.
    fn app_items(&self, items: &mut Items, cx: &App) {
        use workspace_actions as ws;
        let idle = self.idle(cx);
        let offer = |items: &mut Items, id, label, action: Box<dyn Action>| {
            if !idle.contains(&action.name()) {
                items.push(id, label, action, false);
            }
        };
        let everywhere: Box<dyn Action> = if self.several_accounts() {
            Box::new(super::search::actions::InAllAccounts)
        } else {
            Box::new(super::search::actions::InAccount)
        };
        offer(items, "search", "Search your rooms", everywhere);
        offer(items, "new_tab", "New tab", Box::new(ws::NewTab));
        offer(
            items,
            "reopen",
            "Reopen closed tab",
            Box::new(ws::ReopenClosed),
        );
        items.line();
        let quiet = if super::notifier::do_not_disturb(cx) {
            "Turn off do not disturb"
        } else {
            "Do not disturb"
        };
        let toggle = crate::notify::actions::DoNotDisturb::default();
        offer(items, "quiet", quiet, Box::new(toggle));
        items.line();
        offer(items, "zoom_in", "Zoom in", Box::new(ws::ZoomIn));
        offer(items, "zoom_out", "Zoom out", Box::new(ws::ZoomOut));
        offer(
            items,
            "zoom_reset",
            "Reset the zoom",
            Box::new(ws::ResetZoom),
        );
        items.line();
        items.named("layouts", "Layouts", ws::OpenLayout::default());
        items.named("reset_layout", "Reset the layout", ws::ResetLayout);
        items.line();
        items.named("inbox", "Inbox", crate::notify::actions::OpenInbox);
        items.named("accounts", "Accounts", ws::OpenAccountManager);
        items.named("settings", "Settings", ws::OpenSettings);
        items.named("log", "Log", ws::OpenLog);
        // Shown, the bar has a menu of its own.
        if !Part::Shown.is_on(&self.status_bar) {
            let part = Part::Shown;
            let show = super::status_bar::actions::Toggle { part };
            items.named("status_bar", "Show the status bar", show);
        }
        items.line();
        // One of the two, or neither where Kyubi can have no passphrase. What
        // else there is to do about it is in the settings (D991).
        offer(
            items,
            "protect",
            "Protect Kyubi with a passphrase\u{2026}",
            Box::new(crate::at_rest::actions::Set),
        );
        offer(items, "lock", "Lock Kyubi", Box::new(crate::actions::Lock));
        items.named("quit", "Quit Kyubi", ws::Quit);
    }

    /// What the log panel `panel` has no button for, and copying where the
    /// pointer is `on_record`.
    fn log_items(&self, items: &mut Items, panel: u64, on_record: bool) {
        use super::log_view::actions::{self as log, LevelArg, SetLevel};

        let Some(follows) = self.log_follows(panel) else {
            return;
        };
        if on_record {
            items.on_chosen("copy", "Copy", log::CopySelected);
            items.on_chosen("copy_redacted", "Copy redacted", log::CopySelectedRedacted);
            items.on_chosen("fields", "Show or hide its fields", log::ToggleDetail);
            items.line();
        } else {
            // Not on a record: choosing one already stops following, or
            // starts it on the newest, and the toggle would undo that.
            let follow = if follows {
                "Stop following the newest"
            } else {
                "Follow the newest"
            };
            items.on_chosen("follow", follow, log::ToggleFollow);
        }
        items.on_chosen("select_all", "Select all", log::SelectAll);
        items.line();
        for (id, label, level) in [
            ("errors", "Show errors only", LevelArg::Error),
            ("warnings", "Show warnings and errors", LevelArg::Warn),
            ("info", "Show info and above", LevelArg::Info),
            ("debug", "Show debug and above", LevelArg::Debug),
            ("every_level", "Show every level", LevelArg::Trace),
        ] {
            items.on_chosen(id, label, SetLevel { level });
        }
        // Refused while no panel of an account had the focus.
        if self.log_account().is_some() {
            items.on_chosen(
                "account",
                "Only the account used last",
                log::FilterFocusedAccount,
            );
        }
        items.line();
        items.on_chosen("logged", "Change what is logged", log::EditSessionFilter);
        items.on_chosen(
            "logged_reset",
            "Log as this run started",
            log::ResetSessionFilter,
        );
        items.line();
        items.on_chosen("reports", "Freezes and crashes", log::OpenReports);
    }

    /// The entry that reports a room to the account's homeserver, where the
    /// module that does is active.
    fn report_room_item(&self, items: &mut Items, account: usize, cx: &App) {
        if self.features.account_active(account, REPORTING) == Some(true)
            && let Ok(report) = cx.build_action(REPORT_ROOM, None)
        {
            items.push("report_room", "Report room", report, true);
        }
    }

    /// The entries of the dock at `side`.
    fn dock_items(&self, items: &mut Items, side: Side) {
        let visibility = self.layout.dock_visibility(Self::dock(side));
        let toggle = if self.dock_is_drawn(Self::dock(side)) {
            "Hide the dock"
        } else {
            "Show the dock"
        };
        let auto = if visibility == Visibility::AutoHide {
            "Stop auto-hiding the dock"
        } else {
            "Auto-hide the dock"
        };
        items.named("toggle", toggle, workspace_actions::ToggleDock { side });
        items.named(
            "auto_hide",
            auto,
            workspace_actions::ToggleDockAutoHide { side },
        );
    }

    /// Where the menu of `subject` opens without a pointer: just inside what
    /// the last frame drew for it, or else inside its panel.
    fn menu_place(
        &self,
        subject: &Subject,
        pointer: Option<Point<Pixels>>,
        window: &Window,
        cx: &App,
    ) -> Thing {
        const NAVIGATOR: &str = "kyubi.panel.navigator.";
        let mut in_panel = self.layout.focused_panel();
        let mut of = |panel: u64| {
            in_panel = self.panel_numbered(panel).unwrap_or(in_panel);
        };
        // The start and the end of the ID it was drawn with.
        let (start, end) = match subject {
            Subject::Row { panel, row } => {
                of(*panel);
                ("kyubi.panel.", format!(".{panel}.row.{row}"))
            }
            Subject::Room { entry, under } => {
                let under = under.map_or_else(String::new, |s| format!(".under.{s}"));
                (NAVIGATOR, format!(".entry.{entry}{under}"))
            }
            Subject::Space { tab, .. } => (NAVIGATOR, format!(".tab.{tab}")),
            Subject::RoomOrder { panel } => (NAVIGATOR, format!(".{panel}.sort")),
            Subject::OpenRoom { panel } => (NAVIGATOR, format!(".{panel}.reveal")),
            Subject::Account { account } => (NAVIGATOR, format!(".account.{account}")),
            Subject::Panel { panel } => {
                of(*panel);
                ("kyubi.tab", format!(".{panel}"))
            }
            Subject::Tabs { panel } => {
                of(*panel);
                let group = self
                    .panel_numbered(*panel)
                    .and_then(|p| self.layout.group_of(p));
                let name = group.map_or_else(String::new, node_name);
                ("kyubi.group.", format!(".{name}.more"))
            }
            Subject::Member { panel, member } => {
                of(*panel);
                ("kyubi.panel.", format!(".member.{member}"))
            }
            Subject::Thread { panel, thread } => {
                of(*panel);
                ("kyubi.panel.", format!(".entry.{thread}"))
            }
            Subject::Inbox {
                room,
                message,
                user,
                row,
            } => {
                let end = match (room, message, user) {
                    (_, Some(message), _) => format!(".message.{message}"),
                    (Some(room), None, Some(user)) => format!(".room.{room}.asks.{user}"),
                    (Some(room), None, None) => format!(".room.{room}"),
                    (None, None, _) if row.is_some() => ".unchecked".to_owned(),
                    (None, None, _) => ".bans".to_owned(),
                };
                ("kyubi.panel.notifications.", end)
            }
            Subject::Task { task, step } => {
                let step = step.map_or_else(String::new, |at| format!(".step.{at}"));
                ("kyubi.panel.tasks.", format!(".task.{task}{step}"))
            }
            Subject::Composer { panel } => {
                of(*panel);
                ("kyubi.panel.", format!(".{panel}.composer"))
            }
            Subject::Dock { side } => {
                let name = region_name(Self::dock(*side));
                ("kyubi.bar.dock", format!(".{name}"))
            }
            Subject::Profile { .. } => ("kyubi.bar.profile", ".profile".to_owned()),
            Subject::Log { panel, record } => {
                of(*panel);
                let end = record.map_or_else(|| "more".to_owned(), |r| format!("record.{r}"));
                ("kyubi.panel.log.", format!(".{panel}.{end}"))
            }
            Subject::StatusBar => ("kyubi.status", ".view".to_owned()),
            Subject::App => (APP_MENU, ".menu".to_owned()),
        };
        let unit = window.rem_size() / 16.;
        let drawn = Pressables::drawn(window, cx)
            .into_iter()
            .filter(|drawn| {
                // The panel's number may be the ID's own end and the start's.
                let id = drawn.id.as_ref();
                id.starts_with(start) && format!(".{id}").ends_with(&end)
            })
            .map(|drawn| drawn.bounds)
            // The subject may be drawn elsewhere too, as a panel is by its
            // tab: the pointer says which is meant.
            .find(|bounds| pointer.is_none_or(|at| bounds.contains(&at)));
        // Any other is wide, or high, as a row is: its menu stands at the
        // pointer.
        let is_small = matches!(
            subject,
            Subject::Space { .. }
                | Subject::RoomOrder { .. }
                | Subject::Account { .. }
                | Subject::Panel { .. }
                | Subject::Tabs { .. }
                | Subject::Dock { .. }
                | Subject::Profile { .. }
                | Subject::StatusBar
        );
        match (drawn, pointer) {
            (Some(bounds), _) if is_small => Thing::whole(bounds, unit),
            (row, Some(at)) => Thing::pointer(at, row, unit),
            (row, None) => {
                // By key: near the start of what it is of.
                let inset = px(INSET);
                let of = row.or_else(|| self.hints.panel_bounds(in_panel));
                let at = of.map_or(point(inset, inset), |b| {
                    let right = inset.min(b.size.width / 2.);
                    point(b.left() + right, b.top() + inset.min(b.size.height))
                });
                Thing::pointer(at, row, unit)
            }
        }
    }

    /// Closes the menu and gives the focus back to where it was.
    fn close_menu(
        &mut self,
        back: Option<&FocusHandle>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.menu = None;
        match back {
            // A key can have changed the tab under it (B1350).
            Some(back) if back.is_rendered(window) => window.focus(back, cx),
            _ => self.sync_focus(window, cx),
        }
        cx.notify();
    }

    /// Runs `action`, which was chosen in the menu of `subject`, from where
    /// the subject is, or else from `back`, where the focus was.
    fn run_from_menu(
        &mut self,
        subject: &Subject,
        (action, on_chosen): (Box<dyn Action>, bool),
        alone: Option<(u64, u64)>,
        back: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if on_chosen && !self.choose(subject, window, cx) {
            return;
        }
        // A panel that was not drawn yet, a tab behind another, has no place
        // in the last frame to dispatch from.
        let from = [window.focused(cx), back]
            .into_iter()
            .flatten()
            .find(|focus| window.is_action_available_in(action.as_ref(), focus, cx));
        let Some(from) = from else {
            self.status = Some("Refused: that cannot be done from here".into());
            cx.notify();
            return;
        };
        let workspace = cx.entity().downgrade();
        window.defer(cx, move |window, cx| {
            // A closed window has nothing to act on.
            let _gone = workspace.update(cx, |w, _| w.act_alone(alone));
            from.dispatch_action(action.as_ref(), window, cx);
            let _gone = workspace.update(cx, |w, _| w.act_alone(None));
        });
    }
}

impl ContextMenu {
    fn cells(&self) -> &[QuickCell] {
        self.quick.as_ref().map_or(&[], |(_, cells)| cells)
    }

    /// The entries that do something, which [`MenuPlace::Entry`] numbers, each
    /// with its place among all.
    fn entries(&self) -> impl Iterator<Item = (usize, &Item)> {
        let all = self.items.iter().enumerate();
        all.filter(|(_, item)| item.action.is_some())
    }

    /// The selected place, as the core counts them.
    fn place(&self) -> MenuPlace {
        let before = self.entries().take_while(|(ix, _)| *ix < self.selected);
        self.quick_at
            .map_or_else(|| MenuPlace::Entry(before.count()), MenuPlace::Quick)
    }

    /// Moves the selection where the core says (QR-8).
    fn step(&mut self, step: GridStep, cx: &mut Context<'_, Self>) {
        let (quick, entries) = (self.cells().len(), self.entries().count());
        let (quick_at, nth) = match menu_step(self.place(), step, quick, entries) {
            MenuPlace::Quick(ix) => (Some(ix), 0),
            MenuPlace::Entry(nth) => (None, nth),
        };
        self.quick_at = quick_at;
        let to = self.entries().nth(nth).map_or(0, |(ix, _)| ix);

        self.selected = to;
        self.show_selected();
        cx.notify();
    }

    /// Selects the entry at `ix` among all.
    fn select(&mut self, ix: usize, cx: &mut Context<'_, Self>) {
        if self.selected != ix || self.quick_at.is_some() {
            (self.selected, self.quick_at) = (ix, None);
            cx.notify();
        }
    }

    /// Selects the quick reaction at `ix`.
    fn select_quick(&mut self, ix: usize, cx: &mut Context<'_, Self>) {
        if self.quick_at != Some(ix) {
            self.quick_at = Some(ix);
            let first = self.entries().next().map_or(0, |(first, _)| first);
            self.selected = first;
            cx.notify();
        }
    }

    fn close(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let back = self.back.clone();
        let _gone = self
            .workspace
            .update(cx, |w, cx| w.close_menu(back.as_ref(), window, cx));
    }

    /// Scrolls the selected entry into view, in a menu taller than the
    /// window. Among the menu's children the mark of the overlay comes first,
    /// and a line before each group (B498).
    fn show_selected(&self) {
        let before = self.items.iter().take(self.selected);
        let above = self.items.iter().take(self.selected + 1);
        let lines = above.filter(|item| item.starts_group).count();
        self.scroll.scroll_to_item(1 + before.count() + lines);
    }

    fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let run: Option<(Box<dyn Action>, bool)> = match self.quick_at {
            None => {
                let item = self.items.get(self.selected);
                item.and_then(|item| Some((item.action.as_ref()?.boxed_clone(), item.on_chosen)))
            }
            Some(ix) => {
                let cell = self.cells().get(ix);
                cell.map(|cell| (Box::new(cell.quick.action()) as _, true))
            }
        };
        let Some(run) = run else {
            return self.close(window, cx);
        };
        let (subject, back, alone) = (self.subject.clone(), self.back.clone(), self.alone);
        let ticked = self.ticked;
        let _gone = self.workspace.update(cx, |w, cx| {
            w.close_menu(back.as_ref(), window, cx);
            // What it was about has left the list since. The entry would
            // select the menu's row, and act on that instead (B1421).
            w.settle_nav_ticks();
            if w.menu_on_ticks(&subject, alone) != ticked {
                w.status = Some("Refused: what was selected is not in this list any more".into());
                return cx.notify();
            }
            w.run_from_menu(&subject, run, alone, back, window, cx);
        });
    }

    /// The entries' IDs, and the selected one's place.
    #[cfg(test)]
    pub(super) fn shown(&self) -> (Vec<&'static str>, usize) {
        let selected = self.quick_at.map_or(self.selected, |_| usize::MAX);
        (self.items.iter().map(|i| i.id).collect(), selected)
    }

    /// The quick reactions, each with whether the account sent it, and the
    /// selected one's place.
    #[cfg(test)]
    pub(super) fn quick_shown(&self) -> (Vec<(String, bool)>, Option<usize>) {
        let cells = self.cells().iter();
        let cells = cells.map(|c| (c.quick.key.clone(), c.own));
        (cells.collect(), self.quick_at)
    }

    /// The line of quick reactions, and the one that parts it from the
    /// entries.
    fn render_quick(&self, cx: &Context<'_, Self>) -> Option<AnyElement> {
        let t = &self.tokens;
        let (at, cells) = self.quick.as_ref()?;
        let workspace = self.workspace.upgrade()?;
        let ws = workspace.read(cx);
        let count = cells.len();
        let drawn = cells.iter().enumerate().map(|(ix, cell)| {
            let selected = self.quick_at == Some(ix);
            let menu = cx.entity().downgrade();
            let button = ws.quick_button(
                &format!("menu-{}", cell.id),
                &cell.quick,
                (at.account, at.room),
                self.back.clone(),
            );
            let selector = format!("menu-{}", cell.id);
            button
                .debug_selector(move || selector)
                .role(Role::MenuItemCheckBox)
                .aria_toggled(cell.own.into())
                .keys_on(selected)
                .aria_position_in_set(ix + 1)
                .aria_size_of_set(count)
                .pressable(
                    format!("kyubi.menu.{}", cell.id),
                    cx.listener(move |this, _, window, cx| {
                        this.select_quick(ix, cx);
                        this.at_home(window, cx, Self::confirm);
                    }),
                )
                .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                    let _gone = menu.update(cx, |this, cx| {
                        this.select_quick(ix, cx);
                        this.at_home(window, cx, Self::confirm);
                    });
                })
                // Not where the menu opened under a resting pointer: `enter`
                // sends no reaction nobody pointed at.
                .on_mouse_move(cx.listener(move |this, _, _, cx| this.select_quick(ix, cx)))
                .min_w(scaled(28.))
                .h(scaled(28.))
                .px(scaled(3.))
                .rounded(RADIUS_CONTROL)
                .border(OUTLINE)
                .border_color(gpui::transparent_black())
                .when(cell.own, |d| {
                    d.border_color(t.accent).bg(t.mention_highlight)
                })
                .when(selected, |d| d.bg(t.selection))
        });
        let line = div().flex_none().h(px(1.)).mx(scaled(4.)).my(scaled(4.));
        let row = div()
            .flex()
            .flex_row()
            .gap(scaled(2.))
            .px(scaled(3.))
            .children(drawn);
        Some(
            div()
                .flex_none()
                .child(row)
                .child(line.bg(t.divider))
                .into_any_element(),
        )
    }

    fn render_item(&self, ix: usize, item: &Item, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        if item.action.is_none() {
            // Read with the entries around it; no key and no press selects it.
            return div()
                .id(SharedString::from(format!("menu-item-{}", item.name())))
                .debug_selector(|| format!("menu-item-{}", item.name()))
                .role(Role::MenuItem)
                .aria_label(item.label.label.clone())
                .accessibility_id(format!("kyubi.menu.item.{}", item.name()))
                .aria_position_in_set(ix + 1)
                .aria_size_of_set(self.items.len())
                .px(scaled(9.))
                .py(spaced(4.))
                .text_size(scaled(12.5))
                .text_color(t.text_muted)
                .truncate()
                .child(crate::emoji::text(item.label.drawn.clone()))
                .into_any_element();
        }
        let selected = self.quick_at.is_none() && ix == self.selected;
        let keys = self.keys.get(ix).cloned().flatten();
        let menu = cx.entity().downgrade();
        let key = item.name();
        let drawn = item.tab.and_then(|tab| {
            let workspace = self.workspace.upgrade()?;
            Some(workspace.read(cx).listed_tab(tab.panel, tab.mixed))
        });
        let (avatar, spoken, mark) = drawn.map_or((None, None, None), |drawn| {
            (Some(drawn.avatar), Some(drawn.label), drawn.mark)
        });
        let shown = item.tab.is_some_and(|tab| tab.shown);
        div()
            .id(SharedString::from(format!("menu-item-{key}")))
            .role(Role::MenuItem)
            .aria_label(spoken.unwrap_or_else(|| item.label.label.clone().into()))
            .keys_on(selected)
            .aria_position_in_set(ix + 1)
            .aria_size_of_set(self.items.len())
            .when_some(
                keys.clone(),
                gpui::StatefulInteractiveElement::aria_keyshortcuts,
            )
            .pressable(
                format!("kyubi.menu.item.{key}"),
                cx.listener(move |this, _, window, cx| {
                    this.select(ix, cx);
                    this.at_home(window, cx, Self::confirm);
                }),
            )
            // As the palette's entries have it, and for the same reason.
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                let _gone = menu.update(cx, |this, cx| {
                    this.select(ix, cx);
                    this.at_home(window, cx, Self::confirm);
                });
            })
            // The pointer and the keys move one selection.
            .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                if *over {
                    this.select(ix, cx);
                }
            }))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(20.))
            .px(scaled(9.))
            .py(spaced(4.))
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(12.5))
            .text_color(t.text)
            .when(selected, |d| d.bg(t.selection))
            .when(avatar.is_some(), |d| d.gap(scaled(8.)))
            .children(avatar)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .when(shown, |d| d.font_weight(FontWeight::SEMIBOLD))
                    .child(crate::emoji::text(item.label.drawn.clone())),
            )
            .children(mark)
            .children(keys.map(|keys| {
                div()
                    .flex_none()
                    .font_family(fonts::code())
                    .text_size(scaled(10.5))
                    .text_color(t.text_muted)
                    .child(keys)
            }))
            .into_any_element()
    }
}

impl ContextMenu {
    /// The menu, in the window it is of or in its `own`, where that is the
    /// focus there.
    pub(super) fn sheet(
        &self,
        own: Option<&FocusHandle>,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> AnyElement {
        let t = &self.tokens;
        let mut rows = Vec::with_capacity(self.items.len());
        for (ix, item) in self.items.iter().enumerate() {
            if item.starts_group {
                let line = div().flex_none().h(px(1.)).mx(scaled(4.)).my(scaled(4.));
                rows.push(line.bg(t.divider).into_any_element());
            }
            rows.push(self.render_item(ix, item, cx));
        }
        // The quick reactions stand in one line, however many they are, and in
        // one element with the first entry: what brings that one into sight
        // brings them too.
        let quick = self.render_quick(cx);
        let widest = quick.is_none().then(|| scaled(WIDTH.1));
        if let (Some(quick), Some(first)) = (quick, rows.first_mut()) {
            let both = div().flex_none().flex().flex_col().child(quick);
            let entry = std::mem::replace(first, gpui::Empty.into_any_element());
            *first = both.child(entry).into_any_element();
        }
        let height = window.viewport_size().height - px(2. * MARGIN);
        let menu = div()
            .id("context-menu")
            .role(Role::Menu)
            .aria_label(self.label)
            .accessibility_id("kyubi.menu")
            .debug_selector(|| "context-menu".to_owned())
            .key_context(CONTEXT)
            .track_focus(own.unwrap_or(&self.focus))
            .relative()
            .child(crate::paint::overlay_mark())
            .occlude()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .flex()
            .flex_col()
            .p(scaled(5.))
            .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
                this.step(GridStep::Down, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
                this.step(GridStep::Up, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SelectLeft, _, cx| {
                this.step(GridStep::Left, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::SelectRight, _, cx| {
                this.step(GridStep::Right, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Confirm, w, cx| {
                this.at_home(w, cx, Self::confirm);
            }))
            .on_action(cx.listener(|this, _: &actions::Close, w, cx| {
                this.at_home(w, cx, Self::close);
            }))
            .children(rows)
            // Its entries act on the selected text.
            .keep_text_selection("keep-text");
        // The system draws the edge of a menu in a window of its own.
        if own.is_some() {
            let (ground, _) = t.menu_sheet();
            return menu.size_full().bg(ground).into_any_element();
        }
        menu.min_w(scaled(WIDTH.0))
            .when_some(widest, gpui::Styled::max_w)
            .max_h(height)
            .bg(t.overlay)
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .floats()
            .children(self.tells_place(cx))
            .when(self.is_lifted(), |menu| menu.opacity(0.))
            // A press outside closes the menu and then acts where it fell,
            // as it does for the palette (B70).
            .on_mouse_down_out(cx.listener(|this, _, w, cx| this.close(w, cx)))
            .into_any_element()
    }
}

impl Render for ContextMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // The binding in force where the focus was, as the palette has it.
        let keys = |item: &Item| {
            let (action, back) = (item.action.as_ref()?, self.back.as_ref()?);
            a11y::shortcut(action.as_ref(), back, window, cx)
        };
        self.keys = self.items.iter().map(keys).collect();
        let sheet = self.sheet(None, window, cx);
        let corner = RADIUS_OVERLAY.to_pixels(window.rem_size());
        let menu = pointed(self.at, px(MARGIN), corner, &self.tokens, sheet);
        if self.is_lifted() {
            menu.without_tip()
        } else {
            menu
        }
    }
}
