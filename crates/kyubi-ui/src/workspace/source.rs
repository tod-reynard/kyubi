// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The source panel
//! ([features-and-mscs.md, The generic fallback and view source](../../../../docs/features-and-mscs.md#the-generic-fallback-and-view-source)):
//! a timeline row's original JSON, its latest edit's JSON if any, and how
//! it was encrypted, read-only, in a panel of its own.
//!
//! The JSON is drawn in the monospace face, indented and highlighted
//! (D136). For an encrypted row the original JSON is the event as the
//! account decrypted it, and the panel also shows the `m.room.encrypted`
//! event it decrypted, which the SDK does not keep: opening the panel asks
//! the account's homeserver for it once, through the account
//! (`Command::FetchSentEvent`, egress row 1), and the panel says so while
//! it waits and when there is none.
//!
//! `timeline::ViewSource` (`g s`) on a timeline panel opens the selected
//! row's source panel where the layout core places a view beside a room
//! (`one_place.rs`, D8, D961), or focuses the one that is open. The panel's context is its own, interned for (account, room,
//! row). It shows the row as the account's mirror of the room's timeline
//! holds it, and once the mirror no longer holds the row (the room's last
//! timeline panel closed, or a rebuilt timeline has no row for its event)
//! the source it took when it opened. A rebuild gives the rows new keys,
//! and the panel moves to the row that stands for its event (`carry`). `timeline::CopySource` (`g c`, or the panel's
//! button) copies it, from the source panel or, on a timeline panel, the
//! selected row's.
//!
//! `timeline::ViewRedactedSource` (`g shift-s`) opens the same panel with
//! the source redacted ([`super::source_redacted`], D1120), and
//! `source::ToggleRedacted` (`r`) goes from one form to the other. The panel
//! draws the whole redacted text, and the copy is that text.
//! `source::ToggleRealText` (`t`) and `source::ToggleMyAccounts` (`m`) change
//! what of it is redacted; no view starts with either.
//!
//! The JSON holds Matrix identifiers, so it is drawn as text with no role
//! or label: the accessibility tree, the snapshot and the logs never hold
//! it. The snapshot says which row it is, by its interned key, and how it
//! was encrypted. A source longer than the panel scrolls: by a line with
//! `source::ScrollDown` and `source::ScrollUp` (`j` and `k`, `down` and
//! `up`), and to its start or end with `source::ScrollToTop` and
//! `source::ScrollToBottom` (`g g` and `home`, `shift-g` and `end`). Each
//! panel keeps its own scroll position; the step is pixel arithmetic
//! clamped to what the panel drew (EX-1). The paging keys are not bound
//! here, as on a timeline ([Q272](../../../../docs/open-questions.md#for-the-user)).

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

use gpui::prelude::FluentBuilder as _;
use std::ops::Range;

use gpui::{
    AnyElement, App, Context, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    ScrollHandle, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div, point,
    px,
};
use kyubi_core::layout::{AcctRef, ContextKey, PanelAccounts, PanelFacts, PanelRole, SidePlace};
use kyubi_matrix::account::actor::{Command, SentEvent};
use kyubi_matrix::account::rows::{RoomKey, RowKey, RowSource, Shield, TimelineRow};
use tokio::sync::oneshot;

use super::knocking_view::plain_name;
use super::source_redacted::{Choices, Known, others_named, redacted};
use super::status::StatusLine;
use super::{PanelKind, Workspace, trust_mark};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::clipboard;
use crate::scroll::{past_inset, scrolled};
use crate::snapshot::ModelSnap;
use crate::syntax::{Syntax, pretty_json};
use crate::theme::{OUTLINE, scaled, shape::Depth as _, spaced};

/// The source panel's view name, in snapshots and accessibility IDs.
pub(super) const SOURCE_VIEW: &str = "source";

/// The source panel's key context.
pub(super) const SOURCE_CONTEXT: &str = "EventSource";

/// The source panel's scrolling actions (D25).
pub mod actions {
    gpui::actions!(
        source,
        [
            /// Scroll the focused source or room info view down by a line.
            ScrollDown,
            /// Scroll the focused source or room info view up by a line.
            ScrollUp,
            /// Scroll the focused source or room info view to its start.
            ScrollToTop,
            /// Scroll the focused source or room info view to its end.
            ScrollToBottom,
            /// Show the focused source panel's source redacted, or as it is.
            ToggleRedacted,
            /// Keep the real text in the focused panel's redacted source, or
            /// replace its words again.
            ToggleRealText,
            /// Say in the focused panel's redacted source which other people
            /// in it are the user's own accounts, or leave that out again.
            ToggleMyAccounts,
        ]
    );
}

