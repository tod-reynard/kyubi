// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The question about a link that came from outside Kyubi
//! ([D711](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Links from outside](../../../../docs/ui-and-keyboard.md#links-from-outside)).
//!
//! Such a link opens nothing by itself. A card over the window says that
//! something outside Kyubi asks, shows the whole link, and has a button for
//! each account that could open it, or one for a link to Kyubi itself. When
//! the question shows, which answer counts and for what is the core's
//! (`kyubi_core::outside_link::LinkQuestion`, KL-15 to KL-17). What a link
//! opens then is what a click on it in a message opens, so a room that the
//! account has not joined asks again, in the same card.
//!
//! No button is chosen until somebody chooses one: `enter` alone opens
//! nothing. The link stands in the card and nowhere else, not in a label, the
//! snapshot, the status line or a log line.
//!
//! [`Outside`] exists before the window does, so that a link can wait while
//! Kyubi is locked. It never reads the stage but to draw, since the stage's
//! own actions call it.

use std::time::Instant;

use gpui::{
    AnyElement, AnyWindowHandle, App, AppContext as _, Context, Entity, FocusHandle, FontWeight,
    Global, IntoElement, MouseButton, ParentElement as _, Render, Role, ScrollHandle, SharedString,
    StatefulInteractiveElement as _, Styled as _, Subscription, Task, WeakEntity, Window, div,
    prelude::*, px,
};
use kyubi_core::app_link::{AppLink, LinkGuard, LinkInput, guarded};
use kyubi_core::ids::{MatrixUri, UriKind};
use kyubi_core::outside_link::{
    Answered, Arrival, LinkAnswer, LinkQuestion, Opens, OutsideLink, from_outside,
};
use kyubi_matrix::log_events;
use kyubi_matrix::storage::AcctId;
use tokio::sync::mpsc;

use super::Stage;
use crate::a11y::{Pressable as _, shortcut};
use crate::accounts::Text;
use crate::actions::link_question as actions;
use crate::assets::{MONO, SANS};
use crate::emoji::faces::EmojiFaces as _;
use crate::live_region::{self, LiveRegion};
use crate::settings::SettingsGlobal;
use crate::settings_editor;
use crate::theme::{MARK, OUTLINE, RADIUS_CONTROL, RADIUS_OVERLAY, line_colour, scaled};
use crate::workspace::UNKNOWN_LINK;

/// What the card says to somebody whose key or click came too early.
const EARLY: &str = "Kyubi waits a second before it takes an answer, in case you meant to press \
                     something else. Press again";
/// Said where no button is chosen.
const CHOOSE: &str = "Refused: choose an answer first";
/// Said where no question waits.
const NOTHING_ASKED: &str = "Refused: no link from outside waits for an answer";
/// Said of a text that is no link Kyubi takes from outside.
const NOT_TAKEN: &str = "Refused: not a matrix: or kyubi: link";

/// The one of this process, which there is before a window.
struct OutsideGlobal(Entity<Outside>);

impl Global for OutsideGlobal {}

/// Has the window ask about `first`, the link that Kyubi was started with,
/// and about each of `more`, until Kyubi quits: the receiver goes then, and
/// a start that gives a link learns that nobody has taken it.
pub fn take_links(first: Option<OutsideLink>, mut more: mpsc::Receiver<OutsideLink>, cx: &mut App) {
    let outside = cx.new(Outside::new);
    cx.set_global(OutsideGlobal(outside.clone()));
    let weak = outside.downgrade();
    let taking = cx.spawn(async move |cx| {
        while let Some(link) = more.recv().await {
            let Some(outside) = weak.upgrade() else {
                return;
            };
            cx.update(|cx| arrive(&outside, link, cx));
        }
    });
    outside.update(cx, |this, _| this.taking = Some(taking));
    let weak = outside.downgrade();
    cx.on_app_quit(move |cx| {
        let _gone = weak.update(cx, Outside::stop);
        std::future::ready(())
    })
    .detach();
    if let Some(first) = first {
        arrive(&outside, first, cx);
    }
}

/// The question of this process, or one of the stage's own, as in a test.
pub(super) fn of_process(cx: &mut App) -> Entity<Outside> {
    match cx.try_global::<OutsideGlobal>() {
        Some(global) => global.0.clone(),
        None => cx.new(Outside::new),
    }
}

