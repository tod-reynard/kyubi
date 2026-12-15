// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A thread panel's move to an unread thread that waits for the room's
//! thread list.
//!
//! Properties TH-14 to TH-16 of component 27 of
//! [verification.md](../../../../docs/verification.md).
//! `threads::NextUnread` and `threads::PrevUnread` in a thread panel go to
//! the thread [`super::next_unread`] names over the room's thread list (TH-13).
//! Where the list's first page has not ended the move waits in the panel.
//! The shell keeps one [`UnreadWait`] for each thread panel and steps it
//! (D15, D18):
//!
//! - [`UnreadWait::pressed`] when the user presses one of the two keys in
//!   the panel, with the list as it stands then. A list whose first page
//!   has ended answers at once; otherwise the move waits, and where the
//!   shell holds no list of the room it asks the panel's own account for
//!   one;
//! - [`UnreadWait::looked`] for a panel whose move waits
//!   ([`UnreadWait::waits`]), after every change of the focused panel, of
//!   the thread the panel shows and of the room's thread list, at a moment
//!   when the shell can change the layout, with everything as it stands at
//!   that moment. The answer is carried out at once.
//!
//! So a move is made at most once, only while its panel has focus, shows
//! the thread it was asked from and holds no draft, and only from a list
//! whose first page has ended; and it waits no longer than that page.
//!
//! Nothing here holds a Matrix identifier: a thread is the shell's key, and
//! the thread a move goes to is named by its place in the list as the
//! shell passed it.
use super::{ThreadMark, UnreadMove, next_unread};
#[cfg(verus_only)]
use super::{spec_nearest_unread, spec_unread_target};
use vstd::prelude::*;

verus! {

/// TH-14. Whether a room's thread list answers a move at once: the shell
/// holds it, and its first page has ended.
pub closed spec fn spec_list_answers(list: ThreadListFacts) -> bool {
    list.held && list.first_page_ended
}

/// TH-14. Whether `press` is what a press of `threads::NextUnread` or
/// `threads::PrevUnread` in a thread panel answers. With no list of the
/// room held, the list is asked for. With one held whose first page has not
/// ended, the move waits. Otherwise the list answers at once, over the
/// threads it holds, whether or not its last page could be loaded: the
/// nearest unread thread in the move's direction (TH-13), or that there is
/// none.
pub closed spec fn spec_unread_press(
    list: ThreadListFacts,
    marks: Seq<ThreadMark>,
    at: Option<usize>,
    step: UnreadMove,
    press: UnreadPress,
) -> bool {
    if !list.held {
        press is Ask
    } else if !list.first_page_ended {
        press is Wait
    } else {
        match press {
            UnreadPress::Show(i) => spec_nearest_unread(marks, at, step, i as int),
            UnreadPress::Nothing => forall|j: int| !spec_unread_target(marks, at, j),
            UnreadPress::Ask | UnreadPress::Wait => false,
        }
    }
}

/// TH-14. The move that waits in the panel after a press: the one pressed,
/// from the thread the panel shows, where the list does not answer at
/// once, whatever waited before; and none where it does.
pub closed spec fn spec_pressed_wait(
    list: ThreadListFacts,
    thread: u64,
    step: UnreadMove,
) -> Option<WaitingMove> {
    if spec_list_answers(list) {
        None
    } else {
        Some(WaitingMove { thread, step })
    }
}

/// TH-15. Whether `look` is what a look at a panel's waiting move finds.
/// With no move waiting, nothing. Otherwise, in this order: the move is
/// dropped when the panel has lost focus or shows another thread than the
/// one it was asked from; when the shell holds no list of the room; and
/// when the list's last page could not be loaded. It goes on waiting while
/// the list's first page has not ended. Once it has, the move is dropped
/// when the panel's composer holds a draft, and otherwise the list answers:
/// the nearest unread thread in the move's direction (TH-13) is shown, or
/// the move is dropped because there is none.
pub closed spec fn spec_unread_look(
    waiting: Option<WaitingMove>,
    focused: bool,
    thread: u64,
    list: ThreadListFacts,
    draft: bool,
    marks: Seq<ThreadMark>,
    at: Option<usize>,
    look: UnreadLook,
) -> bool {
    match waiting {
        None => look is Idle,
        Some(asked) => {
            if !focused || thread != asked.thread {
                look == UnreadLook::Dropped(UnreadDrop::Left)
            } else if !list.held {
                look == UnreadLook::Dropped(UnreadDrop::NoList)
            } else if list.failed {
                look == UnreadLook::Dropped(UnreadDrop::Failed)
            } else if !list.first_page_ended {
                look is Waits
            } else if draft {
                look == UnreadLook::Dropped(UnreadDrop::Draft)
            } else {
                match look {
                    UnreadLook::Show(i) => spec_nearest_unread(marks, at, asked.step, i as int),
                    UnreadLook::Dropped(reason) => reason is NoneUnread && forall|j: int|
                        !spec_unread_target(marks, at, j),
                    UnreadLook::Idle | UnreadLook::Waits => false,
                }
            }
        },
    }
}

/// TH-15, TH-16. The move that waits in the panel after a look: the one
/// that waited, where the look says it still waits, and none after any
/// other answer.
pub closed spec fn spec_looked_wait(waiting: Option<WaitingMove>, look: UnreadLook) -> Option<
    WaitingMove,
> {
    if look is Waits {
        waiting
    } else {
        None
    }
}

/// How a room's thread list stands, as the shell holds it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct ThreadListFacts {
    /// Whether the shell holds a list of the room: one it asked the
    /// account's actor for, loaded or not.
    pub held: bool,
    /// Whether the first page of the list the shell holds has ended,
    /// loaded or not. A list asked for again starts with this unset.
    pub first_page_ended: bool,
    /// Whether the page the list loaded last could not be loaded.
    pub failed: bool,
}

