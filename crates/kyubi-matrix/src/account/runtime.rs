// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tokio runtime of one account
//! ([D233](../../../../docs/architecture.md#decision-records)).
//!
//! matrix-sdk starts tasks of its own that nothing outside it can end: a
//! room's sending task holds the client until its request has an answer
//! (0.20.1, `send_queue/mod.rs`), which for an upload may take many
//! minutes. An account that "Require Tor" refuses has to end them all at
//! once (D322). So everything of an account runs on a runtime of its own,
//! from the building of its client on, and once its actor has ended the
//! runtime goes, and every task and connection left in it. A login has one
//! too, which ends before the account starts on its own.

use std::cell::Cell;
use std::collections::HashMap;
use std::io;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use tokio::runtime::{Builder, Handle, Runtime};

use crate::storage::AcctId;

thread_local! {
    /// The account whose runtime this thread belongs to.
    static ACCOUNT: Cell<Option<AcctId>> = const { Cell::new(None) };
}

/// The account whose runtime the calling thread belongs to, if it is one of
/// an account's.
#[must_use]
pub fn of_this_thread() -> Option<AcctId> {
    ACCOUNT.get()
}

/// Says that the calling thread belongs to the runtime of `acct`, for as long
/// as it lives.
pub fn this_thread_is_of(acct: AcctId) {
    ACCOUNT.set(Some(acct));
}

/// How long the end of an account waits for what runs on its runtime's
/// blocking threads, such as a write to its stores, or of its session to a
/// keyring that asks the user first. Its tasks and connections do not take
/// part in the wait. Long, because a removal deletes the account's secrets
/// and files after it.
const END: Duration = Duration::from_secs(30);

/// [`END`] when kyubi quits.
const QUIT: Duration = Duration::from_secs(5);

/// The runtimes of a manager's accounts, kept together so that quitting can
/// wait for what they still write.
#[derive(Clone, Debug, Default)]
pub(super) struct Runtimes(Arc<Mutex<Running>>);

#[derive(Debug, Default)]
struct Running {
    /// Whether kyubi is quitting: no runtime is made from then on.
    ended: bool,
    next: u64,
    runtimes: HashMap<u64, Runtime>,
}

impl Runtimes {
    fn lock(&self) -> MutexGuard<'_, Running> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// A runtime of two threads for `acct`, named without the account: a
    /// thread's name can be read from outside kyubi.
    pub(super) fn start(&self, acct: AcctId) -> io::Result<AccountRuntime> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("kyubi-account")
            .on_thread_start(move || this_thread_is_of(acct))
            .enable_all()
            .build()?;
        let handle = runtime.handle().clone();
        let mut running = self.lock();
        if running.ended {
            drop(running);
            runtime.shutdown_background();
            return Err(io::Error::other("Kyubi is quitting"));
        }
        let id = running.next;
        running.next += 1;
        running.runtimes.insert(id, runtime);
        drop(running);
        Ok(AccountRuntime {
            id,
            handle,
            all: self.clone(),
        })
    }

    /// Ends every runtime, and waits [`QUIT`] at most, for all at once, for
    /// their blocking threads. Called when kyubi quits, on a thread that may
    /// block.
    pub(super) fn end_all(&self) {
        let runtimes = {
            let mut running = self.lock();
            running.ended = true;
            std::mem::take(&mut running.runtimes)
        };
        std::thread::scope(|threads| {
            for runtime in runtimes.into_values() {
                threads.spawn(move || runtime.shutdown_timeout(QUIT));
            }
        });
    }
}

/// One account's runtime. Dropped, it ends without waiting for anything.
#[derive(Debug)]
pub(super) struct AccountRuntime {
    id: u64,
    handle: Handle,
    all: Runtimes,
}

impl AccountRuntime {
    /// Where the account's work is spawned.
    pub(super) fn handle(&self) -> &Handle {
        &self.handle
    }

    /// Ends every task of the account where it stands, which closes its
    /// connections, and waits [`END`] at most for its blocking threads.
    /// Called from another runtime.
    pub(super) async fn end(self) {
        // The closure holds `self`: one that never runs, on a runtime that
        // is shutting down, drops it, which waits for nothing.
        let ended = tokio::task::spawn_blocking(move || {
            if let Some(runtime) = self.take() {
                runtime.shutdown_timeout(END);
            }
        });
        let _ended = ended.await;
    }

    fn take(&self) -> Option<Runtime> {
        self.all.lock().runtimes.remove(&self.id)
    }
}

impl Drop for AccountRuntime {
    fn drop(&mut self) {
        if let Some(runtime) = self.take() {
            runtime.shutdown_background();
        }
    }
}