/// Takes a link that another program gave.
fn arrive(outside: &Entity<Outside>, link: OutsideLink, cx: &mut App) {
    if let Some(own) = outside.read(cx).window {
        // A window that is gone has nobody to ask.
        let _gone = own.update(cx, |_, window, cx| {
            outside.update(cx, |this, cx| this.arrived(link, window, cx));
        });
        return;
    }
    outside.update(cx, |this, cx| {
        let now = this.clock(cx);
        let came = this.question.arrives(link, now, false);
        log_arrival(came);
    });
    // The window that asks for the passphrase, which the link waits behind.
    // Whoever clicked the link sees why nothing opens.
    if let Some(locked) = cx.windows().first() {
        let _gone = locked.update(cx, |_, window, _| window.activate_window());
    }
}

fn log_arrival(came: Arrival) {
    let outcome = match came {
        Arrival::Asks => "asks",
        Arrival::Waits => "waits",
        Arrival::Unknown => "unknown",
        Arrival::Dropped => "dropped",
    };
    tracing::info!(name: log_events::LINK_ARRIVED, outcome);
}

/// What a button of the card does.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Press {
    /// Answers the question about the link.
    Link(LinkAnswer),
    /// Joins the room that the link names, or does not.
    Join(bool),
}

/// The second question: the account has not joined the room.
struct Join {
    /// Tells it from another one: a button answers the question it stood in.
    number: u64,
    /// The account that asks.
    account: AcctId,
    /// The link.
    href: String,
    /// Holds back a key or a click that was meant for something else.
    guard: Option<LinkGuard>,
}

/// What the card asks, for the snapshot.
pub(crate) struct Asks {
    /// What it is about: `matrix`, `setting` or `join`.
    pub about: &'static str,
    /// How many buttons it has.
    pub answers: usize,
    /// The one that is chosen, from 0.
    pub chosen: Option<usize>,
}

/// The question about a link from outside, whether one shows or not.
pub(crate) struct Outside {
    question: LinkQuestion,
    /// Every account that has had a button, each at the place of its number.
    /// It only grows, so that a number never comes to mean another account.
    numbers: Vec<AcctId>,
    /// The numbers of those that have one now.
    present: Vec<u64>,
    /// Whether no profile is connected, so that no settings can be shown.
    resting: bool,
    join: Option<Join>,
    /// How many of [`Self::join`] there have been.
    joins: u64,
    /// The button that `enter` presses.
    chosen: Option<Press>,
    /// Whether the last key or click came too early.
    early: bool,
    focus: FocusHandle,
    /// What had the keys before the card, and gets them back.
    back: Option<FocusHandle>,
    /// Of the link.
    scroll: ScrollHandle,
    /// Of the accounts' buttons.
    list: ScrollHandle,
    stage: WeakEntity<Stage>,
    window: Option<AnyWindowHandle>,
    /// What the question's times count from.
    made: Instant,
    /// Takes the links that arrive, until Kyubi quits.
    taking: Option<Task<()>>,
    keys: Vec<Subscription>,
}

impl Outside {
    fn new(cx: &mut Context<'_, Self>) -> Self {
        Self {
            question: LinkQuestion::new(),
            numbers: Vec::new(),
            present: Vec::new(),
            resting: true,
            join: None,
            joins: 0,
            chosen: None,
            early: false,
            focus: cx.focus_handle(),
            back: None,
            scroll: ScrollHandle::new(),
            list: ScrollHandle::new(),
            stage: WeakEntity::new_invalid(),
            window: None,
            made: cx.background_executor().now(),
            taking: None,
            keys: Vec::new(),
        }
    }

    /// The time `cx` has, as the question counts it.
    fn clock(&self, cx: &App) -> u64 {
        let now = cx.background_executor().now();
        u64::try_from(now.saturating_duration_since(self.made).as_millis()).unwrap_or(u64::MAX)
    }