/// How a source panel is scrolled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Scroll {
    /// A line down.
    Down,
    /// A line up.
    Up,
    /// To the start.
    Top,
    /// To the end.
    Bottom,
}

/// What a source panel shows: a row of (account, room).
struct Shown {
    account: usize,
    room: RoomKey,
    row: RowKey,
    /// The row's source as the panel took it when it opened, for when the
    /// account's mirror no longer holds the row.
    taken: Option<Arc<RowSource>>,
    /// The event as it was sent, asked of the homeserver for an encrypted
    /// row: `None` until it is asked for.
    sent: Option<Sent>,
    /// What the user chose for the redacted form; `None` while the panel
    /// shows the source as it is.
    redacted: Option<Choices>,
}

/// One of the redacted source's choices.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Choice {
    /// Whether the real text stays.
    RealText,
    /// Whether the user's other accounts are said to be theirs.
    MyAccounts,
}

/// The redacted form of a source as it was drawn last, with what it was
/// made from: it is made again only when one of these changes.
struct Drawn {
    source: Arc<RowSource>,
    sent: Option<Arc<str>>,
    /// What it said in place of the event as it was sent.
    unsent: Option<&'static str>,
    choices: Choices,
    /// The people and accounts it was made with.
    known: Known,
    view: Rc<RedactedView>,
}

/// What a panel draws of a redacted source.
struct RedactedView {
    sections: Vec<Section>,
    /// Whether it names another account of the user's.
    others: bool,
}

/// Where the event as it was sent stands, for an encrypted row.
#[derive(Clone)]
enum Sent {
    /// Asked of the homeserver.
    Asking,
    /// What the account answered.
    Answered(SentEvent),
}

/// The workspace's source panels, by their context key.
#[derive(Default)]
pub(super) struct SourceUi {
    contexts: HashMap<u64, Shown>,
    /// Each open source panel's scroll position, by (panel, context key):
    /// a panel number a loaded workspace gives another source starts at
    /// the top.
    scrolls: HashMap<(u64, u64), ScrollHandle>,
    /// The redacted sources drawn last, by context key.
    drawn: RefCell<HashMap<u64, Drawn>>,
}

impl SourceUi {
    /// What a context key names, if it is a source panel's.
    pub(super) fn kind(&self, context: u64) -> Option<PanelKind> {
        self.contexts
            .get(&context)
            .map(|s| PanelKind::Source(s.account, s.room, context))
    }

    /// Moves the source panels that show a row of (`account`, `room`) to
    /// the row that now stands for its event, where `carried` names one
    /// (by the old key, the new): a timeline built again gives its rows new
    /// keys. A panel whose row has none keeps the source it took.
    pub(super) fn carry(&mut self, account: usize, room: RoomKey, carried: &HashMap<u64, u64>) {
        for shown in self.contexts.values_mut() {
            if shown.account == account
                && shown.room == room
                && let Some(to) = carried.get(&shown.row.0)
            {
                shown.row = RowKey(*to);
            }
        }
    }

    /// The scroll position of source panel `panel` of context `context`,
    /// once the panel was reconciled.
    pub(super) fn scroll_of(&self, panel: u64, context: u64) -> Option<&ScrollHandle> {
        self.scrolls.get(&(panel, context))
    }

    /// Drops what the source panels of a removed account took: they then
    /// show that the account holds no source.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.drawn.borrow_mut().clear();
        for shown in self.contexts.values_mut() {
            if shown.account == account {
                shown.taken = None;
                shown.sent = None;
            }
        }
    }
}

/// A JSON text, indented when it parses, with its highlighting.
fn pretty(json: &str) -> (String, Vec<(Range<usize>, Syntax)>) {
    serde_json::from_str::<serde_json::Value>(json)
        .map_or_else(|_| (json.to_owned(), Vec::new()), |v| pretty_json(&v))
}

/// The heading of the event as it was sent.
const SENT_HEADING: &str = "Encrypted event, as the homeserver holds it";

/// One part of what a source panel shows: a heading, when the panel shows
/// more than one, and a JSON text with its highlighting, or a sentence
/// with none.
struct Section {
    heading: Option<&'static str>,
    text: String,
    syntax: Vec<(Range<usize>, Syntax)>,
    /// Whether it is a sentence and no JSON.
    note: bool,
}

