// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When a thread panel asks for the older messages of its thread
//! ([ui-and-keyboard.md, Back-pagination](../../../../docs/ui-and-keyboard.md#back-pagination)).
//!
//! A thread opens with its newest messages. The rest is asked for a page at
//! a time as a room's timeline does it (`timeline_list.rs`): the core's
//! `PageWatch` decides (TL-11 to TL-13, TL-19), from the rows the panel's
//! list drew in its latest layout and from the selected row, and one watch
//! serves every panel that shows the thread. A key press or a click asks at
//! once; a layout and an answer take their account's turn in the
//! workspace's one queue (`page_turns.rs`; D11, D332).

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use gpui::{AnyElement, App, Context};
use kyubi_core::timeline_list::{PageOutcome, PageSeen, PageWatch, selection_place};
use kyubi_matrix::account::actor::{Command, PageAnswer, page_reply};
use kyubi_matrix::account::rows::RoomKey;
use kyubi_matrix::account::threads::{ThreadCommand, ThreadKey};

use super::Workspace;
use super::threads::ThreadsUi;
use super::timeline_list::{Ask, OnScreen, screen_of};

impl ThreadsUi {
    /// Row `place`'s element of thread panel `panel`'s list, with the canvas
    /// that records where the list draws it.
    pub(super) fn drawn_row(&self, panel: u64, place: usize, row: AnyElement) -> AnyElement {
        match self.shown.get(&panel) {
            Some(shown) => shown.record.row(place, shown.revision, row),
            None => row,
        }
    }

    /// A gate or a setting may have changed what the rows of `account`'s
    /// threads show: they are measured again, and the layout that follows
    /// steps their watches.
    pub(super) fn rows_shown_changed(&mut self, account: usize) {
        for shown in self.shown.values_mut().filter(|s| s.thread.0 == account) {
            shown.revision = shown.revision.wrapping_add(1);
            shown.list.remeasure();
        }
    }
}

impl Workspace {
    /// After a frame: each thread panel whose list was laid out with its
    /// rows as they are and drew other rows on screen, or other rows, than
    /// its previous step saw, steps its thread's watch. Gives the requests
    /// the steps asked for, unsent.
    pub(super) fn threads_laid_out(&mut self, cx: &App) -> Vec<Ask> {
        let due: Vec<u64> = self
            .threads
            .shown
            .iter()
            .filter(|(_, shown)| {
                matches!(
                    shown.record.on_screen(&shown.list, shown.revision),
                    OnScreen::Drawn(screen) if shown.stepped != Some((shown.revision, screen))
                )
            })
            .map(|(panel, _)| *panel)
            .collect();
        due.into_iter()
            .filter_map(|panel| self.step_thread_paging(panel, cx))
            .collect()
    }

    /// Steps the watch of the thread that thread panel `panel` shows, after
    /// a press moved the panel's selection, and sends at once what it asks
    /// for.
    pub(super) fn page_at_press(&mut self, panel: u64, cx: &mut Context<'_, Self>) {
        if let Some(ask) = self.step_thread_paging(panel, cx) {
            self.ask_at_press(ask, cx);
        }
    }

    /// Steps the watch of the thread that thread panel `panel` shows with
    /// the thread's rows, the first row on screen as the list's latest
    /// layout of those rows drew it, and the selected row's place (TL-11).
    /// Notes what the step saw, and gives the request it asked for, unsent.
    fn step_thread_paging(&mut self, panel: u64, cx: &App) -> Option<Ask> {
        let (account, room, thread) = self.threads.shown.get(&panel)?.thread;
        let rows = self.thread_list_rows(account, room, thread, cx);
        let selected = selection_place(&rows, self.threads.selected_row(panel).map(|k| k.0));
        let shown = self.threads.shown.get_mut(&panel)?;
        let screen = screen_of(shown.record.on_screen(&shown.list, shown.revision));
        shown.stepped = Some((shown.revision, screen));
        let watch = Rc::clone(
            self.threads
                .watches
                .entry((account, room, thread))
                .or_insert_with(|| Rc::new(RefCell::new(PageWatch::idle()))),
        );
        let seen = PageSeen {
            first_visible: screen.map(|s| s.first),
            selected: selected.map(|s| s.place),
        };
        let ask = watch.borrow_mut().step(&rows, seen);
        ask.then(|| Ask::Thread {
            account,
            room,
            thread,
            watch: Rc::downgrade(&watch),
        })
    }

    /// Sends the one request a thread's watch asked for to the account's
    /// actor, and reports its outcome to that watch, a failure, a dropped
    /// answer and a command the actor could not take included (TL-12).
    /// After a loaded page for which the watch says so, it is stepped for
    /// every panel that shows the thread (TL-19). A watch that is gone, for
    /// a thread no panel shows any more, sends nothing.
    pub(super) fn paginate_thread(
        &mut self,
        of: (usize, RoomKey, ThreadKey),
        watch: Weak<RefCell<PageWatch>>,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(alive) = watch.upgrade() else {
            return;
        };
        let (account, room, thread) = of;
        let (done, answer) = page_reply();
        let page = ThreadCommand::Page { room, thread, done };
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Threads(page)).is_ok());
        if !sent {
            let _again = alive.borrow_mut().answered(PageOutcome::Failed);
            return;
        }
        drop(alive);
        cx.spawn(async move |this, cx| {
            let outcome = match answer.await {
                Ok(PageAnswer::Loaded { reached_start }) => PageOutcome::Loaded { reached_start },
                Ok(PageAnswer::Failed) | Err(_) => PageOutcome::Failed,
            };
            let _updated = this.update(cx, |ws, cx| {
                let again = watch
                    .upgrade()
                    .is_some_and(|w| w.borrow_mut().answered(outcome));
                if again {
                    let panels: Vec<u64> = ws
                        .threads
                        .shown
                        .iter()
                        .filter(|(_, shown)| shown.thread == of)
                        .map(|(panel, _)| *panel)
                        .collect();
                    let asks = panels
                        .into_iter()
                        .filter_map(|panel| ws.step_thread_paging(panel, cx))
                        .collect();
                    ws.ask_in_turn(asks, cx);
                }
                ws.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}
