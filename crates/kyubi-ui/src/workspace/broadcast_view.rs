// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How sending to several rooms is drawn (`broadcast.rs`): the picker, the
//! question that names every account, and the run's count in the status
//! line. The picker and the question are overlays and take the keys while
//! they are open; the workspace's focus stays where it was.
//!
//! An account is drawn by its user ID and named in accessible labels by its
//! neutral label (D92, D96).

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    Action, AnyElement, App, Context, FocusHandle, Focusable as _, FontWeight, Role, SharedString,
    Toggled, Window, div, prelude::*, px, relative, uniform_list,
};
use gpui_base::input::Input;
use kyubi_core::broadcast::Checks;
use kyubi_core::navigator::Step;

use super::Workspace;
use super::badges::Badged as _;
use super::broadcast::{BroadcastStep, Flow, ForwardRoom, SeveralFile, actions, rooms_text};
use super::broadcast_tree::{Kind, Node, index};
use super::forward::{Tick, actions as forward};
use super::identity::Element;
use super::key_tip::Words;
use crate::a11y::{Pressable as _, click_handler};
use crate::accounts::Text;
use crate::assets::{Icon, icon};
use crate::device_px::preview_size;
use crate::live_region::{self, LiveRegion};
use crate::picture::{Cut, pictured_later};
use crate::scroll::scroll_bar;
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, RADIUS_SMALL, fonts, row_height, scaled,
    shape::Depth as _, spaced,
};

/// A row's height.
fn high() -> f32 {
    row_height(28., 20.)
}
/// How many rows are in view at most. The half row shows that there is more.
const IN_VIEW: f32 = 13.5;
/// How far each step of the tree is moved in.
const INDENT: f32 = 16.;
/// The longest side the question draws a picture at.
const FILE_PICTURE: f32 = 56.;
/// How many rooms the status line names of those not reached.
const NAMED: usize = 2;

/// What sending through several accounts tells whom.
fn links(flow: &Flow) -> String {
    let what = sent(flow);
    format!(
        "These accounts will post the same {what} at the same time. Anyone who reads rooms of \
         more than one of them can tell they belong to one person, and so can their homeservers, \
         from the {what} in unencrypted rooms and from the timing and size of the messages in \
         encrypted ones."
    )
}

/// The shorter form of [`links`] in the picker, which the question repeats
/// in full.
fn links_short(what: &str) -> String {
    format!(
        "Sending the same {what} through several accounts at once shows that they belong to one \
         person."
    )
}

/// What a broadcast sends, in a word.
fn sent(flow: &Flow) -> &'static str {
    if flow.file().is_some() {
        "file"
    } else {
        "text"
    }
}

/// What the file still tells every room it goes to, if anything was found in
/// it.
fn holds(flow: &Flow) -> Option<String> {
    let mut named = flow.file()?.holds.clone();
    named.sort_unstable();
    named.dedup();
    (!named.is_empty()).then(|| format!("The file still holds: {}.", named.join(", ")))
}

/// Whom the message notifies, in words.
pub(super) fn calls(flow: &Flow) -> Vec<String> {
    let everyone = flow
        .notified()
        .filter(|n| *n > 0)
        .map(|n| format!("@room may notify everyone in {}.", rooms_text(n)));
    let people = match flow.people() {
        0 => None,
        1 => Some("one person".to_owned()),
        n => Some(format!("{n} people")),
    };
    let people = people.map(|who| {
        format!(
            "The message mentions {who}. A room they are in may notify them; the others get a \
             link to them."
        )
    });
    everyone.into_iter().chain(people).collect()
}

/// What is sent, in one line: the message, or the file and its caption.
fn what_goes(flow: &Flow) -> String {
    let text = first_line(flow.message());
    match flow.file() {
        None => text,
        Some(file) if text.is_empty() => file.name.clone(),
        Some(file) => format!("{}: {text}", file.name),
    }
}

impl Workspace {
    /// What the open broadcast draws over the window: its picker or its
    /// question, or nothing.
    pub(super) fn render_broadcast(
        &self,
        window: &Window,
        cx: &Context<'_, Self>,
    ) -> Option<AnyElement> {
        let flow = self.broadcasts.flow.as_deref()?;
        if flow.question().is_some() {
            Some(self.render_question(flow, window, cx))
        } else if flow.picks() {
            Some(self.render_picker(flow, window, cx))
        } else {
            None
        }
    }