/// A move to an unread thread that waits in a thread panel.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct WaitingMove {
    /// The thread the panel showed when the move was pressed, as the
    /// shell's key.
    pub thread: u64,
    /// The move's direction.
    pub step: UnreadMove,
}

/// What a thread panel does on `threads::NextUnread` or
/// `threads::PrevUnread` (TH-14).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnreadPress {
    /// The panel shows, in its own place, the thread at this place of the
    /// list. A draft in the panel's composer goes with the panel.
    Show(usize),
    /// No other listed thread holds anything unread: the shell says so.
    Nothing,
    /// The shell holds no list of the room: it asks the panel's own
    /// account for one, says so, and the move waits.
    Ask,
    /// The list's first page has not ended: the shell says that the list
    /// is still loading, and the move waits.
    Wait,
}

/// Why a waiting move is dropped (TH-15).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnreadDrop {
    /// The panel lost focus, or shows another thread than the one the move
    /// was asked from: the user has moved on. The shell says nothing.
    Left,
    /// The shell holds no list of the room, so no page of it can end. The
    /// shell says nothing.
    NoList,
    /// The list could not be loaded: the shell says so.
    Failed,
    /// The panel's composer holds a draft, which the move would drop with
    /// the panel: the shell says that the panel stayed.
    Draft,
    /// The page ended and no other listed thread holds anything unread:
    /// the shell says so.
    NoneUnread,
}

/// What a look at a panel's waiting move finds (TH-15).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UnreadLook {
    /// No move waits in the panel: there is nothing to do.
    Idle,
    /// The move goes on waiting for the list's first page.
    Waits,
    /// The move is made: the panel shows, in its own place, the thread at
    /// this place of the list.
    Show(usize),
    /// The move is dropped, and the panel stays as it is.
    Dropped(UnreadDrop),
}

/// What a thread panel remembers of a move to an unread thread that waits
/// for the room's thread list (TH-14 to TH-16). Its field is private: a
/// panel starts from [`UnreadWait::none`], and the move that waits changes
/// only by the two steps.
pub struct UnreadWait {
    /// The move that waits, when one does.
    waiting: Option<WaitingMove>,
}