/// Spawns `work`, which owns the account's last client, on the current
/// runtime. `tokio::spawn` on a runtime that is shutting down drops the work
/// it refuses while it holds tokio's context (1.54.1,
/// `runtime/context/current.rs`), which the client's store enters from its
/// `Drop`, and the process aborts. The handle's own spawn holds nothing.
pub(super) fn spawn_owner(work: impl Future<Output = ()> + Send + 'static) {
    let _task = Handle::current().spawn(work);
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::mpsc::channel;

    use tokio::sync::oneshot::{self, error::TryRecvError};

    use super::{Runtimes, of_this_thread, spawn_owner};
    use crate::account::actor::{AccountHandle as _, Command, prepare};
    use crate::storage::AcctId;

    /// A write that has begun on the account's runtime when it ends, held
    /// until the test lets it go.
    fn write(handle: &tokio::runtime::Handle) -> (std::sync::mpsc::Sender<()>, Arc<AtomicBool>) {
        let (go, gate) = channel();
        let (begin, begun) = channel();
        let written = Arc::new(AtomicBool::new(false));
        let done = Arc::clone(&written);
        handle.spawn_blocking(move || {
            let _told = begin.send(());
            let _let_go = gate.recv();
            done.store(true, Ordering::SeqCst);
        });
        begun.recv().expect("the write begins");
        (go, written)
    }

    /// The end of an account drops its tasks at once and waits for a write
    /// that has begun.
    #[tokio::test]
    async fn an_end_drops_the_tasks_and_waits_for_the_write() {
        let runtime = Runtimes::default()
            .start(AcctId::new_random())
            .expect("a runtime");
        let (alive, gone) = oneshot::channel::<()>();
        runtime.handle().spawn(async move {
            let _alive = alive;
            std::future::pending::<()>().await;
        });
        let (go, written) = write(runtime.handle());
        let ending = tokio::spawn(runtime.end());
        assert!(gone.await.is_err(), "the task goes while the write runs");
        assert!(!ending.is_finished());
        go.send(()).expect("the write waits");
        ending.await.expect("it ends");
        assert!(written.load(Ordering::SeqCst));
    }

    /// D775: a task the SDK spawns without a span is still known by its
    /// account, and so is what runs on a blocking thread.
    #[tokio::test]
    async fn each_thread_knows_its_account() {
        let all = Runtimes::default();
        for acct in [AcctId::new_random(), AcctId::new_random()] {
            let runtime = all.start(acct).expect("a runtime");
            let task = runtime.handle().spawn(async { of_this_thread() });
            assert_eq!(task.await.expect("it runs"), Some(acct));
            let blocking = runtime.handle().spawn_blocking(of_this_thread);
            assert_eq!(blocking.await.expect("it runs"), Some(acct));
            runtime.end().await;
        }
        assert_eq!(of_this_thread(), None, "a thread of no account");
    }

    /// A quit waits for a write that has begun, in every account, and no
    /// account starts after it.
    #[tokio::test]
    async fn a_quit_waits_for_the_writes_and_starts_no_account() {
        let all = Runtimes::default();
        let accounts = [(), ()].map(|()| all.start(AcctId::new_random()).expect("a runtime"));
        let writes = accounts.each_ref().map(|account| write(account.handle()));
        let quitting = all.clone();
        let quit = tokio::task::spawn_blocking(move || quitting.end_all());
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        assert!(!quit.is_finished());
        for (go, _) in &writes {
            go.send(()).expect("the write waits");
        }
        quit.await.expect("it ends");
        assert!(writes.iter().all(|(_, w)| w.load(Ordering::SeqCst)));
        let _quitting = all.start(AcctId::new_random()).unwrap_err();
    }

    /// What a store does when it is dropped: enters the runtime it is in.
    struct Enters(Arc<AtomicBool>);

    impl Drop for Enters {
        fn drop(&mut self) {
            let _inside = tokio::runtime::Handle::current().enter();
            self.0.store(true, Ordering::SeqCst);
        }
    }

    /// An actor refused by a runtime that has ended is dropped without a
    /// panic, which inside a drop would abort the process.
    #[test]
    fn an_owner_refused_by_an_ended_runtime_is_dropped() {
        let all = Runtimes::default();
        let runtime = all.start(AcctId::new_random()).expect("a runtime");
        all.end_all();
        let dropped = Arc::new(AtomicBool::new(false));
        let owned = Enters(Arc::clone(&dropped));
        let _inside = runtime.handle().enter();
        spawn_owner(async move {
            let _owned = owned;
            std::future::pending::<()>().await;
        });
        assert!(dropped.load(Ordering::SeqCst));
    }

    /// A stop asked for after the actor has ended, while its runtime still
    /// ends, is answered with the others: a removal deletes nothing before.
    #[tokio::test]
    async fn a_late_stop_is_answered_with_the_others() {
        let (handle, mut pending, _events) = prepare(AcctId::new_random());
        let left = pending.leave_stops();
        drop(pending);
        let stops = left.await.expect("they are left");
        let (done, mut stopped) = oneshot::channel();
        handle.command(Command::Stop { done }).expect("it is taken");
        assert_eq!(stopped.try_recv(), Err(TryRecvError::Empty));
        stops.answer();
        assert_eq!(stopped.await, Ok(()));
        let (done, _) = oneshot::channel();
        assert!(handle.command(Command::Stop { done }).is_err());
    }
}
