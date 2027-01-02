// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a Matrix link names, over the link
//! ([D713](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#what-a-link-names)):
//! the tooltip of a link to a person, with their picture, their name and
//! their user ID, and of one to a message, with the message, who sent it and
//! the room it is in. The keys show the same of every link of the selected
//! message in a card under the panel's rows (`timeline::ShowLinks`), of the
//! same kind as that of who reacted (`who_reacted.rs`).
//!
//! The panel's account reads what a link names from what it holds
//! (`LinkCommand::Look`), which asks no server. A message that the device
//! does not hold is one more message to look for, as one that a reply
//! answers (`quotes.rs`, D690): it notes itself where it is painted, and the
//! homeserver is asked for it in the account's turn. That, and asking for a
//! picture, is only done where the core says that it may be
//! (`link_looked_up`, EG-30), since a request tells the homeserver of an
//! encrypted room what a message in it links to.
//!
//! A tooltip and the card draw user IDs; no label and no snapshot holds one
//! (D92). A link that a spoiler still hides has neither (B38).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ops::Range;

use gpui::{
    AnyElement, AnyView, App, AppContext as _, Context, FontWeight, InteractiveElement as _,
    IntoElement as _, ParentElement as _, Role, SharedString, StatefulInteractiveElement as _,
    Styled as _, WeakEntity, Window, div, prelude::FluentBuilder as _,
};
use gpui_component::tooltip::Tooltip;
use kyubi_core::event_lines::{Named as Kind, Standing};
use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::layout::PanelId;
use kyubi_core::replied::Stage;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::changes::RoomNamed;
use kyubi_matrix::account::links::{LinkCame, LinkCommand, LinkLook, LinkNames};
use kyubi_matrix::account::rows::{
    Person, QuoteShown, QuoteText, ReplyPreview, RoomKey, TimelineRow,
};
use tokio::sync::oneshot;

use super::Workspace;
use super::change_lines::LineLink;
use super::id_draw;
use super::identity::Element;
use super::navigator_view::Tip;
use super::people::{label_of, plain_name};
use super::quotes::words;
use super::rich_rows::actions::OpenLink;
use super::rich_rows::{TipOf, Tipped, said_of};
use super::row_actions::badge_text;
use super::timeline_view::click_all;
use super::who_reacted::CardOf;
use crate::a11y::Pressable as _;
use crate::accounts::{Reader, UNNAMED_SENDER};
use crate::assets::{Icon, icon};
use crate::theme::{RADIUS_CONTROL, scaled};

/// The widest a message or a name is drawn, in design pixels.
const WIDEST: f32 = 380.;
/// The most lines of a message that are drawn.
const LINES: usize = 8;
/// How much of a long message is laid out for them, in characters.
const LONGEST: usize = 1200;
/// The side of a person's picture, and of a sender's.
const PERSON: f32 = 40.;
const SENDER: f32 = 20.;
/// The text sizes of a name and of what stands beside or below it.
const NAME: f32 = 13.;
const BESIDE: f32 = 12.;

/// How many links' answers are kept: more than the cards of a few panels
/// show, so that no card drops what it asks for again.
const KEPT: usize = 1024;
/// The most links of one message that its card lists. A message can hold
/// thousands, and each listed one is looked at.
const LISTED: usize = 50;

/// What a message says that this device does not hold and that is not asked
/// for.
const NOT_HERE: &str = "This message is not on this computer. Open the link to load it.";

/// A link where it stands: in a message of `room`, as `account` shows it.
#[derive(Clone, PartialEq, Eq, Hash)]
pub(super) struct LinkAt {
    pub(super) account: usize,
    pub(super) room: RoomKey,
    pub(super) came: LinkCame,
    pub(super) href: SharedString,
}

/// One entry of the card: a link of a message, or something that a line of a
/// room's changes names.
enum CardLink {
    Of { place: usize, href: String },
    Named(LineLink),
}

/// What the room or space of `link` is to an account, which is `out` of it or
/// not.
const fn room_kind(link: &LineLink, out: bool) -> &'static str {
    match (link.named.kind, out) {
        (Kind::Space, false) => "Space",
        (Kind::Space, true) => "Space that this account is not in",
        (_, false) => "Room",
        (_, true) => "Room that this account is not in",
    }
}