/// What the panel says of the event as it was sent, for an encrypted row,
/// before the homeserver's answer is in or when it has none.
fn sent_text(sent: Option<&Sent>) -> Option<&'static str> {
    match sent {
        // A row that was not encrypted, or a local echo, when the panel
        // opened: nothing was asked.
        None => {
            Some("Not asked for: view this message's source again to ask the homeserver for it")
        }
        Some(Sent::Asking) => Some("Asking the homeserver for the encrypted event"),
        Some(Sent::Answered(SentEvent::Fetched(_))) => None,
        Some(Sent::Answered(SentEvent::NotOpen | SentEvent::NoSuchRow)) => Some(
            "The encrypted event could not be asked for: the room's timeline no longer holds the message",
        ),
        Some(Sent::Answered(SentEvent::Failed)) => {
            Some("The homeserver did not give the encrypted event")
        }
    }
}

/// What a source panel shows of `source`: the original event's JSON, for
/// an encrypted row headed as the decrypted event and followed by the
/// event as it was sent (`sent`), and the latest edit's JSON, if any.
fn sections(source: &RowSource, sent: Option<&Sent>) -> Vec<Section> {
    let json = |heading, json: &str| {
        let (text, syntax) = pretty(json);
        Section {
            heading,
            text,
            syntax,
            note: false,
        }
    };
    let note = |heading, text: &str| Section {
        heading,
        text: text.to_owned(),
        syntax: Vec::new(),
        note: true,
    };
    let mut out = Vec::new();
    match source.original.as_deref() {
        Some(original) if source.encrypted => {
            out.push(json(Some("Decrypted event"), original));
            out.push(match sent {
                Some(Sent::Answered(SentEvent::Fetched(raw))) => json(Some(SENT_HEADING), raw),
                _ => note(Some(SENT_HEADING), sent_text(sent).unwrap_or_default()),
            });
        }
        Some(original) => out.push(json(None, original)),
        None => out.push(note(
            None,
            "(a local echo: the server has not sent the event back yet)",
        )),
    }
    if let Some(edit) = source.latest_edit.as_deref() {
        out.push(json(Some("Latest edit"), edit));
    }
    out
}

/// The source text the panel copies: what it shows, each part under its
/// heading.
fn sections_text(sections: &[Section]) -> String {
    let mut text = String::new();
    for section in sections {
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        if let Some(heading) = section.heading {
            text.push_str(heading);
            text.push_str(":\n");
        }
        text.push_str(&section.text);
    }
    text
}

/// The source text a timeline panel's `timeline::CopySource` copies of a
/// row it shows, whose encrypted event no source panel may have asked for:
/// the original event's JSON and the latest edit's, if any.
pub(super) fn source_text(source: &RowSource) -> String {
    let shown: Vec<Section> = sections(source, None)
        .into_iter()
        .filter(|s| s.heading != Some(SENT_HEADING))
        .collect();
    sections_text(&shown)
}

/// What a source panel shows of `source` redacted: what the copy says first,
/// and the same parts as [`sections`], with one set of stand-ins.
fn redacted_view(
    source: &RowSource,
    sent: Option<&Sent>,
    known: &Known,
    choices: Choices,
) -> RedactedView {
    let raw = match sent {
        Some(Sent::Answered(SentEvent::Fetched(raw))) if source.encrypted => Some(&**raw),
        _ => None,
    };
    // In the order the sections have them.
    let events: Vec<&str> = [
        source.original.as_deref(),
        source.original.as_deref().and(raw),
        source.latest_edit.as_deref(),
    ]
    .into_iter()
    .flatten()
    .collect();
    let copy = redacted(&events, known, choices);
    let mut shown = copy.events.into_iter();
    let mut out = vec![Section {
        heading: None,
        text: copy.intro,
        syntax: Vec::new(),
        note: true,
    }];
    out.extend(sections(source, sent).into_iter().map(|section| {
        if section.note {
            return section;
        }
        let (text, syntax) = shown.next().flatten().map_or_else(
            || ("(not shown: this is no JSON)".to_owned(), Vec::new()),
            |event| pretty_json(&event),
        );
        Section {
            text,
            syntax,
            ..section
        }
    }));
    RedactedView {
        sections: out,
        others: !others_named(&events, known).is_empty(),
    }
}

/// How a row was encrypted, as the panel says it: with the words of its
/// shield (D135) and the code the SDK gives, since this is the panel for
/// looking closely; and who shared its key, by name alone (D1102).
fn encryption_text(source: &RowSource) -> String {
    let sent = if source.encrypted {
        "Encrypted"
    } else {
        "Not encrypted"
    };
    let shared = source.shared.as_deref().map(|shared| {
        let name = shared.by.display_name().and_then(plain_name);
        name.unwrap_or_else(|| "somebody without a name".to_owned())
    });
    let said = match source.shield {
        Shield::None => sent.to_owned(),
        Shield::Grey(code) | Shield::Red(code) => {
            format!("{sent}, {} ({code})", trust_mark::words(code))
        }
    };
    match shared {
        Some(name) => format!("{said}; key shared by {name}"),
        None => said,
    }
}

