// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Reading a room before joining it
//! ([D730, D731](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Reading a room before joining](../../../../docs/ui-and-keyboard.md#reading-a-room-before-joining)).
//!
//! `preview::Open` is offered wherever the window names a room the account
//! may not be in: the question before a link's room is joined, a room of a
//! space in its browser, the address in the dialog that joins a room, and
//! an invitation. It asks the account of that panel, and no other (D11),
//! and nothing is asked before it. The actor answers once the homeserver's
//! summary of the room came; then the preview opens as an event panel
//! (`focused.rs`, D68), whose rows, selection, links and media it shares,
//! with a head of its own: the room, the account that reads, what the panel
//! says and the way in.
//!
//! What may be asked for and what the panel says are the core's
//! (`kyubi_core::room_preview`), which the actor holds
//! (`kyubi_matrix::account::room_preview`); this file words it. A preview
//! asks for older messages only on `preview::LoadOlder`, never by itself as
//! a scroll nears the start.
//!
//! No room name, address or topic is logged or named in a status line.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement, IntoElement as _, ParentElement as _,
    Role, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::knocking;
use kyubi_core::layout::PanelId;
use kyubi_core::room_preview::{Act, Request, Says};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::knocking::Place;
use kyubi_matrix::account::room_preview::{
    Found, PreviewCommand, PreviewError, PreviewOf, PreviewOutcome, PreviewState, RoomAbout,
};
use kyubi_matrix::account::rows::{Membership, RoomKey, RowKey};
use kyubi_matrix::account::spaces::{self, JoinRule};
use tokio::sync::oneshot;

use super::create_join::Arriving;
use super::focused::EVENT_VIEW;
use super::knocking::{From as Asking, Wish};
use super::link_opener::{LINK_WAITS, LinkAsk};
use super::put_out::core_membership;
use super::saved_layouts::AskedAt;
use super::space_browser::core_rule;
use super::space_rows::{dotted, members_text, standing};
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::typed_in::Stand;
use super::{PanelKind, Workspace, id_draw};
use crate::accounts::Reader;
use crate::snapshot::RoomPreviewSnap;
use crate::theme::{OUTLINE, scaled};
use crate::views::ViewKind;

/// The actions of a preview (D25).
pub mod actions {
    gpui::actions!(
        preview,
        [
            /// Read the latest messages of the room a link's question, a
            /// space's list, the join dialog or an invitation names, before
            /// joining it, where anyone may read them.
            Open,
            /// Join the room the focused preview shows, or accept the
            /// invitation to it, or ask to join it. Once the account is in
            /// the room, or has asked, go to it.
            Join,
            /// Ask for the newest messages of the focused preview again.
            Reload,
            /// Ask for older messages of the focused preview.
            LoadOlder,
        ]
    );
}

/// Listens to the actions above on the workspace's root.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &mut Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Open, window, cx| {
        this.open_preview(window, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Join, window, cx| {
        this.preview_join(window, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::Reload, _, cx| {
        this.preview_ask(Act::Reload, cx);
    }))
    .on_action(cx.listener(|this, _: &actions::LoadOlder, _, cx| {
        this.preview_ask(Act::Older, cx);
    }))
}

/// What a preview's panel holds beside its rows.
#[derive(Default)]
pub(super) struct PreviewPanel {
    /// How the preview stands, as the actor last said.
    state: Option<PreviewState>,
    /// Why a preview that was brought back did not load, while nothing is
    /// known of its room.
    gone: Option<PreviewError>,
    /// The number of the last time the whole preview was asked for again,
    /// while that waits for its answer. What was read stays until then.
    again: Option<u64>,
    /// Whether the account has another connection than the one that read
    /// what is shown, which stays until the user loads it again.
    cut: bool,
    /// The number of the join under way.
    joining: Option<u64>,
}

impl PreviewPanel {
    /// What the last summary said of the room.
    pub(super) fn about(&self) -> Option<&RoomAbout> {
        self.state.as_ref()?.about.as_ref()
    }

    /// What the panel says.
    fn says(&self) -> Says {
        match (self.gone, &self.state) {
            (Some(PreviewError::NoSuchRoom), _) => Says::NoSuchRoom,
            (Some(_), _) => Says::SummaryFailed,
            // What it waited for does not come any more.
            (None, Some(state))
                if self.cut && self.again.is_none() && state.says == Says::Loading =>
            {
                Says::SummaryFailed
            }
            (None, None) if self.cut && self.again.is_none() => Says::SummaryFailed,
            (None, Some(state)) => state.says,
            (None, None) => Says::Loading,
        }
    }

    /// The request under way.
    fn asking(&self) -> Option<Request> {
        if self.again.is_some() {
            return Some(Request::Summary);
        }
        self.state.as_ref()?.asking.filter(|_| !self.cut)
    }