    /// Kyubi is unlocked and `window` is its window: a link that waited is
    /// asked about now.
    pub(super) fn sit(
        &mut self,
        stage: WeakEntity<Stage>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.stage = stage;
        self.window = Some(window.window_handle());
        // Whether it has the keys is the stage's to know.
        self.keys = vec![
            cx.on_focus(&self.focus, window, |_, _, cx| cx.notify()),
            cx.on_blur(&self.focus, window, |_, _, cx| cx.notify()),
        ];
        let now = self.clock(cx);
        self.question.unlocks(now, window.is_window_active());
        if self.question.shown().is_some() {
            self.come_up(window, cx);
        }
    }

    /// Takes no link any more, and forgets the one that waits: Kyubi quits,
    /// or locks itself, which is a start of its own.
    pub(super) fn stop(&mut self, cx: &mut Context<'_, Self>) {
        self.taking = None;
        self.question.locks();
        self.join = None;
        cx.notify();
    }

    /// `link::FromOutside`: does with `uri` what it does with a link that
    /// another program gave.
    pub(super) fn given(&mut self, uri: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        match from_outside(uri.as_bytes()) {
            Some(link) => self.arrived(link, window, cx),
            None => self.say(NOT_TAKEN, window, cx),
        }
    }

    fn arrived(&mut self, link: OutsideLink, window: &mut Window, cx: &mut Context<'_, Self>) {
        let now = self.clock(cx);
        let came = self.question.arrives(link, now, window.is_window_active());
        log_arrival(came);
        match came {
            Arrival::Asks => {
                self.join = None;
                self.come_up(window, cx);
            }
            Arrival::Unknown => {
                // The core starts the second of the question again, and this
                // is the other one.
                if let Some(join) = &mut self.join {
                    join.guard = Some(LinkGuard::opened(now));
                }
                window.activate_window();
                self.say(UNKNOWN_LINK, window, cx);
            }
            Arrival::Waits | Arrival::Dropped => {}
        }
        cx.notify();
    }

    /// The question about a link has just come up, with no button chosen. It
    /// takes the keys only where the window was not the active one.
    fn come_up(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.chosen = None;
        self.early = false;
        self.scroll = ScrollHandle::new();
        self.list = ScrollHandle::new();
        if self.question.shown().is_some_and(|q| q.takes_keys) {
            window.activate_window();
            self.take_keys(window, cx);
        }
        cx.notify();
    }

    /// Whether the card shows.
    pub(super) fn shows(&self) -> bool {
        self.question.shown().is_some() || self.join.is_some()
    }

    /// Whether the card has the keys.
    pub(super) fn has_keys(&self, window: &Window) -> bool {
        self.shows() && self.focus.is_focused(window)
    }

    /// The profile that was entered took the keys the card had.
    pub(super) fn keep_keys(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.back = None;
        if self.shows() {
            window.focus(&self.focus, cx);
        }
    }

    fn take_keys(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.focus.is_focused(window) {
            self.back = window.focused(cx);
            window.focus(&self.focus, cx);
        }
    }

    /// Gives the keys back, where the card has them.
    fn give_keys_back(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let had = self.focus.is_focused(window);
        let back = self.back.take();
        if !had {
            return;
        }
        let stage = self.stage.clone();
        window.defer(cx, move |window, cx| {
            let _gone = stage.update(cx, |stage, cx| stage.after_question(back, window, cx));
        });
    }

    /// `link_question::GoTo`: brings the keys to the question that shows.
    pub(super) fn go_to(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.shows() {
            return self.say(NOTHING_ASKED, window, cx);
        }
        self.pressed(cx);
        self.take_keys(window, cx);
        cx.notify();
    }

    /// The window became the active one: what was just pressed may have been
    /// meant for another program.
    pub(super) fn window_active(&mut self, cx: &mut Context<'_, Self>) {
        let now = self.clock(cx);
        self.question.window_active(now);
        if let Some(join) = &mut self.join {
            join.guard = Some(LinkGuard::opened(now));
        }
    }

    /// The accounts that the window's profile has, in their order; `resting`
    /// where no profile is connected.
    pub(super) fn accounts_are(
        &mut self,
        accounts: &[AcctId],
        resting: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.resting = resting;
        let present: Vec<u64> = accounts.iter().map(|acct| self.number_of(*acct)).collect();
        if present == self.present {
            return;
        }
        self.present = present;
        let now = self.clock(cx);
        self.question.accounts_are(&self.present, now);
        self.join.take_if(|join| !accounts.contains(&join.account));
        // The same button may be another account's now.
        self.chosen = None;
        cx.notify();
    }