/// What a source panel says when it holds no source for its row.
const NOT_HELD: &str = "This account does not hold this message's source";

impl Workspace {
    /// The context key of the source panel of (account, room, row),
    /// interned on first use; `taken` replaces what it took before.
    fn source_context(
        &mut self,
        (account, room, row): (usize, RoomKey, RowKey),
        taken: Option<Arc<RowSource>>,
    ) -> ContextKey {
        if let Some((key, shown)) = self
            .source
            .contexts
            .iter_mut()
            .find(|(_, s)| (s.account, s.room, s.row) == (account, room, row))
        {
            shown.taken = taken;
            return ContextKey::new(*key);
        }
        let key = self.next_context;
        self.next_context += 1;
        self.source.contexts.insert(
            key,
            Shown {
                account,
                room,
                row,
                taken,
                sent: None,
                redacted: None,
            },
        );
        ContextKey::new(key)
    }

    /// Row `row` of (`account`, `room`) as the account's mirror holds it,
    /// if it holds the row.
    fn mirrored_row(&self, account: usize, room: RoomKey, row: RowKey) -> Option<&TimelineRow> {
        self.accounts
            .get(account)?
            .timelines
            .get(&room)?
            .iter()
            .find(|r| r.key == row)
    }

    /// What source panel `context` shows: its row's source as the
    /// account's mirror holds it, or else what the panel took when it
    /// opened.
    fn shown_source(&self, context: u64) -> Option<Arc<RowSource>> {
        let shown = self.source.contexts.get(&context)?;
        if self
            .accounts
            .get(shown.account)
            .is_none_or(|model| model.removed)
        {
            return None;
        }
        match self.mirrored_row(shown.account, shown.room, shown.row) {
            Some(row) => row.source.clone(),
            None => shown.taken.clone(),
        }
    }

    /// Gives each open source panel a scroll position and drops those of
    /// the panels that closed.
    pub(super) fn reconcile_source(&mut self) {
        let open: Vec<(u64, u64)> = self
            .layout
            .panels()
            .into_iter()
            .filter_map(|p| match self.panel_kind(p) {
                PanelKind::Source(_, _, context) => Some((p.raw(), context)),
                _ => None,
            })
            .collect();
        self.source.scrolls.retain(|key, _| open.contains(key));
        self.source
            .drawn
            .borrow_mut()
            .retain(|context, _| open.iter().any(|(_, shown)| shown == context));
        for key in open {
            self.source.scrolls.entry(key).or_default();
        }
    }

    /// `source::ScrollDown`, `ScrollUp`, `ScrollToTop` and
    /// `ScrollToBottom`: scrolls the focused source panel, room info,
    /// person view or invitation by a line of the window's text, or to its
    /// start or end, within what it drew last.
    pub(super) fn scroll_source(
        &mut self,
        by: Scroll,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let handle = match self.panel_kind(panel) {
            PanelKind::Source(_, _, context) => self.source.scroll_of(panel.raw(), context),
            PanelKind::RoomInfo(account, room) => {
                self.room_info.scroll_of(panel.raw(), account, room)
            }
            PanelKind::Person(account, person) => {
                self.person.scroll_of(panel.raw(), account, person)
            }
            PanelKind::Timeline(account, room) if self.not_joined_yet(account, room) => {
                self.membership.scroll_of(panel.raw(), (account, room))
            }
            _ => {
                self.refuse(
                    "Refused: go to a message's source, a room's info, a profile or an invitation first",
                    cx,
                );
                return;
            }
        };
        let Some(handle) = handle else {
            return;
        };
        // The offset is how far the text is moved up, as a negative
        // number, down to the negative of the furthest it can move.
        let end = -handle.max_offset().y;
        let now = handle.offset();
        let y = match by {
            Scroll::Down => now.y - window.line_height(),
            Scroll::Up => now.y + window.line_height(),
            Scroll::Top => px(0.),
            Scroll::Bottom => end,
        };
        handle.set_offset(point(now.x, y.clamp(end.min(px(0.)), px(0.))));
        self.status = None;
        cx.notify();
    }