impl View for UnreadWait {
    type V = Option<WaitingMove>;

    closed spec fn view(&self) -> Option<WaitingMove> {
        self.waiting
    }
}

impl UnreadWait {
    /// A panel in which no move waits.
    pub fn none() -> (wait: UnreadWait)
        ensures
            wait@ is None,
    {
        UnreadWait { waiting: None }
    }

    /// Whether a move waits in the panel. The shell steps
    /// [`UnreadWait::looked`] only for a panel where one does.
    pub fn waits(&self) -> (waits: bool)
        ensures
            waits == self@ is Some,
    {
        self.waiting.is_some()
    }

    /// Decides what a press of `threads::NextUnread` or
    /// `threads::PrevUnread` does in a thread panel that shows `thread`.
    /// `step` is the key's direction, `list` the room's thread list as the
    /// shell holds it, `marks` the marks of the threads that list holds, in
    /// its order (each from [`super::thread_badge`]), and `at` the place of
    /// `thread` in it, when the list holds it.
    ///
    /// The shell asks on the press, in the focused panel, and carries the
    /// answer out at once: for [`UnreadPress::Ask`] it asks the panel's own
    /// account, and no other (D11), for the room's list, and holds that
    /// list from then on, its first page not ended.
    ///
    /// - TH-14: a list the shell holds whose first page has ended answers
    ///   at once, over the threads it holds: the nearest unread thread in
    ///   the key's direction (TH-13) is shown, or there is none. With no
    ///   list held the answer is to ask for one, and with one whose first
    ///   page has not ended it is to wait; in both the move pressed waits
    ///   in the panel, in place of any that waited. A press answered at
    ///   once leaves no move waiting, so an earlier one is not made later
    ///   as well. The answer does not read what waited before.
    /// - TH-17: the function has no precondition and never panics.
    pub fn pressed(
        &mut self,
        thread: u64,
        step: UnreadMove,
        list: ThreadListFacts,
        marks: &[ThreadMark],
        at: Option<usize>,
    ) -> (press: UnreadPress)
        ensures
    // The rule, by its specification functions.

            spec_unread_press(list, marks@, at, step, press),
            final(self)@ == spec_pressed_wait(list, thread, step),
            // TH-14 again, in literal terms. The list is asked for exactly
            // when none is held, and the move waits without asking exactly
            // while a held list's first page has not ended.
            press is Ask <==> !list.held,
            press is Wait <==> list.held && !list.first_page_ended,
            // The thread shown is a listed thread with something unread
            // that counts, other than the panel's own.
            press matches UnreadPress::Show(i) ==> i < marks@.len() && (marks@[i as int] is Unread
                || marks@[i as int] is Mention) && at != Some(i),
            // A press that waits leaves its own move waiting; a press
            // answered at once leaves none.
            press is Ask || press is Wait ==> final(self)@ == Some(WaitingMove { thread, step }),
            press is Show || press is Nothing ==> final(self)@ is None,
    {
        if !list.held {
            // No list is held: ask for one, and the move waits.
            self.waiting = Some(WaitingMove { thread, step });
            UnreadPress::Ask
        } else if !list.first_page_ended {
            // The first page has not ended: the move waits.
            self.waiting = Some(WaitingMove { thread, step });
            UnreadPress::Wait
        } else {
            // The list answers at once, over the threads it holds.
            self.waiting = None;
            match next_unread(marks, at, step) {
                Some(i) => UnreadPress::Show(i),
                None => UnreadPress::Nothing,
            }
        }
    }

