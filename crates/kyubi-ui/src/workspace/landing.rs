// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Opening a room at a message
//! ([D435](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The inbox](../../../../docs/ui-and-keyboard.md#the-inbox)):
//! the one path for a message of the inbox, the heading of its room and a
//! desktop notification.
//!
//! The caller opens the room, and [`Workspace::land_on`] finds the message
//! there: in the room's timeline, or in its thread for a reply that the
//! timeline does not hold, each loaded back until it does
//! (`kyubi_matrix::account::links::Reach`), or else in an event panel (D68).
//! One landing is under way at a time. A later one, or the user going
//! elsewhere, calls it off, and the account then loads nothing more for it.
//! While it is under way its room sends no automatic read receipt, and its
//! timeline does not go to the first unread message (`reading.rs`, D520); one
//! that ends without its message lets it.

use std::sync::Arc;
use std::time::Duration;

use gpui::{Context, Task, Window};
use kyubi_core::layout::PanelId;
use kyubi_core::notify::SharedEvent;
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::links::{LinkCommand, LinkedEvent, Reach};
use kyubi_matrix::account::rows::{RoomKey, RowKey};
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};
use tokio::sync::oneshot;

use super::messages_at::MessagesAt;
use super::page_turns::AskedBy;
use super::staged::InPlace as _;
use super::status::StatusLine;
use super::{PanelKind, Workspace};

/// How long a landing waits for the rows of a timeline that holds its
/// message: they come apart from the actor's answer.
const ROWS_WITHIN: Duration = Duration::from_secs(10);

/// A message to go to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Target {
    /// The account's index.
    pub(super) account: usize,
    /// The room.
    pub(super) room: RoomKey,
    /// The message.
    pub(super) event: SharedEvent,
    /// The root of the thread it is a reply in, where the account's client
    /// keeps threads apart.
    pub(super) root: Option<SharedEvent>,
    /// Whether the user knows that it was deleted (D1081): where its room
    /// draws no line for it, the message beside its place is what it goes to.
    pub(super) deleted: bool,
}

/// How a landing leaves the panels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Way {
    /// It goes to the message, and opens what shows it.
    Go,
    /// It goes there, ready to type in.
    Write,
    /// It stays where the user is: the room's preview shows the message, or
    /// the first one of its thread, and nothing else opens.
    Stay,
}

/// The landing under way.
pub(super) struct Landing {
    /// Which one it is: tasks of an earlier one know that they are late.
    number: u64,
    target: Target,
    way: Way,
    /// The panel its message is looked for in.
    panel: PanelId,
    /// The message's row, once the actor has found it.
    row: Option<RowKey>,
    /// What looks for it.
    _task: Task<()>,
}

/// What the window keeps of landings.
#[derive(Default)]
pub(super) struct LandingUi {
    current: Option<Landing>,
    begun: u64,
}

/// Asks where `event` stands in an open timeline, which is loaded back to
/// it.
async fn reach(
    handle: &dyn AccountHandle,
    room: RoomKey,
    thread: Option<ThreadKey>,
    event: SharedEvent,
) -> Option<LinkedEvent> {
    let (done, answer) = oneshot::channel();
    let command = Reach {
        room,
        thread,
        event,
        done,
    };
    handle.command(Command::Reach(command)).ok()?;
    answer.await.ok().flatten()
}

/// Asks where `target` stands in the room's timeline as it is loaded; none
/// where the account is not connected.
fn locate(
    handle: &dyn AccountHandle,
    target: Target,
) -> Option<oneshot::Receiver<Option<LinkedEvent>>> {
    let (done, answer) = oneshot::channel();
    let command = LinkCommand::Locate {
        room: target.room,
        event: target.event,
        done,
    };
    handle.command(Command::Links(command)).ok()?;
    Some(answer)
}

/// Asks for the thread of `root`.
async fn thread_of(
    handle: &dyn AccountHandle,
    room: RoomKey,
    root: SharedEvent,
) -> Option<ThreadKey> {
    let (done, answer) = oneshot::channel();
    let command = ThreadCommand::Find { room, root, done };
    handle.command(Command::Threads(command)).ok()?;
    answer.await.ok().flatten()
}