    fn number_of(&mut self, acct: AcctId) -> u64 {
        let at = self.numbers.iter().position(|known| *known == acct);
        let at = at.unwrap_or_else(|| {
            self.numbers.push(acct);
            self.numbers.len() - 1
        });
        at.try_into().unwrap_or(u64::MAX)
    }

    fn account(&self, number: u64) -> Option<AcctId> {
        self.numbers.get(usize::try_from(number).ok()?).copied()
    }

    /// Asks whether `account` is to join the room that `href` names. The
    /// keys come here only where the user `waited` for the answer.
    pub(super) fn ask_join(
        &mut self,
        account: AcctId,
        href: String,
        waited: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // A newer link that waits for its answer stays, and an account that
        // has left the window since joins nothing.
        let number = self.number_of(account);
        if self.question.shown().is_some() || !self.present.contains(&number) {
            return;
        }
        self.joins += 1;
        self.join = Some(Join {
            number: self.joins,
            account,
            href,
            guard: Some(LinkGuard::opened(self.clock(cx))),
        });
        self.chosen = None;
        self.early = false;
        self.scroll = ScrollHandle::new();
        if waited {
            self.take_keys(window, cx);
        }
        cx.notify();
    }

    /// The buttons of the card, in their order, and the number of the
    /// question they answer.
    fn buttons(&self, cx: &App) -> (u64, Vec<Press>) {
        let Some(question) = self.question.shown() else {
            let number = self.join.as_ref().map_or(0, |join| join.number);
            return (number, vec![Press::Join(true), Press::Join(false)]);
        };
        let mut buttons: Vec<Press> = match question.link.opens() {
            Opens::Matrix => question
                .accounts
                .iter()
                .map(|&account| Press::Link(LinkAnswer::As { account }))
                .collect(),
            Opens::Kyubi { link } => (!self.resting && titled(link, cx).is_some())
                .then_some(Press::Link(LinkAnswer::Open))
                .into_iter()
                .collect(),
        };
        buttons.push(Press::Link(LinkAnswer::Dismiss));
        (question.number, buttons)
    }