    /// Decides what becomes of the move that waits in a thread panel.
    /// `focused` says whether the panel is the focused one, `thread` is the
    /// thread it shows, `list` the room's thread list as the shell holds
    /// it, `draft` whether the panel's composer holds a draft, `marks` the
    /// marks of the threads the list holds, in its order, and `at` the
    /// place of `thread` in it, when the list holds it.
    ///
    /// The shell asks for each panel where [`UnreadWait::waits`] says a
    /// move waits, after every change of the focused panel, of the thread
    /// the panel shows and of the room's list (held or not, its first page
    /// ended, a failed page, its threads and their marks), at a moment when
    /// it can change the layout, with everything as it stands at that
    /// moment, and carries the answer out before anything changes: for
    /// [`UnreadLook::Show`] it shows the thread at that place of the list
    /// it passed. It keeps no answer for later. A look for a panel where no
    /// move waits changes nothing.
    ///
    /// - TH-15: the move is made only while the panel has focus, shows the
    ///   thread the move was asked from and holds no draft, and only from a
    ///   list the shell holds whose first page has ended and whose last
    ///   page did not fail; it goes to the nearest unread thread in its
    ///   direction (TH-13). It is dropped when the panel lost focus or
    ///   shows another thread, when no list is held, when the list failed
    ///   to load, when the page has ended and the composer holds a draft,
    ///   and when the page has ended and no other listed thread is unread,
    ///   in this order where more than one holds. Otherwise it goes on
    ///   waiting: the panel has focus and shows the thread, and the list is
    ///   held, has not failed and has not ended its first page.
    /// - TH-16: after any answer but [`UnreadLook::Waits`] no move waits,
    ///   so a move is made or dropped once; and a move still waits only
    ///   while the first page has not ended.
    /// - TH-17: the function has no precondition and never panics.
    pub fn looked(
        &mut self,
        focused: bool,
        thread: u64,
        list: ThreadListFacts,
        draft: bool,
        marks: &[ThreadMark],
        at: Option<usize>,
    ) -> (look: UnreadLook)
        ensures
    // The rule, by its specification functions.

            spec_unread_look(old(self)@, focused, thread, list, draft, marks@, at, look),
            final(self)@ == spec_looked_wait(old(self)@, look),
            // TH-15 again, in literal terms. A move is made only while its
            // panel has focus, shows the thread it was asked from and holds
            // no draft, and only from a held list whose first page has
            // ended and did not fail.
            look is Show ==> focused && !draft && list.held && list.first_page_ended
                && !list.failed,
            look is Show ==> (old(self)@ matches Some(asked) && asked.thread == thread),
            // The thread shown is a listed thread with something unread
            // that counts, other than the panel's own.
            look matches UnreadLook::Show(i) ==> i < marks@.len() && (marks@[i as int] is Unread
                || marks@[i as int] is Mention) && at != Some(i),
            // A panel that lost focus or shows another thread drops its
            // move, whatever the list says; and so does one whose list is
            // not held or failed.
            old(self)@ matches Some(asked) ==> (!focused || thread != asked.thread ==> look
                == UnreadLook::Dropped(UnreadDrop::Left)),
            look == UnreadLook::Dropped(UnreadDrop::Failed) ==> list.held && list.failed && focused,
            look == UnreadLook::Dropped(UnreadDrop::Draft) ==> draft && list.first_page_ended
                && focused,
            look == UnreadLook::Dropped(UnreadDrop::NoneUnread) ==> !draft && list.first_page_ended
                && focused,
            // No move waiting: nothing found, and nothing changed.
            look is Idle <==> old(self)@ is None,
            // TH-16 again. It waits no longer than the first page, and
            // while it waits it is the move that waited.
            look is Waits ==> list.held && !list.first_page_ended && !list.failed && focused,
            look is Waits ==> final(self)@ == old(self)@ && final(self)@ is Some,
            !(look is Waits) ==> final(self)@ is None,
            list.first_page_ended ==> final(self)@ is None,
    {
        match self.waiting {
            // No move waits: nothing to do, and nothing changes.
            None => UnreadLook::Idle,
            Some(asked) => {
                let look = if !focused || thread != asked.thread {
                    UnreadLook::Dropped(UnreadDrop::Left)
                } else if !list.held {
                    UnreadLook::Dropped(UnreadDrop::NoList)
                } else if list.failed {
                    UnreadLook::Dropped(UnreadDrop::Failed)
                } else if !list.first_page_ended {
                    UnreadLook::Waits
                } else if draft {
                    UnreadLook::Dropped(UnreadDrop::Draft)
                } else {
                    match next_unread(marks, at, asked.step) {
                        Some(i) => UnreadLook::Show(i),
                        None => UnreadLook::Dropped(UnreadDrop::NoneUnread),
                    }
                };
                // After any answer but `Waits` the move is made or
                // dropped: none waits any more.
                if !matches!(look, UnreadLook::Waits) {
                    self.waiting = None;
                }
                look
            },
        }
    }
}