    /// Whether the actor's task for it has ended, so that it has to be asked
    /// for as a whole again: nothing could be learnt of the room, the
    /// account has another connection, or it was in the room.
    fn ended(&self) -> bool {
        self.gone.is_some()
            || self.cut
            || self
                .state
                .as_ref()
                .is_some_and(|state| state.says == Says::Joined)
    }

    /// Whether older messages may be asked for.
    fn older(&self) -> bool {
        !self.ended()
            && self.again.is_none()
            && self.state.as_ref().is_some_and(|state| state.older)
    }
}

/// What the way into a room is.
#[derive(Clone, Copy, PartialEq, Eq)]
enum WayIn {
    /// The account is in it already.
    Go,
    /// It is invited.
    Accept,
    /// It may try to join.
    Join,
    /// It can ask to join.
    Ask,
    /// It has asked, and nobody has answered yet.
    Waiting,
    /// Nothing it can do here.
    None,
}

impl WayIn {
    /// The word on its button, and its name in a snapshot.
    const fn words(self) -> Option<(&'static str, &'static str)> {
        match self {
            Self::Go => Some(("Go to the room", "go")),
            Self::Accept => Some(("Accept", "accept")),
            Self::Join => Some(("Join", "join")),
            Self::Ask => Some(("Ask to join…", "ask")),
            Self::Waiting => Some(("Go to your request", "waiting")),
            Self::None => None,
        }
    }
}

/// The preview that was asked for and has no panel yet.
pub(super) struct Asked {
    /// Its number, the context key its panel gets.
    number: u64,
    account: usize,
    of: PreviewOf,
    from: From,
    /// Where the user was.
    at: AskedAt,
    /// For a name in a change, the rest of it: the composer, the keys and the
    /// message that was selected.
    stand: Option<(Stand, Option<RowKey>)>,
}

/// Where a preview was asked for.
#[derive(Clone, PartialEq, Eq)]
enum From {
    /// The question before a link's room is joined, in this panel.
    Link { panel: PanelId, href: String },
    /// The dialog that joins a room, by its number.
    Dialog(u64),
    /// A space's browser, or an invitation.
    Panel,
    /// What a change of a room names, by a press on it (D1408).
    Named,
}

/// What a panel that shows messages says in their place, or beside them.
const fn says_text(says: Says) -> Option<&'static str> {
    match says {
        Says::Loading => Some("Loading the messages…"),
        Says::Joined => Some("This account has joined the room."),
        Says::NoSuchRoom => {
            Some("The homeserver knows no such room, or does not show it to this account.")
        }
        Says::SummaryFailed => Some("The homeserver gave no answer about the room."),
        Says::MembersOnly => Some("Only members can read this room."),
        Says::NotGiven => Some(
            "Anyone may read this room, but this account's homeserver gave no messages. Most \
             likely nobody on it has joined the room.",
        ),
        Says::MessagesFailed => Some("The messages could not be loaded."),
        Says::Empty => Some("The room has no messages that anyone may read."),
        Says::NoneYet => Some("No messages found so far."),
        Says::Shown => None,
    }
}

/// [`says_text`] of a space, which has no messages to speak of.
const fn space_says_text(says: Says) -> Option<&'static str> {
    match says {
        Says::Loading => Some("Loading the space…"),
        Says::Joined => Some("This account has joined the space."),
        Says::NoSuchRoom => {
            Some("The homeserver knows no such space, or does not show it to this account.")
        }
        Says::SummaryFailed => Some("The homeserver gave no answer about the space."),
        _ => None,
    }
}

/// What a snapshot calls what the panel says.
const fn says_name(says: Says) -> &'static str {
    match says {
        Says::Loading => "loading",
        Says::Joined => "joined",
        Says::NoSuchRoom => "no_such_room",
        Says::SummaryFailed => "summary_failed",
        Says::MembersOnly => "members_only",
        Says::NotGiven => "not_given",
        Says::MessagesFailed => "messages_failed",
        Says::Empty => "empty",
        Says::NoneYet => "none_yet",
        Says::Shown => "shown",
    }
}

/// What a snapshot calls a request.
const fn request_name(request: Request) -> &'static str {
    match request {
        Request::Summary => "summary",
        Request::Newest => "newest",
        Request::Older => "older",
    }
}

impl Workspace {
    /// The question panel `panel` asks about a link.
    fn link_ask(&self, panel: u64) -> Option<&LinkAsk> {
        self.timeline_ui.get(&panel)?.link.as_ref()
    }

    /// Drops the question whether to join the room `href` names, which
    /// `panel` asks: its preview opened, and offers the join itself.
    fn drop_join_question(&mut self, panel: PanelId, href: &str) {
        if let Some(ui) = self.timeline_ui.get_mut(&panel.raw()) {
            ui.link
                .take_if(|ask| matches!(ask, LinkAsk::Join { href: asked } if asked == href));
        }
    }