impl Workspace {
    /// Goes to a message of a room that was just opened.
    pub(super) fn land_on(
        &mut self,
        target: Target,
        way: Way,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.end_landing(cx);
        let Target {
            account,
            room,
            event,
            root,
            deleted: _,
        } = target;
        let shows = PanelKind::Timeline(account, room);
        let focused = self.layout.focused_panel();
        let panel = if self.panel_kind(focused) == shows {
            Some(focused)
        } else {
            let mut panels = self.layout.panels().into_iter();
            panels.find(|panel| self.panel_kind(*panel) == shows)
        };
        // An open the core refused shows no such room.
        let (Some(panel), Some(model)) = (panel, self.accounts.get(account)) else {
            return;
        };
        let handle = Arc::clone(&model.handle);
        let Some(located) = locate(&*handle, target) else {
            self.status = Some(StatusLine::refused("Refused: the account is not connected"));
            self.data_revision += 1;
            cx.notify();
            return;
        };
        self.landing.begun += 1;
        let number = self.landing.begun;
        let task = cx.spawn_in(window, async move |this, cx| {
            let located = located.await.ok().flatten();
            let answer = match (located, root) {
                (Some(LinkedEvent::NotLoaded(far)), Some(root)) if way != Way::Stay => {
                    let thread = thread_of(&*handle, room, root).await;
                    let opened = thread.filter(|thread| {
                        let opened = this.in_place(cx, |this, window, cx| {
                            this.open_landing_thread(number, *thread, window, cx)
                        });
                        opened.unwrap_or(false)
                    });
                    match opened {
                        Some(_) => reach(&*handle, room, opened, event).await,
                        None => Some(LinkedEvent::NotLoaded(far)),
                    }
                }
                // The preview shows the room, and the room the thread's
                // first message.
                (Some(LinkedEvent::NotLoaded(_)), Some(root)) => {
                    reach(&*handle, room, None, root).await
                }
                (Some(LinkedEvent::NotLoaded(_)), None) => reach(&*handle, room, None, event).await,
                (at, _) => at,
            };
            let waits = this.in_place(cx, |this, window, cx| {
                this.landing_found(number, answer, window, cx)
            });
            if waits.unwrap_or(false) {
                cx.background_executor().timer(ROWS_WITHIN).await;
                let _late = this.update(cx, |this, cx| {
                    if this.is_landing(number) {
                        this.end_landing(cx);
                        this.status = Some(StatusLine::failed("That message could not be shown"));
                        this.data_revision += 1;
                        cx.notify();
                    }
                });
            }
        });
        self.hold_receipt(account, room);
        self.seek_message(account, room);
        self.landing.current = Some(Landing {
            number,
            target,
            way,
            panel,
            row: None,
            _task: task,
        });
    }

    /// Whether landing `number` is the one under way, and the user is still
    /// where it left them: at the panel it goes to, or anywhere for one that
    /// stays. One the user has left ends.
    fn still_landing(&mut self, number: u64, cx: &mut Context<'_, Self>) -> bool {
        let Some(landing) = self.landing.current.as_ref() else {
            return false;
        };
        if landing.number != number {
            return false;
        }
        let there = if landing.way == Way::Stay {
            self.layout.panels().contains(&landing.panel)
        } else {
            self.layout.focused_panel() == landing.panel
        };
        // A preview shows another room in the same panel.
        let there = there
            && self.panel_room(landing.panel)
                == Some((landing.target.account, landing.target.room));
        if !there {
            self.end_landing(cx);
        }
        there
    }

    fn is_landing(&self, number: u64) -> bool {
        let current = self.landing.current.as_ref();
        current.is_some_and(|landing| landing.number == number)
    }

    /// The message the user is on the way to.
    #[cfg(test)]
    pub(super) fn landing_at(&self) -> Option<Target> {
        self.landing.current.as_ref().map(|landing| landing.target)
    }

    /// The account's answer comes before the next frame: the message is `row`.
    #[cfg(test)]
    pub(super) fn found_at_once(
        &mut self,
        row: RowKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let found = Some(LinkedEvent::Row(row));
        self.landing_found(self.landing.begun, found, window, cx);
    }

    /// Ends the landing under way, if there is one: its task stops, and with
    /// it what the account loads for it. A timeline that did not get to the
    /// message goes on as if it had been opened for none (D520).
    pub(super) fn end_landing(&mut self, cx: &mut Context<'_, Self>) {
        if let Some(landing) = self.landing.current.take() {
            let Target { account, room, .. } = landing.target;
            self.release_receipt(account, room);
            self.message_lost(account, room, cx);
        }
    }