/// TH-14, in values. The list of the cases holds three threads: the first
/// with an unread mention, the second the panel's own, read, and the third
/// unread.
pub proof fn lemma_th14_cases()
    ensures
        ({
            let marks = seq![ThreadMark::Mention, ThreadMark::None, ThreadMark::Unread];
            let none = ThreadListFacts { held: false, first_page_ended: false, failed: false };
            let loading = ThreadListFacts { held: true, first_page_ended: false, failed: false };
            let loaded = ThreadListFacts { held: true, first_page_ended: true, failed: false };
            let failed = ThreadListFacts { held: true, first_page_ended: true, failed: true };
            let own = Some(1usize);
            // No list: it is asked for, whatever else is said of it, and
            // the move waits.
            &&& spec_unread_press(none, marks, own, UnreadMove::Next, UnreadPress::Ask)
            &&& !spec_unread_press(none, marks, own, UnreadMove::Next, UnreadPress::Show(2))
            &&& !spec_unread_press(none, marks, own, UnreadMove::Next, UnreadPress::Wait)
            &&& spec_unread_press(
                ThreadListFacts { held: false, first_page_ended: true, failed: true },
                marks,
                own,
                UnreadMove::Next,
                UnreadPress::Ask,
            )
            &&& spec_pressed_wait(none, 7, UnreadMove::Prev) == Some(
                WaitingMove { thread: 7, step: UnreadMove::Prev },
            )
            // A list whose first page has not ended: the move waits, and
            // nothing is asked for, though the list holds threads already.
            &&& spec_unread_press(loading, marks, own, UnreadMove::Next, UnreadPress::Wait)
            &&& !spec_unread_press(loading, marks, own, UnreadMove::Next, UnreadPress::Ask)
            &&& !spec_unread_press(loading, marks, own, UnreadMove::Next, UnreadPress::Show(2))
            &&& spec_pressed_wait(loading, 7, UnreadMove::Next) == Some(
                WaitingMove { thread: 7, step: UnreadMove::Next },
            )
            // A loaded list answers at once, and no move waits.
            &&& spec_unread_press(loaded, marks, own, UnreadMove::Next, UnreadPress::Show(2))
            &&& spec_unread_press(loaded, marks, own, UnreadMove::Prev, UnreadPress::Show(0))
            &&& !spec_unread_press(loaded, marks, own, UnreadMove::Next, UnreadPress::Show(0))
            &&& !spec_unread_press(loaded, marks, own, UnreadMove::Next, UnreadPress::Show(1))
            &&& !spec_unread_press(loaded, marks, own, UnreadMove::Next, UnreadPress::Nothing)
            &&& !spec_unread_press(loaded, marks, own, UnreadMove::Next, UnreadPress::Wait)
            &&& spec_pressed_wait(
                loaded,
                7,
                UnreadMove::Next,
            ) is None
            // With no other thread unread it says so.
            &&& spec_unread_press(
                loaded,
                seq![ThreadMark::Quiet, ThreadMark::Unread],
                own,
                UnreadMove::Next,
                UnreadPress::Nothing,
            )
            &&& spec_unread_press(
                loaded,
                Seq::<ThreadMark>::empty(),
                None,
                UnreadMove::Next,
                UnreadPress::Nothing,
            )
            // A list whose last page failed answers from what it holds.
            &&& spec_unread_press(failed, marks, own, UnreadMove::Next, UnreadPress::Show(2))
            &&& spec_pressed_wait(failed, 7, UnreadMove::Next) is None
        }),
{
    lemma_case_targets();
    lemma_case_nearest();
}