    /// The room `preview::Open` is about: the account, the room as it was
    /// met, and where.
    fn preview_target(&self, cx: &gpui::App) -> Result<(usize, PreviewOf, From), &'static str> {
        const NONE: &str = "Refused: choose a room this account has not joined";
        let focused = self.layout.focused_panel();
        match self.panel_kind(focused) {
            _ if self.link_asking(focused.raw()) => {
                let account = self.message_panel(focused).ok_or(NONE)?.account;
                match self.link_ask(focused.raw()) {
                    Some(LinkAsk::Join { href }) => Ok((
                        account,
                        PreviewOf::Link(href.clone()),
                        From::Link {
                            panel: focused,
                            href: href.clone(),
                        },
                    )),
                    _ => Err("Refused: the question is not about joining a room"),
                }
            }
            PanelKind::View(ViewKind::Navigator) if self.creating() => {
                let (account, id, href) = self
                    .create_address(cx)
                    .ok_or("Refused: type a room's address first")?;
                Ok((account, PreviewOf::Link(href), From::Dialog(id)))
            }
            PanelKind::View(ViewKind::Navigator) => {
                let row = self.nav_selected().ok_or(NONE)?;
                let account = self.nav.account;
                self.not_joined_yet(account, row.room)
                    .then_some((account, PreviewOf::Room(row.room), From::Panel))
                    .ok_or(NONE)
            }
            PanelKind::Timeline(account, room) if self.not_joined_yet(account, room) => {
                Ok((account, PreviewOf::Room(room), From::Panel))
            }
            PanelKind::SpaceBrowser(context) => {
                let (account, browser, room) = self.browser_room(context).ok_or(NONE)?;
                Ok((account, PreviewOf::Child { browser, room }, From::Panel))
            }
            _ => Err(NONE),
        }
    }

    /// Whether `preview::Open` has a room to be about.
    pub(super) fn preview_offered(&self, cx: &gpui::App) -> bool {
        self.preview_target(cx).is_ok()
    }

    /// `preview::Open`: asks the account of the panel for a preview of the
    /// room it names, and opens it once the homeserver said what the room
    /// is.
    pub(super) fn open_preview(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.data_revision += 1;
        cx.notify();
        let (account, of, from) = match self.preview_target(cx) {
            Ok(target) => target,
            Err(why) => {
                self.status = Some(StatusLine::refused(why));
                return;
            }
        };
        self.ask_for_preview(account, of, from, window, cx);
    }

    /// Opens the preview of `room`, which a line of a room's changes names and
    /// `account` is not in: of what its link `of` names.
    pub(super) fn preview_named(
        &mut self,
        account: usize,
        room: RoomKey,
        of: PreviewOf,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.data_revision += 1;
        cx.notify();
        if let Some(open) = self.focused.preview_of(account, room) {
            self.show_preview_panel(open, window, cx);
            return;
        }
        self.ask_for_preview(account, of, From::Named, window, cx);
    }

    /// Asks `account` for a preview `of` a room, from where the user is, in
    /// place of one that was asked for and has no panel yet.
    fn ask_for_preview(
        &mut self,
        account: usize,
        of: PreviewOf,
        from: From,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(asked) = &self.preview_asked {
            if asked.account == account && asked.of == of {
                self.status = Some(StatusLine::refused(
                    "Refused: the homeserver has not answered yet",
                ));
                return;
            }
            let (account, number, from) = (asked.account, asked.number, asked.from.clone());
            self.close_preview(account, number);
            if let From::Dialog(id) = from {
                self.set_dialog_waiting(id, false);
            }
        }
        // A room whose preview is open already is not asked about again.
        if let PreviewOf::Child { room, .. } | PreviewOf::Room(room) = of
            && let Some(open) = self.focused.preview_of(account, room)
        {
            self.show_preview_panel(open, window, cx);
            return;
        }
        let number = self.next_context;
        self.next_context += 1;
        let Some(answer) = self.ask_preview(account, number, of.clone()) else {
            return;
        };
        self.status = None;
        self.notice = Some("Asking the homeserver about the room…".into());
        if let From::Dialog(id) = from {
            self.set_dialog_waiting(id, true);
        }
        let panel = self.layout.focused_panel();
        let stand =
            (from == From::Named).then(|| (self.stand(panel, window, cx), self.chosen_in(panel)));
        self.preview_asked = Some(Asked {
            number,
            account,
            of,
            from,
            at: self.asked_at(panel),
            stand,
        });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(PreviewError::Closed));
            let _updated = this.in_place(cx, |this, window, cx| {
                this.preview_opened(number, outcome, window, cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks `account`'s actor for preview `number`.
    fn ask_preview(
        &mut self,
        account: usize,
        number: u64,
        of: PreviewOf,
    ) -> Option<oneshot::Receiver<PreviewOutcome<Found>>> {
        let (done, answer) = oneshot::channel();
        let sent = self.send_preview(
            account,
            PreviewCommand::Open {
                preview: number,
                of,
                done,
            },
        );
        if !sent {
            self.status = Some(StatusLine::refused("Refused: the account has stopped"));
        }
        sent.then_some(answer)
    }

    /// Sends a preview's command to `account`'s actor. Whether it took it.
    fn send_preview(&self, account: usize, command: PreviewCommand) -> bool {
        self.accounts
            .get(account)
            .filter(|model| !model.removed)
            .is_some_and(|model| model.handle.command(Command::RoomPreview(command)).is_ok())
    }

    /// Has the actor send preview `number` whole again.
    pub(super) fn resend_preview(&self, account: usize, number: u64) {
        let _sent = self.send_preview(account, PreviewCommand::Show { preview: number });
    }

    /// Has the actor end preview `number` and drop its messages.
    pub(super) fn close_preview(&self, account: usize, number: u64) {
        let _sent = self.send_preview(account, PreviewCommand::Close { preview: number });
    }

    /// What came of `preview::Open`.
    fn preview_opened(
        &mut self,
        number: u64,
        outcome: PreviewOutcome<Found>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Another preview was asked for meanwhile.
        let Some(asked) = self.preview_asked.take_if(|asked| asked.number == number) else {
            return;
        };
        self.notice = None;
        let Asked { account, from, .. } = &asked;
        let account = *account;
        let found = match outcome {
            Ok(found) => found,
            Err(why) => {
                if let From::Dialog(id) = *from {
                    self.preview_failed_in_dialog(id, &why.to_string());
                } else {
                    self.status = Some(StatusLine::failed(format!("No preview: {why}")));
                }
                return;
            }
        };
        if let From::Dialog(id) = *from {
            self.set_dialog_waiting(id, false);
        }
        let shown = self.still_shows(asked.at.at, cx);
        if !shown || !self.preview_awaited(&asked, window, cx) {
            self.close_preview(account, number);
            if shown {
                self.notice =
                    Some("No preview opened: you went on before the homeserver answered".into());
            }
            return;
        }
        match from {
            From::Dialog(id) => {
                self.close_create_dialog(*id, window, cx);
            }
            From::Link { panel, href } => self.drop_join_question(*panel, href),
            From::Panel | From::Named => {}
        }
        if found.joined {
            self.status = None;
            let space = self.listed_space(account, found.room);
            self.go_to_joined(account, found.room, space, window, cx);
            return;
        }
        if let Some(open) = self.focused.preview_of(account, found.room) {
            self.close_preview(account, number);
            self.show_preview_panel(open, window, cx);
            return;
        }
        self.make_focused(number, account, found.room, None);
        if self.show_preview_panel(number, window, cx) {
            // What the actor sent before the panel was there is lost on it.
            self.resend_preview(account, number);
        }
    }

    /// Whether the user still waits for the preview they `asked` for: they
    /// are where they asked, nothing else has the keys, and what is chosen
    /// there is the same room. Focus moves only on what the user does (D11),
    /// and the next key may be the one that joins.
    fn preview_awaited(&mut self, asked: &Asked, window: &Window, cx: &gpui::App) -> bool {
        // A line that names a room stands beside a composer: the keys stay
        // with who went on to write or to another message.
        let same = match &asked.stand {
            Some((stand, chosen)) => {
                self.stands(stand, window, cx) && self.chosen_in(asked.at.at.panel) == *chosen
            }
            None => self.preview_target(cx).is_ok_and(|(account, of, from)| {
                account == asked.account && of == asked.of && from == asked.from
            }),
        };
        // The dialog that asked has the keys, and gives them up for this.
        let dialog = self
            .navigator
            .create
            .take_if(|_| matches!(asked.from, From::Dialog(_)));
        let there = same && self.still_asking(asked.at);
        if dialog.is_some() {
            self.navigator.create = dialog;
        }
        there
    }

    /// The message that is selected in `panel`.
    fn chosen_in(&self, panel: PanelId) -> Option<RowKey> {
        self.selected_row_in(self.message_panel(panel)?)
    }

    /// Whether `account` lists `room` as a space.
    pub(super) fn listed_space(&self, account: usize, room: RoomKey) -> bool {
        self.accounts
            .get(account)
            .and_then(|model| model.rooms.iter().find(|entry| entry.room == room))
            .is_some_and(|entry| entry.space)
    }

    /// Goes to a room the account is in: to its timeline, or to the tab of a
    /// space, which has none.
    pub(super) fn go_to_joined(
        &mut self,
        account: usize,
        room: RoomKey,
        space: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !space {
            return self.show_room_later(account, room, window, cx);
        }
        if self.nav.account != account {
            self.browse_account(account, cx);
        }
        self.navigator.arriving = Some(Arriving::new(account, room, true));
        self.settle_arrival(cx);
    }

    /// Goes to the panel of preview `number`, which opens where the layout
    /// core puts it (D8). Whether it is there.
    fn show_preview_panel(
        &mut self,
        number: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let from = self.layout.focused_panel();
        self.focused
            .account_of(number)
            .is_some_and(|account| self.open_focused_panel(from, account, number, window, cx))
    }

    /// Asks for preview `number` as a whole again: its panel came back, or
    /// its task has ended ([`PreviewPanel::ended`]). The room is the one it
    /// was of. What was read of it stays until the answer, and after one
    /// that failed.
    pub(super) fn ask_preview_again(
        &mut self,
        account: usize,
        number: u64,
        cx: &mut Context<'_, Self>,
    ) {
        let answer = self.ask_preview(account, number, PreviewOf::Again);
        let ask = self.next_context;
        self.next_context += 1;
        let Some(panel) = self.focused.preview_mut(number) else {
            return;
        };
        let Some(answer) = answer else {
            if panel.state.is_none() {
                panel.gone = Some(PreviewError::Closed);
            }
            return;
        };
        panel.gone = None;
        panel.again = Some(ask);
        cx.spawn(async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(PreviewError::Closed));
            let _updated = this.update(cx, |this, cx| {
                this.preview_came_again((account, number), ask, outcome);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// What came of asking for a preview again, the `ask`th thing asked. An
    /// answer to an earlier time says nothing of the last one.
    fn preview_came_again(
        &mut self,
        (account, number): (usize, u64),
        ask: u64,
        outcome: PreviewOutcome<Found>,
    ) {
        let Some(panel) = self.focused.preview_mut(number) else {
            return;
        };
        if panel.again.take_if(|last| *last == ask).is_none() {
            return;
        }
        match outcome {
            Ok(found) => {
                panel.cut = false;
                // Its task has ended with that, and says nothing itself.
                if found.joined
                    && let Some(state) = &mut panel.state
                {
                    state.says = Says::Joined;
                }
                self.resend_preview(account, number);
            }
            Err(why) if panel.state.is_none() => panel.gone = Some(why),
            Err(why) => {
                self.status = Some(StatusLine::failed(format!("Not loaded again: {why}")));
            }
        }
    }

    /// The account of preview `number` has another actor, which holds nothing
    /// of it. Nothing is asked for it before the user does (D731).
    pub(super) fn preview_cut(&mut self, number: u64) {
        if let Some(panel) = self.focused.preview_mut(number) {
            panel.cut = true;
            panel.joining = None;
        }
    }

    /// Takes how a preview stands from account `index`'s actor.
    pub(super) fn preview_event(&mut self, index: usize, state: PreviewState) {
        if self.focused.account_of(state.preview) != Some(index) {
            return;
        }
        if let Some(PanelKind::Event(account, room, _)) = self.focused.kind(state.preview)
            && let Some(about) = &state.about
        {
            self.learn_room(account, room, about);
        }
        let Some(panel) = self.focused.preview_mut(state.preview) else {
            return;
        };
        let failed = panel.state.as_ref().and_then(|before| before.failed);
        // Where the messages before stay on screen, the panel itself does
        // not say that asking again came to nothing.
        let told = state.says == Says::Shown || state.says == Says::NoneYet;
        let news = state.failed.filter(|_| told && failed.is_none());
        panel.state = Some(state);
        if let Some(request) = news {
            self.status = Some(StatusLine::failed(match request {
                Request::Older => "Older messages could not be loaded",
                Request::Summary | Request::Newest => {
                    "The messages could not be loaded again: these are the ones from before"
                }
            }));
        }
    }

    /// Whether `panel` is the preview of a room its account has not joined.
    pub(super) fn is_preview(&self, panel: PanelId) -> bool {
        matches!(self.panel_kind(panel), PanelKind::Event(.., focus)
            if self.focused.preview(focus).is_some())
    }

    /// The focused preview: its account, its room and its number.
    pub(super) fn previewed(&self) -> Option<(usize, RoomKey, u64)> {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Event(account, room, focus) if self.focused.preview(focus).is_some() => {
                Some((account, room, focus))
            }
            _ => None,
        }
    }

    /// Whether older messages of the focused preview may be asked for.
    pub(super) fn preview_has_older(&self) -> bool {
        self.previewed()
            .and_then(|(.., focus)| self.focused.preview(focus))
            .is_some_and(PreviewPanel::older)
    }

    /// Whether `preview::Join` has something to do.
    pub(super) fn preview_joinable(&self) -> bool {
        self.previewed()
            .is_some_and(|(account, room, focus)| self.way_in(account, room, focus) != WayIn::None)
    }

    /// `preview::Reload` and `preview::LoadOlder`.
    fn preview_ask(&mut self, act: Act, cx: &mut Context<'_, Self>) {
        self.data_revision += 1;
        cx.notify();
        let Some((account, _, focus)) = self.previewed() else {
            self.status = Some(StatusLine::refused("Refused: go to a room's preview first"));
            return;
        };
        let Some(panel) = self.focused.preview(focus) else {
            return;
        };
        if act == Act::Older && !panel.older() {
            self.status = Some(StatusLine::refused(
                "Refused: there is nothing older to load",
            ));
            return;
        }
        if panel.asking().is_some() {
            self.status = Some(StatusLine::refused(
                "Refused: the homeserver has not answered yet",
            ));
            return;
        }
        self.status = None;
        if panel.ended() {
            self.ask_preview_again(account, focus, cx);
            return;
        }
        let sent = self.send_preview(
            account,
            PreviewCommand::Ask {
                preview: focus,
                act,
            },
        );
        if !sent {
            self.status = Some(StatusLine::refused("Refused: the account has stopped"));
        }
    }

    /// What the way into the previewed room is. The core says what the
    /// account can do (KN-1); a room that takes only people somebody invited
    /// offers nothing.
    fn way_in(&self, account: usize, room: RoomKey, focus: u64) -> WayIn {
        let offered = self.offers_for(account, room);
        if self.membership_of(account, room) == Some(Membership::Joined) {
            return WayIn::Go;
        }
        if offered.accept {
            return WayIn::Accept;
        }
        let Some(panel) = self.focused.preview(focus) else {
            return WayIn::None;
        };
        let Some(rule) = panel.about().map(|about| about.join_rule) else {
            return WayIn::None;
        };
        let membership = self.membership_of(account, room).map(core_membership);
        match (knocking::way_in(core_rule(rule), membership, false), rule) {
            (knocking::WayIn::Waiting, _) => WayIn::Waiting,
            // The actor that would send it knows nothing of the preview yet.
            _ if panel.cut || panel.says() == Says::NoSuchRoom => WayIn::None,
            (knocking::WayIn::Ask, _) => WayIn::Ask,
            (
                knocking::WayIn::Join,
                JoinRule::Public | JoinRule::Restricted | JoinRule::KnockRestricted,
            ) => WayIn::Join,
            _ => WayIn::None,
        }
    }

    /// `preview::Join`: joins the previewed room, or accepts the invitation
    /// to it, or goes to it where the account is in it already.
    fn preview_join(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.data_revision += 1;
        cx.notify();
        let Some((account, room, focus)) = self.previewed() else {
            self.status = Some(StatusLine::refused("Refused: go to a room's preview first"));
            return;
        };
        let panel = self.layout.focused_panel();
        if self.knocking.question(panel.raw()).is_some() {
            return self.refuse(LINK_WAITS, cx);
        }
        match self.way_in(account, room, focus) {
            WayIn::Go => self.enter_previewed(account, room, focus, window, cx),
            WayIn::Accept => {
                self.ask_membership(
                    kyubi_matrix::account::membership::MembershipAsk::Accept,
                    window,
                    cx,
                );
            }
            WayIn::None => {
                self.status = Some(StatusLine::refused(
                    "Refused: this account cannot join the room by itself",
                ));
            }
            WayIn::Join => self.send_preview_join(account, focus, window, cx),
            WayIn::Ask => {
                let stand = self.stand(panel, window, cx);
                self.ask_from_preview(account, focus, (stand, false), window, cx);
            }
            WayIn::Waiting => self.show_room(account, room, window, cx),
        }
    }

    /// Asks to join the room of preview `focus`. `stand` is where the user
    /// was when they pressed the button, `refused` whether a join was
    /// refused since.
    fn ask_from_preview(
        &mut self,
        account: usize,
        focus: u64,
        (stand, refused): (Stand, bool),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let wish = Wish {
            panel: self.layout.focused_panel().raw(),
            account,
            place: Place::Preview(focus),
            join_refused: refused,
            reason: String::new(),
            from: Asking::Panel(Box::new(stand)),
        };
        self.ask_to_knock(wish, window, cx);
    }

    fn send_preview_join(
        &mut self,
        account: usize,
        focus: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let ask = self.next_context;
        self.next_context += 1;
        let Some(panel) = self.focused.preview_mut(focus) else {
            return;
        };
        if panel.joining.is_some() {
            self.status = Some(StatusLine::refused(
                "Refused: the homeserver has not answered yet",
            ));
            return;
        }
        panel.joining = Some(ask);
        let stand = self.stand(self.layout.focused_panel(), window, cx);
        let (done, answer) = oneshot::channel();
        self.status = None;
        if !self.send_preview(
            account,
            PreviewCommand::Join {
                preview: focus,
                done,
            },
        ) {
            if let Some(panel) = self.focused.preview_mut(focus) {
                panel.joining = None;
            }
            self.status = Some(StatusLine::refused("Refused: the account has stopped"));
            return;
        }
        cx.spawn_in(window, async move |this, cx| {
            let outcome = answer.await.unwrap_or(Err(PreviewError::Closed));
            let _updated = this.in_place(cx, |this, window, cx| {
                if let Some(panel) = this.focused.preview_mut(focus) {
                    panel.joining.take_if(|last| *last == ask);
                }
                match outcome {
                    Ok(room) => {
                        this.notice = Some("Joined".into());
                        this.enter_previewed(account, room, focus, window, cx);
                    }
                    // The room may take requests all the same.
                    Err(PreviewError::JoinForbidden) => {
                        this.ask_from_preview(account, focus, (stand, true), window, cx);
                    }
                    Err(why) => {
                        this.status = Some(StatusLine::failed(format!("Not joined: {why}")));
                    }
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The account is in the previewed room: its timeline takes the
    /// preview's place where the user is still there, since focus moves only
    /// on what the user does (D11). Elsewhere the preview stays, and its
    /// button goes to the room.
    fn enter_previewed(
        &mut self,
        account: usize,
        room: RoomKey,
        focus: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.previewed().map(|(.., at)| at) != Some(focus) {
            return;
        }
        let preview = self.layout.focused_panel();
        let space = self
            .focused
            .preview(focus)
            .and_then(PreviewPanel::about)
            .map_or_else(|| self.listed_space(account, room), |about| about.space);
        self.go_to_joined(account, room, space, window, cx);
        if space {
            self.edit(window, cx, |l| l.close(preview));
        } else if self.layout.focused_panel() != preview && self.layout.group_of(preview).is_some()
        {
            // Where only asking makes a tab, the room is in its place already.
            self.edit(window, cx, |l| l.close(preview));
        }
    }

    /// The accepted invitation's preview gives its place to the timeline.
    pub(super) fn preview_joined(
        &mut self,
        account: usize,
        room: RoomKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((at, seen, focus)) = self.previewed()
            && (at, seen) == (account, room)
        {
            self.enter_previewed(account, room, focus, window, cx);
        }
    }

    /// The name of the room preview `focus` is of.
    pub(super) fn preview_name(&self, account: usize, room: RoomKey, focus: u64) -> String {
        self.focused
            .preview(focus)
            .and_then(PreviewPanel::about)
            .and_then(|about| about.name.clone())
            .or_else(|| {
                self.accounts
                    .get(account)
                    .map(|model| model.room_name(room))
            })
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| "Unnamed room".to_owned())
    }

    /// The head of preview `focus`: the room, who reads it, the way in, and
    /// what the panel says of its messages.
    pub(super) fn render_preview_head(
        &self,
        panel: PanelId,
        focus: u64,
        (account, room): (usize, RoomKey),
    ) -> Option<AnyElement> {
        let preview = self.focused.preview(focus)?;
        let model = self.accounts.get(account)?;
        let t = &self.tokens;
        let p = panel.raw();
        let base = format!("kyubi.panel.{EVENT_VIEW}.{p}.preview");
        let name = self.preview_name(account, room, focus);
        let about = preview.about();
        let membership = self.membership_of(account, room);
        let stands = match membership {
            Some(Membership::Joined) => spaces::Membership::Joined,
            Some(Membership::Invited) => spaces::Membership::Invited,
            Some(Membership::Knocked) => spaces::Membership::Knocked,
            Some(Membership::Banned) => spaces::Membership::Banned,
            Some(Membership::Left) => spaces::Membership::Left,
            None => spaces::Membership::None,
        };
        let facts = about.map(|about| {
            let members = members_text(about.members);
            dotted(&[
                if about.space { "Space" } else { "" },
                &members,
                standing(stands, about.join_rule),
                if about.encrypted { "encrypted" } else { "" },
            ])
        });
        let label = format!(
            "Preview of {name}, read as {}{}",
            model.name(Reader::Tree),
            facts
                .as_ref()
                .map_or_else(String::new, |facts| format!(": {facts}"))
        );
        let muted = || div().text_size(scaled(12.)).text_color(t.text_muted);
        let title = div()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(8.))
            .children(about.map(|about| self.held_room_face(account, about.face, &name, 28.)))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_size(scaled(14.))
                            .child(crate::emoji::text(name)),
                    )
                    .children(facts.map(|facts| muted().child(facts))),
            );
        let topic = about.and_then(|about| about.topic.clone()).map(|topic| {
            muted()
                .max_h(scaled(48.))
                .overflow_hidden()
                .child(crate::emoji::text(topic))
        });
        let reader = muted()
            .flex()
            .flex_row()
            .flex_wrap()
            .gap(scaled(4.))
            .child("Read as")
            .child(id_draw::name_or_id(
                model.drawn_name(),
                model.drawn_id().is_some(),
            ));
        let space = about.is_some_and(|about| about.space);
        let quiet = muted().child(if space {
            "Not updated by itself. Nobody in the space sees that you looked at it."
        } else {
            "Not updated by itself. Nobody in the room sees that you read it."
        });
        let says = if membership == Some(Membership::Joined) {
            Says::Joined
        } else {
            preview.says()
        };
        let text = if preview.cut && preview.again.is_none() && says != Says::Joined {
            Some("The account has a new connection. Load the messages again to go on.")
        } else if space {
            space_says_text(says)
        } else {
            says_text(says)
        };
        let line = text.map(|text| {
            div()
                .id(gpui::SharedString::from(format!("preview-{p}-says")))
                .role(Role::Status)
                .aria_label(text)
                .accessibility_id(format!("{base}.says"))
                .text_size(scaled(13.))
                .child(text)
        });
        Some(
            div()
                .id(gpui::SharedString::from(format!("preview-{p}")))
                .role(Role::Group)
                .aria_label(label)
                .accessibility_id(base.clone())
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .px(scaled(12.))
                .py(scaled(10.))
                .border_b(OUTLINE)
                .border_color(t.divider)
                .child(title)
                .children(topic)
                .child(reader)
                .child(quiet)
                .child(self.preview_buttons(p, &base, (account, room), focus, preview))
                .children(line)
                .into_any_element(),
        )
    }

    /// The buttons of a preview's head, or what it waits for.
    fn preview_buttons(
        &self,
        p: u64,
        base: &str,
        (account, room): (usize, RoomKey),
        focus: u64,
        preview: &PreviewPanel,
    ) -> gpui::Div {
        let waits = if preview.joining.is_some() || self.membership.sent((account, room)).is_some()
        {
            Some("Joining…")
        } else {
            // While nothing is shown the line below says that it loads.
            (preview.asking().is_some() && preview.says() != Says::Loading)
                .then_some("Loading messages…")
        };
        let row = div()
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.));
        if let Some(text) = waits {
            return row.child(self.waiting(format!("{base}.waiting"), text));
        }
        let way_in = self.way_in(account, room, focus);
        let loaded = preview.says() != Says::Loading;
        let space = preview.about().is_some_and(|about| about.space);
        row.children(way_in.words().map(|(word, _)| {
            let word = match way_in {
                WayIn::Go if space => "Go to the space",
                _ => word,
            };
            self.text_button(
                p,
                format!("{base}.join"),
                word,
                true,
                Box::new(actions::Join),
            )
        }))
        .when(loaded && way_in != WayIn::Go, |d| {
            d.child(self.text_button(
                p,
                format!("{base}.reload"),
                "Load again",
                false,
                Box::new(actions::Reload),
            ))
        })
        .when(preview.older() && way_in != WayIn::Go && !space, |d| {
            d.child(self.text_button(
                p,
                format!("{base}.older"),
                "Load older messages",
                false,
                Box::new(actions::LoadOlder),
            ))
        })
    }

    /// Preview `focus`'s own part of its panel's view model.
    pub(super) fn preview_snap(
        &self,
        account: usize,
        room: RoomKey,
        focus: u64,
    ) -> Option<RoomPreviewSnap> {
        let preview = self.focused.preview(focus)?;
        let about = preview.about();
        Some(RoomPreviewSnap {
            says: says_name(preview.says()),
            asking: preview.asking().map(request_name),
            failed: preview
                .state
                .as_ref()
                .and_then(|state| state.failed)
                .map(request_name),
            older: preview.older(),
            way_in: self
                .way_in(account, room, focus)
                .words()
                .map(|(_, name)| name),
            joining: preview.joining.is_some(),
            members: about.map(|about| about.members),
            topic_chars: about
                .and_then(|about| about.topic.as_deref())
                .map(|topic| topic.chars().count()),
        })
    }
}

/// The `href` of a room's address, typed or pasted; `None` where it names
/// no room.
pub(super) fn room_href(typed: &str) -> Option<String> {
    let href = super::create_join::address_link(typed);
    let uri = MatrixUri::parse_link(&href)?;
    matches!(uri.kind(), UriKind::RoomId | UriKind::RoomAlias).then_some(href)
}