    /// `timeline::ViewSource` and `timeline::ViewRedactedSource`: opens the
    /// source panel of the focused timeline panel's selected row where the
    /// layout core's open rules place it, or focuses the one that is open.
    /// It shows the source as it is, or `redacted` with neither choice made.
    pub(super) fn view_source(
        &mut self,
        redacted: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from = self.layout.focused_panel();
        let PanelKind::Timeline(account, room) = self.panel_kind(from) else {
            self.refuse("Refused: go to a message in its room first", cx);
            return;
        };
        let Some(row) = self.timeline_ui.get(&from.raw()).and_then(|u| u.selected) else {
            self.refuse("Refused: select a message first", cx);
            return;
        };
        let Ok(raw) = u32::try_from(account + 1) else {
            return;
        };
        let taken = self
            .mirrored_row(account, room, row)
            .and_then(|r| r.source.clone());
        let encrypted = taken
            .as_deref()
            .is_some_and(|s| s.encrypted && s.original.is_some());
        let context = self.source_context((account, room, row), taken);
        if let Some(shown) = self.source.contexts.get_mut(&context.raw()) {
            shown.redacted = redacted.then(Choices::default);
        }
        let facts = PanelFacts {
            context,
            role: PanelRole::Other,
            accounts: PanelAccounts::One(AcctRef::new(raw)),
            per_room: true,
        };
        self.status = None;
        // The homeserver is asked only once the panel is open.
        let opened = self.open_beside(from, facts, SidePlace::Beside, window, cx);
        if opened && encrypted {
            self.ask_sent_event(context.raw(), cx);
        }
    }