/// The threads an unread move from thread 1 may go to in the lists of the
/// cases: the first and the third of the list with a mention, a read thread
/// and an unread one, and none in the lists with nothing unread that counts
/// besides thread 1, or with no thread.
proof fn lemma_case_targets()
    ensures
        forall|j: int|
            spec_unread_target(
                seq![ThreadMark::Mention, ThreadMark::None, ThreadMark::Unread],
                Some(1usize),
                j,
            ) <==> j == 0 || j == 2,
        forall|j: int|
            !spec_unread_target(seq![ThreadMark::Quiet, ThreadMark::None], Some(1usize), j),
        forall|j: int|
            !spec_unread_target(seq![ThreadMark::Quiet, ThreadMark::Unread], Some(1usize), j),
        forall|j: int| !spec_unread_target(Seq::<ThreadMark>::empty(), None, j),
{
    let marks = seq![ThreadMark::Mention, ThreadMark::None, ThreadMark::Unread];
    let quiet = seq![ThreadMark::Quiet, ThreadMark::None];
    let last = seq![ThreadMark::Quiet, ThreadMark::Unread];
    assert(marks[0] == ThreadMark::Mention && marks[1] == ThreadMark::None && marks[2]
        == ThreadMark::Unread);
    assert(quiet[0] == ThreadMark::Quiet && quiet[1] == ThreadMark::None);
    assert(last[0] == ThreadMark::Quiet && last[1] == ThreadMark::Unread);
}

/// The nearest unread thread from thread 1 of the list with a mention, a
/// read thread and an unread one: the third downwards, the first upwards.
proof fn lemma_case_nearest()
    ensures
        ({
            let marks = seq![ThreadMark::Mention, ThreadMark::None, ThreadMark::Unread];
            &&& spec_nearest_unread(marks, Some(1usize), UnreadMove::Next, 2)
            &&& spec_nearest_unread(marks, Some(1usize), UnreadMove::Prev, 0)
            &&& !spec_nearest_unread(marks, Some(1usize), UnreadMove::Next, 0)
            &&& !spec_nearest_unread(marks, Some(1usize), UnreadMove::Next, 1)
            &&& spec_unread_target(marks, Some(1usize), 2)
        }),
{
    lemma_case_targets();
    let marks = seq![ThreadMark::Mention, ThreadMark::None, ThreadMark::Unread];
    assert(spec_unread_target(marks, Some(1usize), 0));
    assert(spec_unread_target(marks, Some(1usize), 2));
}