    /// Opens the thread that holds landing `number`'s message. Says whether
    /// it did.
    fn open_landing_thread(
        &mut self,
        number: u64,
        thread: ThreadKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !self.still_landing(number, cx) {
            return false;
        }
        let Some((target, way, panel)) = self
            .landing
            .current
            .as_ref()
            .map(|landing| (landing.target, landing.way, landing.panel))
        else {
            return false;
        };
        let Target { account, room, .. } = target;
        self.open_thread(panel, account, room, thread, window, cx);
        let focused = self.layout.focused_panel();
        if self.panel_kind(focused) != PanelKind::Thread(account, room, thread) {
            return false;
        }
        if let Some(landing) = &mut self.landing.current {
            landing.panel = focused;
        }
        // The room's own timeline does not hold the message.
        self.message_lost(account, room, cx);
        if way == Way::Write {
            self.focus_composer(window, cx);
        }
        true
    }

    /// Takes in where landing `number`'s message is. Says whether its rows
    /// are still waited for.
    fn landing_found(
        &mut self,
        number: u64,
        found: Option<LinkedEvent>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        if !self.still_landing(number, cx) {
            cx.notify();
            return false;
        }
        match found {
            Some(LinkedEvent::Row(row)) => {
                if let Some(landing) = &mut self.landing.current {
                    landing.row = Some(row);
                }
                self.settle_landing(cx);
                return self.is_landing(number);
            }
            Some(LinkedEvent::NotLoaded(key)) => {
                let landing = self.landing.current.as_ref();
                let place = landing.map(|landing| (landing.target, landing.way, landing.panel));
                self.end_landing(cx);
                match place {
                    Some((_, Way::Stay, _)) | None => {
                        self.status =
                            Some("That message is too far back to show in the preview".into());
                    }
                    Some((Target { account, room, .. }, _, panel)) => {
                        let target = FocusTarget::Link(key);
                        self.open_focused(panel, account, room, target, window, cx);
                    }
                }
            }
            None => {
                self.end_landing(cx);
                self.status = Some(StatusLine::failed("That message could not be found"));
            }
        }
        self.data_revision += 1;
        cx.notify();
        false
    }

    /// Selects the message of the landing under way, if its panel is laid out
    /// and the rows are here; and ends a landing that the user has left. Asked
    /// again whenever rows come and before the receipts of every frame.
    pub(super) fn settle_landing(&mut self, cx: &mut Context<'_, Self>) {
        let Some(landing) = &self.landing.current else {
            return;
        };
        let (number, panel, target) = (landing.number, landing.panel, landing.target);
        let row = landing.row;
        if !self.still_landing(number, cx) {
            cx.notify();
            return;
        }
        let Some(row) = row else {
            return;
        };
        let Target { account, room, .. } = target;
        // A panel's first layout makes its list, which starts at its end:
        // before it there is nothing to scroll to the message.
        let (here, landed) = match self.panel_kind(panel) {
            PanelKind::Timeline(..) => {
                let rows = self.accounts.get(account).map(|m| &m.timelines);
                let rows = rows.and_then(|timelines| timelines.get(&room));
                let here = rows.is_some_and(|rows| rows.iter().any(|held| held.key == row))
                    && self.lists.list(panel.raw()).is_some();
                let landed = here
                    && (self.select_key(panel, row, AskedBy::Later, cx)
                        || target.deleted && self.select_beside(panel, row, AskedBy::Later, cx));
                if landed {
                    self.readers.point_out(panel.raw(), true);
                }
                (here, landed)
            }
            PanelKind::Thread(_, _, thread) => {
                let rows = self.threads.rows(account, room, thread);
                let here = rows.is_some_and(|rows| rows.iter().any(|held| held.key == row))
                    && self.threads.list_of(panel.raw()).is_some();
                if here {
                    let at = MessagesAt {
                        panel,
                        account,
                        room,
                        thread: Some(thread),
                    };
                    self.select_in_thread(at, thread, row, cx);
                }
                (here, here)
            }
            _ => (false, false),
        };
        // A row that is here and cannot be selected, as of a message deleted
        // since, is not waited for.
        if here {
            self.end_landing(cx);
        }
        if here && !landed {
            self.status = Some(StatusLine::failed("That message could not be shown"));
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// Ends a landing in a room of an account that was removed.
    pub(super) fn forget_landing_of(&mut self, account: usize, cx: &mut Context<'_, Self>) {
        let current = self.landing.current.as_ref();
        if current.is_some_and(|landing| landing.target.account == account) {
            self.end_landing(cx);
        }
    }
}