    /// Asks the account of source panel `context` for its row's event as
    /// it was sent, unless it is being asked or was given: a later opening
    /// asks again after an answer that found nothing or a request that
    /// failed.
    fn ask_sent_event(&mut self, context: u64, cx: &mut Context<'_, Self>) {
        let Some(shown) = self.source.contexts.get_mut(&context) else {
            return;
        };
        if matches!(
            shown.sent,
            Some(Sent::Asking | Sent::Answered(SentEvent::Fetched(_)))
        ) {
            return;
        }
        let (done, answer) = oneshot::channel();
        let command = Command::FetchSentEvent {
            room: shown.room,
            row: shown.row,
            done,
        };
        let sent = self
            .accounts
            .get(shown.account)
            .is_some_and(|m| m.handle.command(command).is_ok());
        shown.sent = Some(if sent {
            Sent::Asking
        } else {
            Sent::Answered(SentEvent::Failed)
        });
        if !sent {
            return;
        }
        cx.spawn(async move |this, cx| {
            let answer = answer.await.unwrap_or(SentEvent::Failed);
            let _updated = this.update(cx, |ws, cx| {
                // An answer for an account removed meanwhile is dropped.
                let Some(shown) = ws.source.contexts.get_mut(&context) else {
                    return;
                };
                if ws.accounts.get(shown.account).is_none_or(|m| m.removed) {
                    shown.sent = None;
                } else {
                    shown.sent = Some(Sent::Answered(answer));
                }
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The context key of the focused source panel, or a refusal.
    fn focused_source(&mut self, cx: &mut Context<'_, Self>) -> Option<u64> {
        if let PanelKind::Source(_, _, context) = self.panel_kind(self.layout.focused_panel()) {
            return Some(context);
        }
        self.refuse("Refused: the focused panel shows no source", cx);
        None
    }

    /// `source::ToggleRedacted`: shows the focused source panel's source
    /// redacted, with neither choice made, or as it is.
    pub(super) fn toggle_redacted(&mut self, cx: &mut Context<'_, Self>) {
        let Some(context) = self.focused_source(cx) else {
            return;
        };
        if let Some(shown) = self.source.contexts.get_mut(&context) {
            shown.redacted = match shown.redacted {
                Some(_) => None,
                None => Some(Choices::default()),
            };
        }
        self.redaction_changed(cx);
    }

    /// `source::ToggleRealText` and `source::ToggleMyAccounts`.
    pub(super) fn toggle_redaction(&mut self, choice: Choice, cx: &mut Context<'_, Self>) {
        let Some(context) = self.focused_source(cx) else {
            return;
        };
        if choice == Choice::MyAccounts
            && self
                .redacted_source(context)
                .is_some_and(|view| !view.others)
        {
            self.refuse(
                "Refused: this message names no other account of yours in this profile",
                cx,
            );
            return;
        }
        let Some(choices) = self
            .source
            .contexts
            .get_mut(&context)
            .and_then(|shown| shown.redacted.as_mut())
        else {
            self.refuse("Refused: the source is shown as it is", cx);
            return;
        };
        match choice {
            Choice::RealText => choices.real_text = !choices.real_text,
            Choice::MyAccounts => choices.my_accounts = !choices.my_accounts,
        }
        self.redaction_changed(cx);
    }

    fn redaction_changed(&mut self, cx: &mut Context<'_, Self>) {
        self.status = None;
        self.data_revision += 1;
        cx.notify();
    }

    /// Whom the app knows that the source of a row of (`account`, `room`)
    /// may name: the account itself, the others of the window's profile and
    /// of no other (D134), the people whose messages the room's timeline
    /// holds, and the room.
    pub(super) fn known_around(&self, account: usize, room: RoomKey) -> Known {
        let Some(model) = self.accounts.get(account) else {
            return Known::default();
        };
        let id = |m: &crate::accounts::AccountModel| m.drawn_id().map(str::to_owned);
        let others: Vec<&crate::accounts::AccountModel> = self
            .accounts
            .iter()
            .enumerate()
            .filter(|(at, m)| *at != account && !m.removed && m.profile == model.profile)
            .map(|(_, m)| m)
            .collect();
        let rows = model.timelines.get(&room).into_iter().flatten();
        let mut names: BTreeSet<String> = rows
            .flat_map(|row| {
                let replied = row
                    .reply
                    .as_deref()
                    .filter(|reply| !reply.named_by_id)
                    .map(|reply| reply.sender_name.as_str());
                [row.display_name(), replied]
            })
            .flatten()
            .map(str::to_owned)
            .collect();
        let named =
            |m: &crate::accounts::AccountModel| m.own_profile.as_ref()?.display_name.clone();
        names.extend(named(model));
        names.insert(model.room_name(room));
        Known {
            seen_by: id(model),
            others: others.iter().copied().filter_map(id).collect(),
            others_names: others.iter().copied().filter_map(named).collect(),
            names: names.into_iter().collect(),
        }
    }

    /// The redacted form of what source panel `context` shows, if it is
    /// chosen and the panel holds a source.
    fn redacted_source(&self, context: u64) -> Option<Rc<RedactedView>> {
        let shown = self.source.contexts.get(&context)?;
        let choices = shown.redacted?;
        let source = self.shown_source(context)?;
        let sent = match &shown.sent {
            Some(Sent::Answered(SentEvent::Fetched(raw))) => Some(Arc::clone(raw)),
            _ => None,
        };
        let unsent = sent_text(shown.sent.as_ref());
        let known = self.known_around(shown.account, shown.room);
        let mut drawn = self.source.drawn.borrow_mut();
        if let Some(last) = drawn.get(&context)
            && Arc::ptr_eq(&last.source, &source)
            && last.sent == sent
            && last.unsent == unsent
            && last.choices == choices
            && last.known == known
        {
            return Some(Rc::clone(&last.view));
        }
        let view = Rc::new(redacted_view(&source, shown.sent.as_ref(), &known, choices));
        drawn.insert(
            context,
            Drawn {
                source,
                sent,
                unsent,
                choices,
                known,
                view: Rc::clone(&view),
            },
        );
        Some(view)
    }

    /// The source `timeline::CopySource` copies: the focused source panel's,
    /// as it is drawn, or on a timeline panel its selected row's.
    pub(super) fn source_to_copy(&self) -> Option<String> {
        let panel = self.layout.focused_panel();
        match self.panel_kind(panel) {
            PanelKind::Source(_, _, context) if self.is_redacted(context) => self
                .redacted_source(context)
                .map(|view| sections_text(&view.sections)),
            PanelKind::Source(_, _, context) => self.shown_source(context).map(|source| {
                let sent = self
                    .source
                    .contexts
                    .get(&context)
                    .and_then(|s| s.sent.as_ref());
                sections_text(&sections(&source, sent))
            }),
            PanelKind::Timeline(account, room) => self
                .timeline_ui
                .get(&panel.raw())
                .and_then(|u| u.selected)
                .and_then(|row| self.mirrored_row(account, room, row))
                .and_then(|r| r.source.as_deref().map(source_text)),
            _ => None,
        }
    }

    /// `timeline::CopySource`: copies [`Self::source_to_copy`] to the
    /// clipboard.
    pub(super) fn copy_source(&mut self, cx: &mut Context<'_, Self>) {
        let Some(text) = self.source_to_copy() else {
            self.refuse("Refused: no source to copy", cx);
            return;
        };
        let from = self.focused_origin();
        let copied = clipboard::copy(&text, from.as_ref(), cx);
        let what = match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Source(_, _, context) if self.is_redacted(context) => "Redacted source",
            _ => "Source",
        };
        self.status = Some(StatusLine::copied(what, copied));
        cx.notify();
    }

    /// Whether the focused panel shows a redacted source, and whether that
    /// names another account of the user's.
    pub(super) fn redaction_offered(&self) -> (bool, bool) {
        match self.panel_kind(self.layout.focused_panel()) {
            PanelKind::Source(_, _, context) => self
                .redacted_source(context)
                .map_or((false, false), |view| (true, view.others)),
            _ => (false, false),
        }
    }

    /// Whether source panel `context` shows its source redacted.
    fn is_redacted(&self, context: u64) -> bool {
        self.source
            .contexts
            .get(&context)
            .is_some_and(|shown| shown.redacted.is_some())
    }

    /// The tab title and accessible label of a source panel of (`account`,
    /// `room`).
    pub(super) fn source_title(&self, reader: Reader, account: usize, room: RoomKey) -> String {
        self.accounts.get(account).map_or_else(
            || "Source".to_owned(),
            |a| format!("Source in {} - {}", a.room_name(room), a.name(reader)),
        )
    }

    /// A source panel's view model: which row it shows and how it was
    /// encrypted, never the JSON.
    pub(super) fn source_model(&self, context: u64) -> Option<ModelSnap> {
        let shown = self.source.contexts.get(&context)?;
        let model = self.accounts.get(shown.account)?;
        let source = self.shown_source(context);
        let (shield, shield_code) = match source.as_deref().map(|s| s.shield) {
            None | Some(Shield::None) => ("none", None),
            Some(Shield::Grey(code)) => ("grey", Some(code)),
            Some(Shield::Red(code)) => ("red", Some(code)),
        };
        Some(ModelSnap::Source {
            account: shown.account + 1,
            account_label: model.label.clone(),
            room: shown.room.0,
            room_name: model.room_name(shown.room),
            row: shown.row.0,
            held: source.is_some(),
            loaded: self
                .mirrored_row(shown.account, shown.room, shown.row)
                .is_some(),
            local_echo: source.as_deref().is_some_and(|s| s.original.is_none()),
            edited: source.as_deref().is_some_and(|s| s.latest_edit.is_some()),
            encrypted: source.as_deref().is_some_and(|s| s.encrypted),
            shield,
            shield_code,
            redacted: shown.redacted.is_some(),
            real_text: shown.redacted.is_some_and(|c| c.real_text),
            my_accounts: shown.redacted.is_some_and(|c| c.my_accounts),
        })
    }

    /// The button of source panel `p` that copies what it shows, with its
    /// key.
    fn source_copy_button(&self, p: u64) -> AnyElement {
        let t = &self.tokens;
        let key = self.frame_keys.copy_source(p);
        let press = |window: &mut Window, cx: &mut App| {
            window.dispatch_action(Box::new(crate::accounts::CopySource), cx);
        };
        div()
            .id(SharedString::from(format!("source-copy-{p}")))
            .role(Role::Button)
            .aria_label("Copy source")
            .when_some(
                key.clone(),
                gpui::StatefulInteractiveElement::aria_keyshortcuts,
            )
            .on_a11y_action(gpui::AccessibleAction::Click, move |_, window, cx| {
                press(window, cx);
            })
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .px(scaled(9.))
            .py(spaced(3.))
            .rounded(crate::theme::RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(t.border)
            .bg(t.surface_raised)
            .hover(|d| d.bg(t.hover))
            .cursor_pointer()
            .text_size(scaled(12.))
            .pressable(
                format!("kyubi.panel.{SOURCE_VIEW}.{p}.copy"),
                move |_, window, cx| press(window, cx),
            )
            .child("Copy source")
            .children(key.map(|key| self.key_cap(&key)))
            .into_any_element()
    }

    /// The boxes under a source panel's first line: whether the source is
    /// redacted, and with what, and what to think of before it is passed on.
    fn render_redaction(&self, p: u64, context: u64, redacted: Option<&RedactedView>) -> gpui::Div {
        let base = format!("kyubi.panel.{SOURCE_VIEW}.{p}");
        let choices = self
            .source
            .contexts
            .get(&context)
            .and_then(|shown| shown.redacted);
        let tick = |name: &str, label: &'static str, on: bool, action: Box<dyn gpui::Action>| {
            self.check_box(format!("{base}.{name}"), label.into(), on, Some(p), action)
        };
        let caution = choices.map(|choices| {
            if choices.real_text {
                "A copy takes exactly this. The text is real: only names, IDs, servers and files \
                 Kyubi recognises are replaced. Read it before you pass it on."
            } else {
                "A copy takes exactly this. Read it before you pass it on: who was in the room \
                 may still recognise the message."
            }
        });
        div()
            .flex()
            .flex_col()
            .flex_none()
            .gap(scaled(6.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(16.))
                    .child(tick(
                        "redacted",
                        "Redacted",
                        choices.is_some(),
                        Box::new(actions::ToggleRedacted),
                    ))
                    .when_some(choices, |d, choices| {
                        d.child(tick(
                            "real_text",
                            "Keep the real text",
                            choices.real_text,
                            Box::new(actions::ToggleRealText),
                        ))
                        .when(
                            redacted.is_some_and(|view| view.others),
                            |d| {
                                d.child(tick(
                                    "my_accounts",
                                    "Say which other people are me",
                                    choices.my_accounts,
                                    Box::new(actions::ToggleMyAccounts),
                                ))
                            },
                        )
                    }),
            )
            .children(caution.map(|caution| {
                div()
                    .id(SharedString::from(format!("source-caution-{p}")))
                    .role(Role::Paragraph)
                    .aria_label(caution)
                    .accessibility_id(format!("{base}.caution"))
                    .text_size(scaled(12.))
                    .text_color(self.tokens.text_muted)
                    .child(caution)
            }))
    }

    /// Draws source panel `p` of context `context`: how the row was
    /// encrypted, its JSON as text that carries no role or label, and the
    /// copy button.
    pub(super) fn render_source_panel(&self, p: u64, context: u64) -> AnyElement {
        let t = &self.tokens;
        let sent = self
            .source
            .contexts
            .get(&context)
            .and_then(|s| s.sent.as_ref());
        let source = self.shown_source(context);
        let encryption = source
            .as_deref()
            .map_or_else(|| NOT_HELD.to_owned(), encryption_text);
        let redacted = self.redacted_source(context);
        let plain;
        let shown: &[Section] = match (&redacted, source.as_deref()) {
            (Some(view), _) => &view.sections,
            (None, Some(source)) => {
                plain = sections(source, sent);
                &plain
            }
            (None, None) => &[],
        };
        past_inset(div())
            .flex()
            .flex_col()
            .flex_1()
            .gap_1()
            .min_h_0()
            .overflow_hidden()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_none()
                    .items_center()
                    .gap(scaled(12.))
                    .child(
                        div()
                            .id(SharedString::from(format!("source-encryption-{p}")))
                            .role(Role::Paragraph)
                            .aria_label(encryption.clone())
                            .accessibility_id(format!("kyubi.panel.{SOURCE_VIEW}.{p}.encryption"))
                            .flex_1()
                            .min_w_0()
                            .text_size(scaled(12.))
                            .text_color(t.text_muted)
                            .child(encryption),
                    )
                    .child(self.source_copy_button(p)),
            )
            .when(source.is_some(), |d| {
                d.child(self.render_redaction(p, context, redacted.as_deref()))
            })
            // The JSON itself: text with no role or label, so neither the
            // accessibility tree nor a snapshot holds it, in a column that
            // scrolls by key, in the monospace face and highlighted.
            .when(!shown.is_empty(), |d| {
                let frame = div().flex_1().min_h_0();
                let json = div()
                    .id(SharedString::from(format!("source-json-{p}")))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .children(shown.iter().map(|section| {
                        let highlights: Vec<_> = section
                            .syntax
                            .iter()
                            .map(|(r, class)| {
                                (r.clone(), super::rich_rows::syntax_style(*class, t))
                            })
                            .collect();
                        let plain = section.note;
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .when_some(section.heading, |d, heading| {
                                d.child(
                                    div()
                                        .text_xs()
                                        .font_weight(gpui::FontWeight::SEMIBOLD)
                                        .text_color(t.text_muted)
                                        .child(heading),
                                )
                            })
                            .child(
                                div()
                                    .text_sm()
                                    .when(!plain, |d| d.font_family(crate::theme::fonts::code()))
                                    .when(plain, |d| d.text_color(t.text_muted))
                                    .child(crate::emoji::styled(
                                        SharedString::from(section.text.clone()),
                                        highlights,
                                        Vec::new(),
                                    )),
                            )
                    }));
                let json = scrolled(format!("source-json-{p}-scroll"), frame, json).past_inset();
                d.child(match self.source.scroll_of(p, context) {
                    Some(handle) => json.track(handle),
                    None => json,
                })
            })
            .into_any_element()
    }
}