/// TH-15, in values. The list of the cases holds three threads: the first
/// with an unread mention, the second the panel's own, read, and the third
/// unread. The move that waits was asked from thread 7, downwards.
pub proof fn lemma_th15_cases()
    ensures
        ({
            let marks = seq![ThreadMark::Mention, ThreadMark::None, ThreadMark::Unread];
            let quiet = seq![ThreadMark::Quiet, ThreadMark::None];
            let none = ThreadListFacts { held: false, first_page_ended: false, failed: false };
            let loading = ThreadListFacts { held: true, first_page_ended: false, failed: false };
            let loaded = ThreadListFacts { held: true, first_page_ended: true, failed: false };
            let failing = ThreadListFacts { held: true, first_page_ended: false, failed: true };
            let failed = ThreadListFacts { held: true, first_page_ended: true, failed: true };
            let own = Some(1usize);
            let waiting = Some(WaitingMove { thread: 7, step: UnreadMove::Next });
            let left = UnreadLook::Dropped(UnreadDrop::Left);
            // No move waits: nothing, whatever the list holds.
            &&& spec_unread_look(None, true, 7, loaded, false, marks, own, UnreadLook::Idle)
            &&& !spec_unread_look(None, true, 7, loaded, false, marks, own, UnreadLook::Show(2))
            &&& !spec_unread_look(
                waiting,
                true,
                7,
                loaded,
                false,
                marks,
                own,
                UnreadLook::Idle,
            )
            // The first page has not ended: the move waits, with a draft
            // too.
            &&& spec_unread_look(waiting, true, 7, loading, false, marks, own, UnreadLook::Waits)
            &&& spec_unread_look(waiting, true, 7, loading, true, marks, own, UnreadLook::Waits)
            &&& !spec_unread_look(
                waiting,
                true,
                7,
                loading,
                false,
                marks,
                own,
                UnreadLook::Show(2),
            )
            // The page ended: the move is made, to the nearest unread
            // thread in its direction.
            &&& spec_unread_look(waiting, true, 7, loaded, false, marks, own, UnreadLook::Show(2))
            &&& !spec_unread_look(waiting, true, 7, loaded, false, marks, own, UnreadLook::Show(0))
            &&& !spec_unread_look(waiting, true, 7, loaded, false, marks, own, UnreadLook::Waits)
            &&& spec_unread_look(
                Some(WaitingMove { thread: 7, step: UnreadMove::Prev }),
                true,
                7,
                loaded,
                false,
                marks,
                own,
                UnreadLook::Show(0),
            )
            // The page ended with no other unread thread.
            &&& spec_unread_look(
                waiting,
                true,
                7,
                loaded,
                false,
                quiet,
                own,
                UnreadLook::Dropped(UnreadDrop::NoneUnread),
            )
            // A draft keeps the panel, also where no thread is unread.
            &&& spec_unread_look(
                waiting,
                true,
                7,
                loaded,
                true,
                marks,
                own,
                UnreadLook::Dropped(UnreadDrop::Draft),
            )
            &&& spec_unread_look(
                waiting,
                true,
                7,
                loaded,
                true,
                quiet,
                own,
                UnreadLook::Dropped(UnreadDrop::Draft),
            )
            &&& !spec_unread_look(
                waiting,
                true,
                7,
                loaded,
                true,
                marks,
                own,
                UnreadLook::Show(2),
            )
            // The list failed, before its page ended or after.
            &&& spec_unread_look(
                waiting,
                true,
                7,
                failing,
                false,
                marks,
                own,
                UnreadLook::Dropped(UnreadDrop::Failed),
            )
            &&& spec_unread_look(
                waiting,
                true,
                7,
                failed,
                true,
                marks,
                own,
                UnreadLook::Dropped(UnreadDrop::Failed),
            )
            &&& !spec_unread_look(
                waiting,
                true,
                7,
                failed,
                false,
                marks,
                own,
                UnreadLook::Show(2),
            )
            // No list is held.
            &&& spec_unread_look(
                waiting,
                true,
                7,
                none,
                false,
                marks,
                own,
                UnreadLook::Dropped(UnreadDrop::NoList),
            )
            // The panel lost focus, or shows another thread: dropped
            // without a word, whatever the list says.
            &&& spec_unread_look(waiting, false, 7, loaded, false, marks, own, left)
            &&& spec_unread_look(waiting, true, 8, loaded, false, marks, own, left)
            &&& spec_unread_look(waiting, false, 7, loading, false, marks, own, left)
            &&& spec_unread_look(waiting, false, 7, failed, true, marks, own, left)
            &&& spec_unread_look(waiting, false, 7, none, false, marks, own, left)
            &&& !spec_unread_look(waiting, false, 7, loaded, false, marks, own, UnreadLook::Show(2))
            &&& !spec_unread_look(
                waiting,
                true,
                8,
                loading,
                false,
                marks,
                own,
                UnreadLook::Waits,
            )
            // What waits afterwards: the same move after `Waits`, and none
            // after any other answer.
            &&& spec_looked_wait(waiting, UnreadLook::Waits) == waiting
            &&& spec_looked_wait(waiting, UnreadLook::Show(2)) is None
            &&& spec_looked_wait(waiting, left) is None
            &&& spec_looked_wait(waiting, UnreadLook::Dropped(UnreadDrop::Draft)) is None
            &&& spec_looked_wait(None, UnreadLook::Idle) is None
        }),
{
    lemma_case_targets();
    lemma_case_nearest();
}