/// How the message of `row` came. One whose source is not there counts as
/// encrypted.
pub(super) fn came(row: &TimelineRow) -> LinkCame {
    LinkCame {
        encrypted: row.source.as_ref().is_none_or(|source| source.encrypted),
        pooled: row.pool.is_some(),
    }
}

/// What an account said that a link names. The account is asked one thing at a
/// time for each link, so that a room where much happens has few of them wait.
#[derive(Default)]
struct Looked {
    /// What the link names, if the account said so and knows it.
    names: Option<LinkLook>,
    /// Whether the account has yet to answer.
    out: bool,
    /// Whether something changed since it was asked.
    again: bool,
}

/// What the links that were looked at name.
#[derive(Default)]
pub(super) struct LinkTips {
    looks: HashMap<LinkAt, Looked>,
    /// The links drawn in a card whose answer is not there. The drawing
    /// writes it.
    wanted: RefCell<HashSet<LinkAt>>,
    /// Counts the times that everything was dropped: an answer from before
    /// the last is no answer any more.
    round: u64,
}

impl LinkTips {
    /// What `link` names, if the account has said so.
    fn look(&self, link: &LinkAt) -> Option<&LinkLook> {
        self.looks.get(link)?.names.as_ref()
    }

    /// Drops everything, as whether the homeserver may be asked: a setting
    /// that says so may have changed. What a card shows is asked for again.
    pub(super) fn forget_all(&mut self) {
        self.looks.clear();
        self.round += 1;
    }

    /// Drops what a removed account said.
    pub(super) fn forget_account(&mut self, account: usize) {
        self.looks.retain(|link, _| link.account != account);
    }
}

/// Whether the account can say more of what `href` names than its address:
/// a person or a message.
pub(super) fn has_look(href: &str) -> bool {
    MatrixUri::parse_link(href)
        .is_some_and(|uri| uri.event().is_some() || matches!(uri.kind(), UriKind::User))
}

/// The tooltip of `link`, which says `otherwise` until its account has said
/// what it names, and where it names nothing the account knows.
fn link_tip(
    workspace: WeakEntity<Workspace>,
    link: LinkAt,
    otherwise: SharedString,
    window: &mut Window,
    cx: &mut App,
) -> AnyView {
    let tooltip = Tooltip::element(move |_, cx| {
        let looked = workspace.upgrade().and_then(|workspace| {
            let workspace = workspace.read(cx);
            workspace.render_look(&link)
        });
        match looked {
            Some(look) => div().p(scaled(4.)).child(look),
            None => div().child(crate::emoji::text(otherwise.clone())),
        }
    })
    .build(window, cx);
    cx.new(|_| Tip(tooltip)).into()
}

/// `link` at the stretch `at` of a drawn text, with [`link_tip`] as its
/// tooltip. What it names is read before that comes.
pub(super) fn tipped(
    workspace: WeakEntity<Workspace>,
    link: LinkAt,
    otherwise: SharedString,
    at: Range<usize>,
) -> Tipped {
    let (reader, looked) = (workspace.clone(), link.clone());
    let tip: TipOf = Box::new(move |window, cx| {
        link_tip(
            workspace.clone(),
            link.clone(),
            otherwise.clone(),
            window,
            cx,
        )
    });
    Tipped::new(at, tip).at_once(move |cx| {
        let _gone = reader.update(cx, |ws, cx| ws.look_at_link(looked.clone(), cx));
    })
}

/// A message's text as a tooltip draws it: without empty lines, and cut
/// after `longest` characters, where no more of it would be seen.
pub(super) fn body_of(text: &str, longest: usize) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter(|line| !line.is_empty())
        .collect();
    let text = lines.join("\n");
    match text.char_indices().nth(longest) {
        Some((at, _)) => format!("{}…", text.get(..at).unwrap_or_default()),
        None => text,
    }
}