    /// The frame of both overlays, where the palette's is.
    fn broadcast_frame(&self, id: &'static str, label: &'static str, window: &Window) -> Frame {
        let t = &self.tokens;
        let (rem, view) = (window.rem_size(), window.viewport_size());
        let aside = scaled(120.).to_pixels(rem).min(view.width * 0.1);
        let above = scaled(44.).to_pixels(rem).min(view.height * 0.1);
        div()
            .id(id)
            .role(Role::Dialog)
            .aria_label(label)
            .accessibility_id(format!("kyubi.{id}"))
            .absolute()
            .child(crate::paint::overlay_mark())
            .debug_selector(move || id.to_owned())
            .top(above)
            .max_h(view.height - above - px(12.))
            .left(aside)
            .right(aside)
            .mx_auto()
            .max_w(scaled(720.))
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .p(scaled(9.))
            .bg(t.overlay)
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .floats()
            .occlude()
    }

    fn render_picker(&self, flow: &Flow, window: &Window, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let context = if flow.unfiltered() {
            "BroadcastPicker empty"
        } else {
            "BroadcastPicker"
        };
        let count = flow.shown.rows.len();
        let in_view = u16::try_from(count).map_or(IN_VIEW, |n| f32::from(n).clamp(1., IN_VIEW));
        let rows = uniform_list(
            "broadcast-rows",
            count,
            cx.processor(|this: &mut Self, range: Range<usize>, _, _| {
                let Some(flow) = this.broadcasts.flow.as_deref() else {
                    return Vec::new();
                };
                range
                    .filter_map(|row| this.render_row(flow, row))
                    .collect::<Vec<_>>()
            }),
        )
        .track_scroll(&flow.scroll)
        .h(scaled(high() * in_view))
        .min_h_0();
        let empty = (count == 0).then(|| {
            let text = if flow.reads() {
                "Reading your rooms\u{2026}"
            } else {
                "No room has that name."
            };
            div()
                .id("broadcast-nothing")
                .role(Role::Status)
                .aria_label(text)
                .px(scaled(9.))
                .py(spaced(5.))
                .text_color(t.text_muted)
                .child(text)
        });
        let on = |step: BroadcastStep| {
            move |this: &mut Self, window: &mut Window, cx: &mut Context<'_, Self>| {
                this.broadcast_step(step, window, cx);
            }
        };
        macro_rules! step {
            ($frame:expr, $($action:ident => $step:expr),+ $(,)?) => {{
                let frame = $frame;
                $(let frame = {
                    let run = on($step);
                    frame.on_action(cx.listener(
                        move |this, _: &actions::$action, w, cx| run(this, w, cx),
                    ))
                };)+
                frame
            }};
        }
        let frame = self
            .broadcast_frame("broadcast", "Send to several rooms", window)
            .key_context(context);
        step!(
            frame,
            SelectNext => BroadcastStep::Move(Step::Next),
            SelectPrev => BroadcastStep::Move(Step::Prev),
            Toggle => BroadcastStep::Toggle,
            ToggleBack => BroadcastStep::ToggleBack,
            Fold => BroadcastStep::Fold,
            Unfold => BroadcastStep::Unfold,
            ToggleMatches => BroadcastStep::ToggleMatches,
            Clear => BroadcastStep::Clear,
            Send => BroadcastStep::Send,
            Cancel => BroadcastStep::Cancel,
        )
        .on_action(cx.listener(|this, press: &actions::Press, w, cx| {
            this.broadcast_step(BroadcastStep::Press(press.row, press.fold), w, cx);
        }))
        .on_action(cx.listener(|this, check: &actions::CheckRelation, _, cx| {
            this.check_relation(check.relation, cx);
        }))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(9.))
                .px(scaled(9.))
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child("Send to several rooms"),
                )
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(what_goes(flow))),
                ),
        )
        .child(
            div()
                .h(scaled(34.))
                .flex_none()
                .px(scaled(9.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(9.))
                .border_b(OUTLINE)
                .border_color(t.divider)
                .child(icon(Icon::Search, 14.).text_color(t.text_muted))
                .child(div().flex_1().child(Input::new(&flow.filter))),
        )
        .children((count > 0).then(|| {
            div()
                .id("broadcast-list")
                .role(Role::ListBox)
                .aria_label("Rooms")
                .relative()
                .min_h_0()
                .flex()
                .flex_col()
                .child(rows)
                .child(scroll_bar(&flow.scroll))
        }))
        .children(empty)
        .child(self.render_summary(flow, cx))
        .children(spoken_row(flow))
        .into_any_element()
    }

    /// One row of the picker.
    fn render_row(&self, flow: &Flow, row: usize) -> Option<AnyElement> {
        let t = &self.tokens;
        let at = *flow.shown.rows.get(row)?;
        let node = flow.tree.nodes.get(at)?;
        let mark = flow.mark(at);
        let barred = node.own.and_then(|l| flow.barred_text(l));
        let folds = node.folds(at) && flow.unfiltered();
        let folded = flow.is_folded(at);
        let selected = row == flow.cursor;
        let holds = node.own.is_none();
        let mutes = node.own.is_some_and(|l| flow.mutes_room(l.target()));
        let said = match (barred, holds) {
            (Some(why), _) => Some(why.to_owned()),
            (None, true) if mark.held > 0 => Some(format!("{} of {}", mark.held, mark.of)),
            (None, true) => Some(mark.of.to_string()),
            (None, false) => mutes.then(|| "@room will not notify here".to_owned()),
        };
        let label = row_label(node);
        let muted = barred.is_some();
        let heading = matches!(node.kind, Kind::Window | Kind::Account);
        Some(
            div()
                .id(SharedString::from(format!("broadcast-row-{row}")))
                .role(Role::CheckBox)
                .aria_label(label)
                .when_some(said.clone(), StatefulInteractiveElement::aria_description)
                .aria_toggled(match mark.checks {
                    Checks::None => Toggled::False,
                    Checks::Some => Toggled::Mixed,
                    Checks::All => Toggled::True,
                })
                .aria_level(node.depth + 1)
                .when(folds, |d| d.aria_expanded(!folded))
                .aria_selected(selected)
                .pressable(
                    format!("kyubi.broadcast.row.{row}"),
                    click_handler(None, Box::new(actions::Press { row, fold: false })),
                )
                .debug_selector(|| format!("broadcast-row-{row}"))
                .w_full()
                .h(scaled(high()))
                .pl(scaled(6. + INDENT * depth(node.depth)))
                // Clear of the scroll bar.
                .pr(scaled(16.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(7.))
                .rounded(RADIUS_CONTROL)
                .cursor_pointer()
                .map(|d| {
                    if selected {
                        d.bg(t.selection)
                    } else {
                        d.hover(|d| d.bg(t.hover))
                    }
                })
                .child(self.fold_mark(row, folds, folded))
                .child(self.tick_box(mark.checks, muted))
                .children(self.row_face(flow, at))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .when(heading, |d| d.font_weight(FontWeight::SEMIBOLD))
                        .when(node.kind == Kind::Account, |d| d.font_family(fonts::code()))
                        .text_color(if muted || (holds && !heading) {
                            t.text_muted
                        } else {
                            t.text
                        })
                        .child(crate::emoji::text(node.name.drawn.clone())),
                )
                .children(node.detail.as_ref().map(|detail| {
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_size(scaled(11.5))
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(detail.drawn.clone()))
                }))
                .when(node.detail.is_none(), |d| d.child(div().flex_1()))
                .children(said.map(|said| {
                    div()
                        .flex_none()
                        .text_size(scaled(11.))
                        .text_color(if mutes { t.warning } else { t.text_muted })
                        .child(said)
                }))
                .into_any_element(),
        )
    }

    /// The arrow that folds a row, or the space it would take.
    fn fold_mark(&self, row: usize, folds: bool, folded: bool) -> AnyElement {
        let t = &self.tokens;
        let place = div()
            .flex_none()
            .size(scaled(16.))
            .flex()
            .items_center()
            .justify_center();
        if !folds {
            return place.into_any_element();
        }
        let (arrow, label) = if folded {
            (Icon::ChevronRight, "Unfold")
        } else {
            (Icon::ChevronDown, "Fold")
        };
        let press = click_handler(None, Box::new(actions::Press { row, fold: true }));
        place
            .id(SharedString::from(format!("broadcast-fold-{row}")))
            .role(Role::Button)
            .aria_label(label)
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.selection))
            .pressable(
                format!("kyubi.broadcast.row.{row}.fold"),
                move |event, window, cx| {
                    // The row around it would tick itself too.
                    cx.stop_propagation();
                    press(event, window, cx);
                },
            )
            .child(icon(arrow, 12.).text_color(t.text_muted))
            .into_any_element()
    }

    /// The box that shows whether a row is ticked.
    fn tick_box(&self, checks: Checks, muted: bool) -> gpui::Div {
        let t = &self.tokens;
        let ticked = checks != Checks::None;
        div()
            .flex_none()
            .size(scaled(15.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_SMALL)
            .border(OUTLINE)
            .border_color(if muted {
                t.divider
            } else if ticked {
                t.accent
            } else {
                t.border
            })
            .when(ticked, |d| d.bg(t.accent))
            .when(checks == Checks::All, |d| {
                d.child(icon(Icon::Check, 11.).text_color(t.on_accent))
            })
            .when(checks == Checks::Some, |d| {
                d.child(div().w(scaled(7.)).h(scaled(2.)).bg(t.on_accent))
            })
    }

    /// The avatar of an account's or a room's row.
    fn row_face(&self, flow: &Flow, at: usize) -> Option<gpui::Div> {
        let node = flow.tree.nodes.get(at)?;
        if let Some(account) = node.account {
            return Some(self.held_account_avatar(account, 18., Element::OnScreenAvatar));
        }
        if node.kind != Kind::Room {
            return None;
        }
        let target = node.own?.target();
        let account = index(target.account)?;
        let (room, name) = flow.room(target)?;
        let entry = self
            .accounts
            .get(account)?
            .rooms
            .iter()
            .find(|e| e.room == room)?;
        Some(self.held_room_avatar(account, entry.face, name, 18., Element::OnScreenAvatar))
    }

    /// That accounts have not said which rooms they keep out (D237), if
    /// there are any. By their labels, since the line is read out too.
    pub(super) fn silent_text(&self, flow: &Flow) -> Option<String> {
        let names: Vec<String> = flow
            .silent
            .iter()
            .map(|at| self.account_name(*at, crate::accounts::Reader::Tree))
            .collect();
        (!names.is_empty()).then(|| {
            format!(
                "{} did not answer, so a room kept out there may not be shown as such.",
                names.join(", ")
            )
        })
    }

    /// What the ticked rooms come to, what to know of it, and the buttons.
    fn render_summary(&self, flow: &Flow, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let shares = self.broadcast_shares(flow);
        let summary = self.summary(&shares);
        let mut notes: Vec<(String, bool)> = Vec::new();
        if let Some(note) = &flow.note {
            notes.push((note.clone(), true));
        }
        if flow.was_reply {
            notes.push((
                "Your message was a reply. It is sent to these rooms without that.".to_owned(),
                false,
            ));
        }
        notes.extend(flow.passed_text().map(|text| (format!("{text}."), true)));
        notes.extend(self.silent_text(flow).map(|text| (text, true)));
        if flow.left_first > 0 {
            let n = flow.left_first;
            notes.push((
                format!(
                    "{} {} already ticked through another account and {} with it.",
                    rooms_text(n),
                    if n == 1 { "was" } else { "were" },
                    if n == 1 { "stays" } else { "stay" },
                ),
                false,
            ));
        }
        notes.extend(calls(flow).into_iter().map(|note| (note, true)));
        notes.extend(holds(flow).map(|note| (note, true)));
        if shares.len() > 1 {
            notes.push((links_short(sent(flow)), true));
        }
        let keys = flow.filter.read(cx).focus_handle(cx);
        let total: usize = shares.iter().map(|(_, n)| n).sum();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .gap(scaled(6.))
            .px(scaled(9.))
            .pt(spaced(7.))
            .border_t(OUTLINE)
            .border_color(t.divider)
            .children(self.notes(notes))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(7.))
                    .child(Self::count_line("broadcast-summary", summary))
                    .when(total > 0, |d| {
                        d.child(self.broadcast_button(
                            "clear",
                            "Untick all",
                            false,
                            keys.clone(),
                            Box::new(actions::Clear),
                        ))
                    })
                    .child(self.broadcast_button(
                        "cancel",
                        "Cancel",
                        false,
                        keys.clone(),
                        Box::new(actions::Cancel),
                    ))
                    .child(self.broadcast_button(
                        "send",
                        if flow.waits() {
                            "Checking\u{2026}"
                        } else {
                            "Send"
                        },
                        true,
                        keys,
                        Box::new(actions::Send),
                    )),
            )
            .into_any_element()
    }

    /// The tick box of a room in the list a message is forwarded from, which
    /// does `press`; `label` is the room's.
    pub(crate) fn forward_box(
        &self,
        id: String,
        label: &str,
        tick: &Tick,
        press: impl Fn(&mut Window, &mut App) + 'static,
    ) -> AnyElement {
        let checks = if tick.ticked {
            Checks::All
        } else {
            Checks::None
        };
        // One that is ticked can be unticked, whatever became of its room.
        let open = tick.ticked || tick.barred.is_none();
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(format!("Tick {label}"))
            .when_some(tick.barred, StatefulInteractiveElement::aria_description)
            .aria_toggled(tick.ticked.into())
            .debug_selector(|| id.clone())
            .flex_none()
            // The whole height of the row, so that a press beside the box
            // does not open the room.
            .size(scaled(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .when(open, Styled::cursor_pointer)
            .pressable(id, move |_, window, cx| {
                // The row around it would open the room.
                cx.stop_propagation();
                press(window, cx);
            })
            .child(self.tick_box(checks, !open))
            .into_any_element()
    }

    /// What stands under the list a message is forwarded from while rooms
    /// are ticked in it: the message, how many rooms get it through which
    /// accounts, and the button that sends it. `keys` is where its keys are
    /// found.
    pub(crate) fn render_ticked(&self, keys: &FocusHandle) -> Option<AnyElement> {
        let t = &self.tokens;
        let flow = self.listed_rooms().filter(|flow| flow.ticks() > 0)?;
        let (message, file) = self.forwarding()?;
        let shares = self.broadcast_shares(flow);
        let summary = if flow.reads() {
            "Reading your rooms\u{2026}".to_owned().into()
        } else {
            self.summary(&shares)
        };
        let mut notes: Vec<(String, bool)> = Vec::new();
        notes.extend(flow.note.clone().map(|note| (note, true)));
        if shares.len() > 1 {
            let what = if file { "file" } else { "text" };
            notes.push((links_short(what), true));
        }
        let rooms = rooms_text(flow.ticks());
        let send = if file && flow.ticks() > 1 {
            format!("Review for {rooms}\u{2026}")
        } else if file {
            "Review\u{2026}".to_owned()
        } else {
            format!("Send to {rooms}")
        };
        Some(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(scaled(6.))
                .px(scaled(9.))
                .pt(spaced(7.))
                .border_t(OUTLINE)
                .border_color(t.divider)
                .child(
                    div()
                        .truncate()
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(message)),
                )
                .children(self.notes(notes))
                .child(
                    div()
                        .flex()
                        .flex_row()
                        .items_center()
                        .gap(scaled(7.))
                        .child(Self::count_line("forward-summary", summary))
                        .child(self.broadcast_button(
                            "forward_clear",
                            "Untick all",
                            false,
                            keys.clone(),
                            Box::new(forward::Clear),
                        ))
                        .child(self.broadcast_button(
                            "forward_send",
                            send,
                            true,
                            keys.clone(),
                            Box::new(forward::Send),
                        )),
                )
                .into_any_element(),
        )
    }

    /// How many of `rooms` each account sends to, in words.
    pub(super) fn rooms_summary(&self, rooms: &[ForwardRoom]) -> Text {
        let mut shares: Vec<(usize, usize)> = Vec::new();
        for room in rooms {
            match shares
                .iter_mut()
                .find(|(account, _)| *account == room.account)
            {
                Some((_, n)) => *n += 1,
                None => shares.push((room.account, 1)),
            }
        }
        self.summary(&shares)
    }

    /// The lines over the buttons, those that warn in the warning colour.
    fn notes(&self, notes: Vec<(String, bool)>) -> Vec<AnyElement> {
        let t = &self.tokens;
        let line = |(at, (note, warns)): (usize, (String, bool))| {
            div()
                .id(SharedString::from(format!("broadcast-note-{at}")))
                .role(Role::Status)
                .aria_label(note.clone())
                .text_size(scaled(12.))
                .text_color(if warns { t.warning } else { t.text_muted })
                .child(note)
                .into_any_element()
        };
        notes.into_iter().enumerate().map(line).collect()
    }

    /// How many rooms get the message, beside the buttons.
    fn count_line(id: &'static str, summary: Text) -> impl IntoElement {
        div()
            .id(id)
            .role(Role::Status)
            .aria_label(summary.label)
            .accessibility_id("kyubi.broadcast.summary")
            .flex_1()
            .min_w_0()
            .text_size(scaled(12.5))
            .child(crate::emoji::text(summary.drawn))
    }

    /// "9 rooms through 2 accounts: … (6), … (3)".
    fn summary(&self, shares: &[(usize, usize)]) -> Text {
        let total: usize = shares.iter().map(|(_, n)| n).sum();
        Text::new(|reader| match shares {
            [] => "No room is ticked.".to_owned(),
            [(account, n)] => {
                format!(
                    "{} through {}",
                    rooms_text(*n),
                    self.account_name(*account, reader)
                )
            }
            several => {
                let each: Vec<String> = several
                    .iter()
                    .map(|(a, n)| format!("{} ({n})", self.account_name(*a, reader)))
                    .collect();
                format!(
                    "{} through {} accounts: {}",
                    rooms_text(total),
                    several.len(),
                    each.join(", ")
                )
            }
        })
    }

    /// The question before a send: every account by name, with what it
    /// sends, and what sending through several of them shows.
    fn render_question(&self, flow: &Flow, window: &Window, cx: &Context<'_, Self>) -> AnyElement {
        let t = &self.tokens;
        let shares = self.broadcast_shares(flow);
        let total: usize = shares.iter().map(|(_, n)| n).sum();
        let title = if shares.len() > 1 {
            format!(
                "Send to {} through {} accounts?",
                rooms_text(total),
                shares.len()
            )
        } else {
            format!("Send to {}?", rooms_text(total))
        };
        let accounts = shares.iter().map(|(account, n)| {
            let text = Text::new(|r| self.account_name(*account, r));
            let rooms = asked_rooms(flow, *account);
            let line = div()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(9.))
                .child(self.held_account_avatar(*account, 20., Element::OnScreenAvatar))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_family(fonts::code())
                        .child(crate::emoji::text(text.drawn)),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .flex_none()
                        .text_color(t.text_muted)
                        .child(rooms_text(*n)),
                );
            div()
                .id(SharedString::from(format!("broadcast-account-{account}")))
                .role(Role::ListItem)
                .aria_label(format!("{}, {}", text.label, rooms_text(*n)))
                .aria_description(rooms.clone())
                .flex()
                .flex_col()
                .child(line)
                .child(
                    div()
                        .pl(scaled(29.))
                        .line_clamp(2)
                        .text_ellipsis()
                        .text_size(scaled(12.))
                        .text_color(t.text_muted)
                        .child(crate::emoji::text(rooms)),
                )
        });
        let mut notes: Vec<(String, bool)> = Vec::new();
        notes.extend(flow.note.clone().map(|note| (note, true)));
        notes.extend(calls(flow).into_iter().map(|note| (note, true)));
        notes.extend(holds(flow).map(|note| (note, true)));
        if shares.len() > 1 {
            notes.push((links(flow), true));
        }
        notes.extend(flow.passed_text().map(|text| (format!("{text}."), true)));
        notes.extend(self.silent_text(flow).map(|text| (text, true)));
        if flow.left_out() > 0 {
            notes.push((
                format!(
                    "{} cannot receive the message.",
                    rooms_text(flow.left_out())
                ),
                false,
            ));
        }
        if flow.was_reply {
            notes.push((
                "Your message was a reply. It is sent to these rooms without that.".to_owned(),
                false,
            ));
        }
        let keys = flow.asking.clone();
        let message = flow.message().trim();
        self.broadcast_frame("broadcast_confirm", "Send to these rooms?", window)
            .key_context("BroadcastConfirm")
            .track_focus(&flow.asking)
            .on_action(cx.listener(|this, _: &actions::Confirm, w, cx| {
                this.broadcast_step(BroadcastStep::Confirm, w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Decline, w, cx| {
                this.broadcast_step(BroadcastStep::Decline, w, cx);
            }))
            .p(scaled(16.))
            .gap(scaled(12.))
            .child(
                div()
                    .text_size(scaled(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title),
            )
            .child(
                div()
                    .flex_none()
                    .px(scaled(9.))
                    .py(spaced(6.))
                    .rounded(RADIUS_CONTROL)
                    .bg(t.surface)
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(12.))
                    .children(flow.file().and_then(file_picture))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .children(flow.file().map(|file| {
                                div()
                                    .child(crate::emoji::text(file.name.clone()))
                                    .child(div().text_color(t.text_muted).child(file.is.clone()))
                            }))
                            .children((!message.is_empty()).then(|| {
                                div()
                                    .line_clamp(3)
                                    .text_ellipsis()
                                    .child(crate::emoji::text(message.to_owned()))
                            })),
                    ),
            )
            .child(
                div()
                    .id("broadcast-accounts")
                    .role(Role::List)
                    .aria_label("Accounts")
                    .flex()
                    .flex_col()
                    .gap(scaled(7.))
                    .children(accounts),
            )
            .children(notes.into_iter().enumerate().map(|(at, (note, warns))| {
                div()
                    .id(SharedString::from(format!("broadcast-warning-{at}")))
                    .role(Role::Status)
                    .aria_label(note.clone())
                    .text_color(if warns { t.warning } else { t.text_muted })
                    .child(note)
            }))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .justify_end()
                    .gap(scaled(7.))
                    .child(self.broadcast_button(
                        "decline",
                        if flow.goes_back() { "Back" } else { "Cancel" },
                        false,
                        keys.clone(),
                        Box::new(actions::Decline),
                    ))
                    .child(self.broadcast_button(
                        "confirm",
                        if flow.waits() {
                            "Checking\u{2026}"
                        } else {
                            "Send"
                        },
                        true,
                        keys,
                        Box::new(actions::Confirm),
                    )),
            )
            .into_any_element()
    }

    /// A button of the picker or the question, whose key `keys` finds.
    fn broadcast_button(
        &self,
        id: &'static str,
        label: impl Into<SharedString>,
        strong: bool,
        keys: FocusHandle,
        action: Box<dyn Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        let label = label.into();
        let named = action.boxed_clone();
        let tip = self.badge_tip_in(Words::OnButton(label.clone()), vec![keys], move |_| {
            vec![named.boxed_clone()]
        });
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label.clone())
            .debug_selector(|| format!("broadcast-{id}"))
            .pressable(format!("kyubi.broadcast.{id}"), click_handler(None, action))
            .key_tipped(tip)
            .cursor_pointer()
            .flex_none()
            .px(scaled(12.))
            .py(spaced(5.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(if strong { t.accent } else { t.divider })
            .bg(t.surface_raised)
            .hover(|d| d.border_color(t.border))
            .text_size(scaled(12.5))
            .when(strong, |d| d.font_weight(FontWeight::SEMIBOLD))
            .child(label)
            .into_any_element()
    }

    /// The status line's part of a broadcast: how far a run is, or which
    /// rooms the last one did not reach.
    pub(super) fn render_broadcast_status(&self) -> Option<AnyElement> {
        let t = &self.tokens;
        let (text, buttons) = if let Some(run) = self.broadcast_run() {
            let total = run.sent + run.failed + run.sending + run.waiting;
            let held = self.broadcast_is_held();
            let paused = if held { ", paused" } else { "" };
            let text = format!("Broadcast: {} of {total} sent{paused}", run.sent);
            let stop: Vec<(&'static str, &'static str, Box<dyn Action>)> =
                vec![("stop", "Stop", Box::new(actions::Stop))];
            (text, stop)
        } else {
            let unsent = self.broadcasts.unsent.as_ref()?;
            let mut then: Vec<(&'static str, &'static str, Box<dyn Action>)> = Vec::new();
            if unsent.again() {
                then.push(("retry", "Try again", Box::new(actions::RetryFailed)));
            }
            then.push(("dismiss", "Dismiss", Box::new(actions::DismissFailed)));
            (unsent.text(NAMED), then)
        };
        let buttons = buttons.into_iter().map(|(id, label, action)| {
            div()
                .id(SharedString::from(format!("broadcast-status-{id}")))
                .debug_selector(|| format!("broadcast-status-{id}"))
                .role(Role::Button)
                .aria_label(label)
                .key_tipped(self.badge_tip(
                    Words::OnButton(label.into()),
                    None,
                    action.boxed_clone(),
                ))
                .pressable(
                    format!("kyubi.status.broadcast.{id}"),
                    click_handler(None, action),
                )
                .cursor_pointer()
                .flex_none()
                .px(scaled(5.))
                .rounded(RADIUS_CONTROL)
                .text_color(t.link)
                .hover(|d| d.bg(t.hover))
                .child(label)
        });
        Some(
            div()
                .flex()
                .flex_row()
                // Long names of rooms are cut, and the buttons never are.
                .min_w_0()
                .max_w(relative(0.75))
                .items_center()
                .gap(scaled(5.))
                .child(
                    div()
                        .id("broadcast-status")
                        .debug_selector(|| "broadcast-status".to_owned())
                        .role(Role::Status)
                        .aria_label(text.clone())
                        .accessibility_id("kyubi.status.broadcast")
                        .min_w_0()
                        .truncate()
                        .text_color(t.text)
                        .child(crate::emoji::text(text)),
                )
                .children(buttons)
                .into_any_element(),
        )
    }
}