    /// Chooses the next button, or the one before.
    pub(super) fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.shows() {
            return self.say(NOTHING_ASKED, window, cx);
        }
        self.pressed(cx);
        let (_, buttons) = self.buttons(cx);
        let last = buttons.len() - 1;
        let at = self
            .chosen
            .and_then(|chosen| buttons.iter().position(|b| *b == chosen));
        let next = match (at, forward) {
            (None, true) => 0,
            (None, false) => last,
            (Some(at), true) => {
                if at == last {
                    0
                } else {
                    at + 1
                }
            }
            (Some(at), false) => at.checked_sub(1).unwrap_or(last),
        };
        self.chosen = buttons.get(next).copied();
        // The last button stands below the list and is always seen.
        self.list.scroll_to_item(next);
        cx.notify();
    }

    /// Scrolls a long link by most of what is seen of it.
    pub(super) fn scroll(&mut self, down: bool, cx: &mut Context<'_, Self>) {
        self.pressed(cx);
        let step = self.scroll.bounds().size.height * 0.8;
        let mut offset = self.scroll.offset();
        let end = -self.scroll.max_offset().y;
        offset.y = if down {
            (offset.y - step).max(end)
        } else {
            (offset.y + step).min(px(0.))
        };
        self.scroll.set_offset(offset);
        cx.notify();
    }

    /// `link_question::Confirm`: presses the chosen button.
    pub(super) fn confirm(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.shows() {
            return self.say(NOTHING_ASKED, window, cx);
        }
        if let Some(press) = self.chosen {
            let (number, _) = self.buttons(cx);
            self.press(number, press, window, cx);
        } else {
            self.pressed(cx);
            self.say(CHOOSE, window, cx);
        }
    }

    /// `link_question::Dismiss`: opens nothing.
    pub(super) fn dismiss(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.shows() {
            return self.say(NOTHING_ASKED, window, cx);
        }
        let (number, buttons) = self.buttons(cx);
        if let Some(last) = buttons.last() {
            self.press(number, *last, window, cx);
        }
    }

    /// A key or a click that answers nothing.
    fn pressed(&mut self, cx: &App) {
        let now = self.clock(cx);
        self.question.pressed(now);
        if let Some(join) = &mut self.join {
            join.guard = guarded(join.guard, LinkInput::Click, now).guard;
        }
    }

    /// The button `press` of question `number` was pressed.
    fn press(
        &mut self,
        number: u64,
        press: Press,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let now = self.clock(cx);
        let stage = self.stage.clone();
        match press {
            Press::Link(answer) => match self.question.answered(number, answer, now) {
                Answered::Nothing => self.early = true,
                Answered::Dismissed => self.over("dismissed", window, cx),
                Answered::Opens { link, account } => {
                    let account = account.and_then(|number| self.account(number));
                    self.over("opened", window, cx);
                    window.defer(cx, move |window, cx| {
                        let _gone = stage.update(cx, |stage, cx| {
                            stage.open_from_outside(&link, account, window, cx);
                        });
                    });
                }
            },
            Press::Join(joins) => {
                let Some(join) = self.join.as_mut().filter(|join| join.number == number) else {
                    return;
                };
                // The rule for a click, for keys too: a second without one.
                let answer = guarded(join.guard, LinkInput::Click, now);
                join.guard = answer.guard;
                if !answer.acts {
                    self.early = true;
                    return cx.notify();
                }
                let Some(join) = self.join.take() else {
                    return;
                };
                self.over(if joins { "opened" } else { "dismissed" }, window, cx);
                if joins {
                    window.defer(cx, move |window, cx| {
                        let _gone = stage.update(cx, |stage, cx| {
                            stage.follow_from_outside(join.account, join.href, true, window, cx);
                        });
                    });
                }
            }
        }
        cx.notify();
    }

    /// The question that showed is over.
    fn over(&mut self, outcome: &'static str, window: &mut Window, cx: &mut Context<'_, Self>) {
        tracing::info!(name: log_events::LINK_ANSWERED, outcome);
        self.chosen = None;
        self.early = false;
        self.give_keys_back(window, cx);
        cx.notify();
    }

    /// Says `text` in the window's status line.
    fn say(&self, text: &'static str, window: &Window, cx: &mut App) {
        let stage = self.stage.clone();
        window.defer(cx, move |_, cx| {
            let _gone = stage.update(cx, |stage, cx| stage.say(text, cx));
        });
    }

    /// What the card asks.
    pub(super) fn asks(&self, cx: &App) -> Option<Asks> {
        if !self.shows() {
            return None;
        }
        let (_, buttons) = self.buttons(cx);
        Some(Asks {
            about: match self.question.shown().map(|question| question.link.opens()) {
                None => "join",
                Some(Opens::Matrix) => "matrix",
                Some(Opens::Kyubi { .. }) => "setting",
            },
            answers: buttons.len(),
            chosen: self
                .chosen
                .and_then(|chosen| buttons.iter().position(|b| *b == chosen)),
        })
    }
}

/// The heading and the title of the setting `link` names, where there is one.
fn titled(link: &AppLink, cx: &App) -> Option<(&'static str, &'static str)> {
    let AppLink::Setting { key } = link else {
        return None;
    };
    settings_editor::called(&cx.try_global::<SettingsGlobal>()?.0, key.as_str())
}

/// Where a `matrix:` link leads, in words.
fn leads_to(link: &str) -> &'static str {
    match MatrixUri::parse(link) {
        Ok(uri) if uri.kind() == UriKind::User => "It leads to a person.",
        Ok(uri) if uri.event().is_some() => "It leads to a message in a room.",
        _ => "It leads to a room.",
    }
}

/// What the card says.
struct Said {
    title: &'static str,
    text: Text,
    link: String,
}