/// TH-14 and TH-15. The rule gives one answer: two answers it allows for
/// the same press, or for the same look, are the same answer.
pub proof fn lemma_th15_one_answer(
    waiting: Option<WaitingMove>,
    focused: bool,
    thread: u64,
    list: ThreadListFacts,
    draft: bool,
    marks: Seq<ThreadMark>,
    at: Option<usize>,
    step: UnreadMove,
    press: UnreadPress,
    other_press: UnreadPress,
    look: UnreadLook,
    other_look: UnreadLook,
)
    ensures
        spec_unread_press(list, marks, at, step, press) && spec_unread_press(
            list,
            marks,
            at,
            step,
            other_press,
        ) ==> press == other_press,
        spec_unread_look(waiting, focused, thread, list, draft, marks, at, look)
            && spec_unread_look(waiting, focused, thread, list, draft, marks, at, other_look)
            ==> look == other_look,
{
}

/// TH-16. A move is made at most once. After a look that answers anything
/// but `Waits`, a second look, of whatever panel, list and draft, finds no
/// move; and after a press that was answered at once a look finds none
/// either. So one press shows at most one thread.
pub proof fn lemma_th16_a_move_is_made_at_most_once(
    waiting: Option<WaitingMove>,
    focused: bool,
    thread: u64,
    list: ThreadListFacts,
    draft: bool,
    marks: Seq<ThreadMark>,
    at: Option<usize>,
    look: UnreadLook,
    later_focused: bool,
    later_thread: u64,
    later_list: ThreadListFacts,
    later_draft: bool,
    later_marks: Seq<ThreadMark>,
    later_at: Option<usize>,
    later_look: UnreadLook,
    step: UnreadMove,
)
    ensures
        spec_unread_look(waiting, focused, thread, list, draft, marks, at, look) && !(look is Waits)
            && spec_unread_look(
            spec_looked_wait(waiting, look),
            later_focused,
            later_thread,
            later_list,
            later_draft,
            later_marks,
            later_at,
            later_look,
        ) ==> later_look is Idle,
        spec_list_answers(list) && spec_unread_look(
            spec_pressed_wait(list, thread, step),
            later_focused,
            later_thread,
            later_list,
            later_draft,
            later_marks,
            later_at,
            later_look,
        ) ==> later_look is Idle,
{
}

/// TH-16. A move waits no longer than the first page. A move that still
/// waits after a look waited before it, in a focused panel that shows the
/// thread it was asked from, for a held list that has not failed and whose
/// first page has not ended; so once the page has ended, or the list is
/// gone, the next look leaves no move waiting, whatever else holds. And a
/// press leaves a move waiting exactly where the list does not answer at
/// once.
pub proof fn lemma_th16_a_move_waits_no_longer_than_the_first_page(
    waiting: Option<WaitingMove>,
    focused: bool,
    thread: u64,
    list: ThreadListFacts,
    draft: bool,
    marks: Seq<ThreadMark>,
    at: Option<usize>,
    look: UnreadLook,
    step: UnreadMove,
)
    ensures
        spec_unread_look(waiting, focused, thread, list, draft, marks, at, look)
            && spec_looked_wait(waiting, look) is Some ==> {
            &&& waiting matches Some(asked) && asked.thread == thread
            &&& spec_looked_wait(waiting, look) == waiting
            &&& focused
            &&& list.held
            &&& !list.failed
            &&& !list.first_page_ended
        },
        spec_unread_look(waiting, focused, thread, list, draft, marks, at, look) && (
        list.first_page_ended || !list.held) ==> spec_looked_wait(waiting, look) is None,
        spec_pressed_wait(list, thread, step) is Some <==> !list.held || !list.first_page_ended,
        spec_list_answers(list) <==> list.held && list.first_page_ended,
{
}

} // verus!