/// What the tooltip says of the message `preview`, and whether that is the
/// message's own text.
fn said(preview: &ReplyPreview, asks: bool) -> (String, bool) {
    if matches!(preview.shown, QuoteShown::Own | QuoteShown::Pooled) {
        match &preview.text {
            Some(QuoteText::Said(text)) => return (body_of(text, LONGEST), true),
            // A formatted message, on one line, its spoilers masked.
            Some(QuoteText::Line(_)) => return (body_of(&words(preview), LONGEST), true),
            _ => {}
        }
    }
    let unasked = preview
        .quoted
        .is_some_and(|quoted| matches!(quoted.stage, Stage::NotAsked | Stage::Failed));
    if unasked && !asks {
        return (NOT_HERE.to_owned(), false);
    }
    (words(preview), false)
}

impl Workspace {
    /// Asks the account of `link` what it names. What it said before stays
    /// until it answers.
    pub(super) fn look_at_link(&mut self, link: LinkAt, cx: &mut Context<'_, Self>) {
        let Some(model) = self.accounts.get(link.account).filter(|m| !m.removed) else {
            return;
        };
        if let Some(looked) = self.link_tips.looks.get_mut(&link)
            && looked.out
        {
            looked.again = true;
            return;
        }
        let (done, answer) = oneshot::channel();
        let command = Command::Links(LinkCommand::Look {
            href: link.href.to_string(),
            room: link.room,
            came: link.came,
            done,
        });
        if model.handle.command(command).is_err() {
            return;
        }
        if self.link_tips.looks.len() >= KEPT && !self.link_tips.looks.contains_key(&link) {
            self.link_tips.forget_all();
        }
        let round = self.link_tips.round;
        self.link_tips.looks.entry(link.clone()).or_default().out = true;
        cx.spawn(async move |this, cx| {
            // A stopped account answers nothing.
            let look = answer.await.ok().flatten();
            let _gone = this.update(cx, |ws, cx| {
                if ws.link_tips.round != round {
                    return;
                }
                let Some(looked) = ws.link_tips.looks.get_mut(&link) else {
                    return;
                };
                looked.names = look;
                looked.out = false;
                if std::mem::take(&mut looked.again) {
                    ws.look_at_link(link, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Something changed in the messages of `room` that the window hears of:
    /// each link that names one of them is read again. So is each whose
    /// answer is not there: it may have been read before the change.
    pub(super) fn linked_changed(
        &mut self,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        let names = |looked: &Looked| {
            looked.out
                || looked.names.as_ref().is_some_and(
                    |look| matches!(look.names, LinkNames::Message { room: of, .. } if of == room),
                )
        };
        let looks = self.link_tips.looks.iter();
        let changed: Vec<LinkAt> = looks
            .filter(|(link, look)| link.account == account && names(look))
            .map(|(link, _)| link.clone())
            .collect();
        for link in changed {
            self.look_at_link(link, cx);
        }
    }

    /// After a frame: the links a card drew are looked at.
    pub(super) fn links_laid_out(&mut self, cx: &mut Context<'_, Self>) {
        let wanted: Vec<LinkAt> = self.link_tips.wanted.borrow_mut().drain().collect();
        for link in wanted {
            self.look_at_link(link, cx);
        }
    }

    /// What `link` names, drawn; none where the account did not say.
    fn render_look(&self, link: &LinkAt) -> Option<AnyElement> {
        let look = self.link_tips.look(link)?;
        Some(match &look.names {
            LinkNames::Person(person) => {
                self.render_named_person((link.account, look.face_in), person, look.asks)
            }
            LinkNames::Message { room, preview } => {
                self.render_named_message((link.account, *room), look.face_in, preview, look.asks)
            }
        })
    }

    fn render_named_person(
        &self,
        (account, room): (usize, RoomKey),
        person: &Person,
        asks: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let id = person.user_id();
        let at = 0..id.len();
        let drawn = id_draw::tip_text(id, std::slice::from_ref(&at));
        let id_colour = self.people_colours(&drawn);
        let colour = self.identity(Element::TimelineNames, person.face.seed);
        let name = person.display_name().map(plain_name);
        let name = name.filter(|name| !name.is_empty());
        div()
            .debug_selector(|| "link-tip-person".to_owned())
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .child(self.linked_avatar((account, room), person.face, &person.name, PERSON, asks))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .max_w(scaled(WIDEST))
                    .gap(scaled(2.))
                    .children(name.map(|name| {
                        div()
                            .truncate()
                            .text_size(scaled(NAME))
                            .font_weight(FontWeight::MEDIUM)
                            .when_some(colour, gpui::Styled::text_color)
                            .child(crate::emoji::text(name))
                    }))
                    .child(
                        div()
                            .text_size(scaled(BESIDE))
                            .text_color(t.text_muted)
                            .child(id_draw::styled(drawn, &id_colour)),
                    ),
            )
            .into_any_element()
    }

    fn render_named_message(
        &self,
        (account, room): (usize, RoomKey),
        face_in: RoomKey,
        preview: &ReplyPreview,
        asks: bool,
    ) -> AnyElement {
        let t = &self.tokens;
        let by_id = preview.named_by_id.then_some(0..preview.sender_name.len());
        let sender = id_draw::tip_text(&preview.sender_name, by_id.as_slice());
        let room_name = self
            .accounts
            .get(account)
            .map_or_else(String::new, |model| plain_name(&model.room_name(room)));
        let (text, own_words) = said(preview, asks);
        // Whose keys opened it, where that was another account (D46).
        let keys = preview
            .by
            .map(|(by, _)| badge_text(&self.decrypter(Reader::Eye, by).1));
        let named = !preview.sender_name.is_empty();
        div()
            .debug_selector(|| "link-tip-message".to_owned())
            .relative()
            .flex()
            .flex_col()
            .max_w(scaled(WIDEST))
            .gap(scaled(4.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(6.))
                    .min_w_0()
                    .text_size(scaled(BESIDE))
                    .when(named, |d| {
                        let name = &preview.sender_name;
                        let place = (account, face_in);
                        d.child(self.linked_avatar(place, preview.face, name, SENDER, asks))
                            .child(
                                div()
                                    .flex_initial()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(scaled(NAME))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(
                                        self.identity(Element::TimelineNames, preview.face.seed)
                                            .unwrap_or(t.text),
                                    )
                                    .child(id_draw::styled(sender, &[])),
                            )
                    })
                    .when(!room_name.is_empty(), |d| {
                        let place = if named {
                            format!("in {room_name}")
                        } else {
                            format!("A message in {room_name}")
                        };
                        d.child(
                            div()
                                .flex_initial()
                                .min_w_0()
                                .truncate()
                                .text_color(t.text_muted)
                                .child(crate::emoji::text(place)),
                        )
                    }),
            )
            .child(
                div()
                    .text_size(scaled(NAME))
                    .line_clamp(LINES)
                    .text_ellipsis()
                    .when(!own_words, |d| d.text_color(t.text_muted))
                    .child(crate::emoji::text(text)),
            )
            .children(keys.map(|keys| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(4.))
                    .text_size(scaled(BESIDE))
                    .text_color(t.text_muted)
                    .child(icon(Icon::Key, 11.).text_color(t.text_muted))
                    .child(crate::emoji::text(keys))
            }))
            // Where it is on screen, it may be asked for (D690).
            .children(
                preview
                    .quoted
                    .filter(|_| asks)
                    .map(|quoted| self.quotes.noted(account, quoted)),
            )
            .into_any_element()
    }

    /// `timeline::ShowLinks`: shows what each link of the selected message
    /// names, or closes that where it is open.
    pub(super) fn show_links(&mut self, cx: &mut Context<'_, Self>) {
        self.show_card(CardOf::Links, cx, |this, panel, row, cx| {
            match this.named_in(panel.raw(), row, cx) {
                Some(named) if named.is_empty() => Err("The selected line names nothing to open"),
                None if this.links_of(panel.raw(), row).is_empty() => {
                    Err("The selected message has no links")
                }
                _ => Ok(()),
            }
        });
    }

    /// What the line of `row` in panel `p` names, where it is one of a room's
    /// changes.
    fn named_in(&self, p: u64, row: &TimelineRow, cx: &App) -> Option<Vec<LineLink>> {
        let found = self.message_row(Some(p), Some(row.key.0)).ok()?;
        self.named_at(found, cx)
    }

    /// A room or a space that a line of a room's changes names, in the card: by
    /// its picture, its name and its ID, and whether `account` is in it.
    fn render_named_room(&self, account: usize, link: &LineLink, room: &RoomNamed) -> AnyElement {
        let t = &self.tokens;
        let called = self.called(account, room.room);
        let out = self.standing(account, room.room) == Standing::Outside;
        let name = called.map_or_else(|| link.words.clone(), |called| called.name);
        let kind = room_kind(link, out);
        let drawn = id_draw::draw_id(&room.id);
        div()
            .flex()
            .flex_col()
            .min_w_0()
            .max_w(scaled(WIDEST))
            .gap(scaled(2.))
            .child(
                div()
                    .truncate()
                    .text_size(scaled(NAME))
                    .font_weight(FontWeight::MEDIUM)
                    .when_some(
                        self.identity(Element::ChangeNames, room.seed),
                        gpui::Styled::text_color,
                    )
                    .child(crate::emoji::text(name)),
            )
            .child(
                div()
                    .text_size(scaled(BESIDE))
                    .text_color(t.text_muted)
                    .child(kind),
            )
            .child(
                div()
                    .text_size(scaled(BESIDE))
                    .text_color(t.text_muted)
                    .child(id_draw::styled(drawn, &[])),
            )
            .into_any_element()
    }

    /// The card of the links of the selected message of `panel`, or of what
    /// the selected line of a room's changes names.
    pub(super) fn render_links_card(&self, panel: PanelId, cx: &App) -> Option<AnyElement> {
        let p = panel.raw();
        let scroll = self.card(p, CardOf::Links)?;
        let at = self.messages_at(panel)?;
        let row = self.card_row(at);
        let named = row.and_then(|row| self.named_in(p, row, cx));
        let (title, none) = if named.is_some() {
            ("Named in this line", "This line names nothing to open")
        } else {
            ("Links in this message", "This message has no links")
        };
        let links: Vec<(LinkCame, CardLink)> = match (row, named) {
            (None, _) => Vec::new(),
            (Some(row), Some(named)) => named
                .into_iter()
                .map(|link| (came(row), CardLink::Named(link)))
                .collect(),
            (Some(row), None) => self
                .links_of(p, row)
                .into_iter()
                .map(|(place, href)| (came(row), CardLink::Of { place, href }))
                .collect(),
        };
        let left_out = links.len().saturating_sub(LISTED);
        let count = links.len() - left_out;
        let base = format!("kyubi.panel.{}.{p}.links", at.view());
        let t = &self.tokens;
        let entries = links
            .into_iter()
            .take(LISTED)
            .enumerate()
            .map(|(i, (came, of))| {
                let (place, href) = match &of {
                    CardLink::Of { place, href } => (*place, href.clone()),
                    CardLink::Named(link) => (link.place, link.named.href.to_string()),
                };
                let link = LinkAt {
                    account: at.account,
                    room: at.room,
                    came,
                    href: href.into(),
                };
                let room = match &of {
                    CardLink::Named(of) => of.named.room.as_ref().map(|room| (of, room)),
                    CardLink::Of { .. } => None,
                };
                let label = match room {
                    Some((of, room)) => self.room_label(at.account, of, room),
                    None => self.look_label(&link),
                };
                let looked = if let Some((of, room)) = room {
                    Some(self.render_named_room(at.account, of, room))
                } else if has_look(&link.href) {
                    if !self.link_tips.looks.contains_key(&link) {
                        self.link_tips.wanted.borrow_mut().insert(link.clone());
                    }
                    self.render_look(&link)
                } else {
                    None
                };
                let id = format!("{base}.{}", i + 1);
                let open = OpenLink {
                    panel: Some(p),
                    row: row.map(|row| row.key.0),
                    link: place,
                    ask: false,
                };
                div()
                    .id(SharedString::from(id.clone()))
                    .role(Role::Button)
                    .aria_label(label)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .debug_selector(|| format!("linked-{p}-{i}"))
                    .p(scaled(4.))
                    .rounded(RADIUS_CONTROL)
                    .cursor_pointer()
                    .hover(|d| d.bg(t.hover))
                    .pressable(id, click_all(p, vec![Box::new(open)]))
                    .child(looked.unwrap_or_else(|| {
                        div()
                            .text_size(scaled(NAME))
                            .child(crate::emoji::text(said_of(&link.href, cx)))
                            .into_any_element()
                    }))
                    .into_any_element()
            });
        let more = (left_out > 0).then(|| {
            let more = format!("and {left_out} more");
            div()
                .p(scaled(4.))
                .text_size(scaled(BESIDE))
                .text_color(t.text_muted)
                .child(more)
                .into_any_element()
        });
        let shown = if count == 0 { none } else { title };
        Some(self.card_drawn(
            p,
            &base,
            shown,
            title,
            scroll,
            entries.chain(more).collect(),
        ))
    }

    /// What a label calls `room`, which `link` names.
    fn room_label(&self, account: usize, link: &LineLink, room: &RoomNamed) -> String {
        let out = self.standing(account, room.room) == Standing::Outside;
        let kind = room_kind(link, out);
        match self.called(account, room.room) {
            Some(called) => format!("{}, {kind}", called.name),
            None => kind.to_owned(),
        }
    }

    /// What a label calls `link`: by display names, never by an address,
    /// which may hold an identifier (D92).
    fn look_label(&self, link: &LinkAt) -> String {
        let Some(look) = self.link_tips.look(link) else {
            return "A link".to_owned();
        };
        match &look.names {
            LinkNames::Person(person) => format!("Link to {}", label_of(person)),
            LinkNames::Message { preview, .. } => {
                let sender = if preview.named_by_id {
                    UNNAMED_SENDER.to_owned()
                } else {
                    plain_name(&preview.sender_name)
                };
                let (text, _) = said(preview, look.asks);
                if sender.is_empty() {
                    format!("Link to a message. {text}")
                } else {
                    format!("Link to a message from {sender}: {text}")
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::replied::{Quoted, Stage};
    use kyubi_matrix::account::one_line::{Run, RunStyle};
    use kyubi_matrix::account::rows::{QuoteShown, QuoteText, ReplyPreview};

    use super::{LONGEST, NOT_HERE, body_of, has_look, said};

    #[test]
    fn a_person_and_a_message_have_more_to_say_than_their_address() {
        for (href, has) in [
            ("https://matrix.to/#/@mika:example.org", true),
            ("matrix:u/mika:example.org", true),
            ("https://matrix.to/#/!room:example.org/$event", true),
            ("https://matrix.to/#/#den:example.org/$event", true),
            ("https://matrix.to/#/#den:example.org", false),
            ("https://example.org/@mika:example.org", false),
            ("kyubi://settings/appearance.colours.theme", false),
        ] {
            assert_eq!(has_look(href), has, "{href}");
        }
    }

    #[test]
    fn a_long_message_is_cut() {
        assert_eq!(body_of("one\n\n\ntwo  \n", LONGEST), "one\ntwo");
        let long = body_of(&"\u{e9}".repeat(LONGEST + 5), LONGEST);
        assert_eq!(long.chars().count(), LONGEST + 1);
        assert!(long.ends_with('…'));
    }

    /// What the device lacks is said to be lacking only where nobody is
    /// asked for it, and a text is shown whoever was asked.
    #[test]
    fn a_message_that_is_not_here_says_so() {
        let of = |shown, stage| ReplyPreview {
            shown,
            quoted: Some(Quoted { number: 1, stage }),
            ..ReplyPreview::default()
        };
        let lacking = of(QuoteShown::Loading, Stage::NotAsked);
        assert_eq!(said(&lacking, false).0, NOT_HERE);
        assert_eq!(said(&lacking, true).0, "Loading the message…");
        let looking = of(QuoteShown::Loading, Stage::Looking);
        assert_eq!(said(&looking, false).0, "Loading the message…");
        let deleted = of(QuoteShown::Deleted, Stage::Deleted);
        assert_eq!(said(&deleted, false).0, "This message was deleted");
        let mut here = of(QuoteShown::Own, Stage::Readable);
        here.text = Some(QuoteText::Said("a\n\nb".to_owned()));
        assert_eq!(said(&here, false), ("a\nb".to_owned(), true));
        let run = |text: &str, spoiler| Run {
            text: text.into(),
            style: RunStyle {
                spoiler,
                ..RunStyle::default()
            },
            picture: None,
        };
        let line = [run("it was ", false), run("the butler", true)];
        here.text = Some(QuoteText::Line(line.into()));
        assert_eq!(said(&here, false), ("it was (spoiler)".to_owned(), true));
    }
}