impl Outside {
    /// What the card says, with accounts named by `names`.
    fn said(&self, names: &dyn Fn(AcctId) -> Text, cx: &App) -> Option<Said> {
        const TITLE: &str = "Something outside Kyubi wants to open a link";
        let Some(question) = self.question.shown() else {
            let join = self.join.as_ref()?;
            let account = names(join.account);
            let text = |name: &str| format!("{name} has not joined the room that the link names.");
            return Some(Said {
                title: "Join the room?",
                text: Text {
                    drawn: text(&account.drawn),
                    label: text(&account.label),
                },
                link: join.href.clone(),
            });
        };
        let link = question.link.text().to_owned();
        let text = match question.link.opens() {
            Opens::Matrix if question.accounts.is_empty() => format!(
                "{} Kyubi has no account connected that could open it.",
                leads_to(&link)
            ),
            Opens::Matrix => format!(
                "{} The account you choose asks its homeserver about it.",
                leads_to(&link)
            ),
            Opens::Kyubi { link } => match titled(link, cx) {
                Some((heading, title)) if self.resting => format!(
                    "It shows the setting \u{201c}{title}\u{201d}, under {heading}. Connect a \
                     profile first."
                ),
                Some((heading, title)) => format!(
                    "It shows the setting \u{201c}{title}\u{201d}, under {heading}, and changes \
                     nothing."
                ),
                None => "It names a setting that this version of Kyubi does not have.".to_owned(),
            },
        };
        Some(Said {
            title: TITLE,
            text: text.into(),
            link,
        })
    }

    /// What button `press` says.
    fn words(&self, press: Press, names: &dyn Fn(AcctId) -> Text) -> Text {
        let as_whom = |does: &str, account: Option<AcctId>| {
            let name = account.map(names);
            Text {
                drawn: name.as_ref().map_or_else(
                    || does.to_owned(),
                    |name| format!("{does} as {}", name.drawn),
                ),
                label: name.as_ref().map_or_else(
                    || does.to_owned(),
                    |name| format!("{does} as {}", name.label),
                ),
            }
        };
        match press {
            Press::Link(LinkAnswer::As { account }) => as_whom("Open", self.account(account)),
            Press::Link(LinkAnswer::Open) => "Show the setting".to_owned().into(),
            Press::Link(LinkAnswer::Dismiss) => "Don\u{2019}t open".to_owned().into(),
            Press::Join(true) => as_whom("Join", self.join.as_ref().map(|join| join.account)),
            Press::Join(false) => "Don\u{2019}t join".to_owned().into(),
        }
    }
}