type Frame = gpui::Stateful<gpui::Div>;

/// A row's name, and what is said beside it, as a screen reader reads them.
fn row_label(node: &Node) -> String {
    match &node.detail {
        Some(detail) => format!("{}, {}", node.name.label, detail.label),
        None => node.name.label.clone(),
    }
}

/// The row the arrow keys are on, spoken: they stay in the filter, so no row
/// can claim to be the focused one.
fn spoken_row(flow: &Flow) -> Option<LiveRegion> {
    let at = *flow.shown.rows.get(flow.cursor)?;
    let node = flow.tree.nodes.get(at)?;
    let state = match (
        node.own.and_then(|l| flow.barred_text(l)),
        flow.mark(at).checks,
    ) {
        (Some(why), _) => why,
        (None, Checks::None) => "not ticked",
        (None, Checks::Some) => "partly ticked",
        (None, Checks::All) => "ticked",
    };
    let (name, count) = (row_label(node), flow.shown.rows.len());
    live_region::selection("kyubi.broadcast.selection", Some(&name), flow.cursor, count)
        .map(|region| region.stating(state))
}

/// How often a row at `depth` is moved in.
fn depth(depth: usize) -> f32 {
    u16::try_from(depth).map_or(0., f32::from)
}

/// The small picture of the file that goes out, if there is one.
fn file_picture(file: &SeveralFile) -> Option<AnyElement> {
    let picture = Rc::clone(file.picture.as_ref()?);
    let (width, height) = preview_size(None, Some(picture.dimensions()), FILE_PICTURE);
    Some(
        div()
            .id("broadcast-file-picture")
            .role(Role::Image)
            .aria_label("The picture as it is sent")
            .flex_none()
            .w(scaled(width))
            .h(scaled(height))
            .child(pictured_later(picture, Cut::Rounded(RADIUS_CONTROL)).size_full())
            .into_any_element(),
    )
}

/// The rooms the question would send to through the account at `account`, by
/// name.
fn asked_rooms(flow: &Flow, account: usize) -> String {
    let Some(question) = flow.question() else {
        return String::new();
    };
    let names: Vec<&str> = question
        .targets()
        .iter()
        .filter(|t| index(t.account) == Some(account))
        .filter_map(|t| flow.room(*t).map(|(_, name)| name))
        .collect();
    names.join(", ")
}

/// The message's first line with something on it.
fn first_line(text: &str) -> String {
    text.lines()
        .find(|line| !line.trim().is_empty())
        .unwrap_or_default()
        .to_owned()
}