impl Render for Outside {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let Some(workspace) = self
            .stage
            .upgrade()
            .map(|stage| stage.read(cx).workspace().clone())
        else {
            return div().into_any_element();
        };
        let workspace = workspace.read(cx);
        let t = workspace.tokens();
        let names = |acct| workspace.account_called(acct);
        let Some(said) = self.said(&names, cx) else {
            return div().into_any_element();
        };
        let (number, buttons) = self.buttons(cx);
        let count = buttons.len();
        let chosen = self
            .chosen
            .and_then(|chosen| buttons.iter().position(|b| *b == chosen));
        let words: Vec<Text> = buttons.iter().map(|b| self.words(*b, &names)).collect();
        let spoken = live_region::selection(
            "kyubi.link_question.selection",
            chosen
                .and_then(|at| words.get(at))
                .map(|words| words.label.as_str()),
            chosen.unwrap_or_default(),
            count,
        );
        let has_keys = self.focus.is_focused(window);
        let mut drawn: Vec<AnyElement> = buttons
            .iter()
            .zip(words)
            .enumerate()
            .map(|(at, (&press, words))| {
                let selected = chosen == Some(at);
                // What a key does here holds only while the card has the keys.
                let key = if !has_keys {
                    None
                } else if at + 1 == count {
                    shortcut(&actions::Dismiss, &self.focus, window, cx)
                } else if selected {
                    shortcut(&actions::Confirm, &self.focus, window, cx)
                } else {
                    None
                };
                div()
                    .id(("link-question-answer", at))
                    .role(Role::Button)
                    .aria_label(words.label)
                    .aria_selected(selected)
                    .debug_selector(move || format!("link-question-{at}"))
                    .px(scaled(11.))
                    .py(scaled(6.))
                    .rounded(RADIUS_CONTROL)
                    .cursor_pointer()
                    .border(MARK)
                    .border_color(if selected {
                        t.accent
                    } else {
                        line_colour(t.divider)
                    })
                    .when(selected, |d| d.bg(t.selection))
                    .hover(|d| d.bg(t.hover))
                    .flex()
                    .flex_none()
                    .justify_between()
                    .gap(scaled(8.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(crate::emoji::text(words.drawn)),
                    )
                    .children(key.map(|key| div().flex_none().text_color(t.text_muted).child(key)))
                    .pressable(
                        format!("kyubi.link_question.answer.{}", at + 1),
                        cx.listener(move |this, _, window, cx| {
                            this.press(number, press, window, cx);
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        // Whatever else has room, the way out has.
        let no = drawn.pop();
        let reach = (!has_keys)
            .then(|| shortcut(&actions::GoTo, &self.focus, window, cx))
            .flatten();
        let view = window.viewport_size();
        let note: Option<SharedString> = self.early.then(|| EARLY.into());
        div()
            .id("link-question")
            .role(Role::AlertDialog)
            .aria_label(said.title)
            .accessibility_id("kyubi.link_question")
            .debug_selector(|| "link-question".to_owned())
            .key_context("LinkQuestion")
            .track_focus(&self.focus)
            .child(crate::paint::overlay_mark())
            .w(scaled(460.))
            .max_w_full()
            .max_h(view.height - px(80.))
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .p(scaled(14.))
            .bg(t.overlay)
            .text_color(t.text)
            .font_family(SANS)
            .emoji_faces()
            .text_size(scaled(crate::theme::TEXT))
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(RADIUS_OVERLAY)
            .shadow_lg()
            .occlude()
            .on_any_mouse_down(cx.listener(|this, _, _, cx| this.pressed(cx)))
            .on_key_down(cx.listener(|this, _, _, cx| this.pressed(cx)))
            // The question stays, and the press is the workspace's.
            .on_mouse_down_out(
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if event.button == MouseButton::Left && this.has_keys(window) {
                        let back = this.back.take();
                        let _gone = this.stage.update(cx, |stage, cx| {
                            stage.after_question(back, window, cx);
                        });
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(scaled(8.))
                    .child(
                        div()
                            .min_w_0()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(said.title),
                    )
                    // The way here from what has the keys.
                    .children(reach.map(|key| {
                        div()
                            .flex_none()
                            .font_family(MONO)
                            .text_size(scaled(12.))
                            .text_color(t.text_muted)
                            .child(key)
                    })),
            )
            .child(
                div()
                    .id("link-question-text")
                    .role(Role::Paragraph)
                    .aria_label(said.text.label)
                    .flex_none()
                    .text_color(t.text_muted)
                    .child(crate::emoji::text(said.text.drawn)),
            )
            .child(
                div()
                    .id("link-question-link")
                    .debug_selector(|| "link-question-link".to_owned())
                    // Three lines of it at least.
                    .min_h(scaled(64.))
                    .overflow_y_scroll()
                    .track_scroll(&self.scroll)
                    .px(scaled(9.))
                    .py(scaled(6.))
                    .rounded(RADIUS_CONTROL)
                    .bg(t.background)
                    .font_family(MONO)
                    .text_size(scaled(12.))
                    .text_color(t.link)
                    .child(said.link),
            )
            .children(note.map(|note| {
                div()
                    .id("link-question-note")
                    .role(Role::Status)
                    .aria_label(note.clone())
                    .debug_selector(|| "link-question-note".to_owned())
                    .flex_none()
                    .text_size(scaled(12.))
                    .child(note)
            }))
            .when(!drawn.is_empty(), |card| {
                card.child(
                    div()
                        .id("link-question-answers")
                        .debug_selector(|| "link-question-answers".to_owned())
                        // One button and a part of the next.
                        .min_h(scaled(if count > 2 { 44. } else { 32. }))
                        .overflow_y_scroll()
                        .track_scroll(&self.list)
                        .flex()
                        .flex_col()
                        .gap(scaled(5.))
                        .children(drawn),
                )
            })
            .children(no.map(|no| div().flex_none().child(no)))
            // Said also where the keys stay in what somebody writes.
            .child(LiveRegion::new(
                "kyubi.link_question.said",
                "Link from outside",
                said.title.into(),
            ))
            .children(spoken)
            .into_any_element()
    }
}
