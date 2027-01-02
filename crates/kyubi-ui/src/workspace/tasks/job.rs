// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How work that may take long runs
//! ([D1360, D1363](../../../../../docs/architecture.md#decision-records)).
//!
//! A feature says what it does, for which account and in which steps, and
//! hands over the code that carries it out ([`Workspace::run_job`]). That
//! code gets a [`Doing`]: it waits through it, so that what the account
//! reports of the steps on their way is listed before the answers, and tells
//! it what came of each step. When the code ends, in whatever way, so does
//! the task: a step without an answer by then is cut off.
//!
//! What only one feature needs stays in its code. This here knows nothing of
//! bans, rooms or messages.

use gpui::{AsyncApp, AsyncWindowContext, Context, WeakEntity, Window};
use kyubi_core::tasks::Item;
use kyubi_matrix::account::moderation::{Stopper, Way, Ways, stopper};
use kyubi_matrix::account::steer::Stop;
use tokio::sync::mpsc::UnboundedReceiver;

use super::super::Workspace;
use super::{About, What, with_ways};

/// What steers a job that has not begun. The account's command takes the
/// [`Stop`] made with it along, and [`Workspace::run_job`] takes this once the
/// account has the command.
pub(in crate::workspace) struct Ready(Stopper);

impl Ready {
    /// The two halves that steer one job.
    pub(in crate::workspace) fn new() -> (Self, Stop) {
        let (stopper, stop) = stopper();
        (Self(stopper), stop)
    }

    /// The user has paused it already: it begins once they go on.
    pub(in crate::workspace) fn hold(&self) {
        self.0.hold();
    }

    /// It is no job after all: nothing of it will be sent.
    pub(in crate::workspace) fn called_off(self) {
        self.0.stop();
    }

    /// The command only says what it would do: that isn't listed, and who
    /// asked for it can stop it.
    pub(in crate::workspace) fn for_a_check(self) -> Stopper {
        self.0
    }
}

/// What an account does by itself, which it made the halves for.
impl From<Stopper> for Ready {
    fn from(stopper: Stopper) -> Self {
        Self(stopper)
    }
}

/// What steers something that somebody waits for and that is no job: what is
/// looked up before one, or a request or two. It isn't listed.
pub(in crate::workspace) fn unlisted() -> (Stopper, Stop) {
    stopper()
}

/// A job, as the feature describes it.
pub(in crate::workspace) struct Job {
    /// The account that does it, or none where it is of several.
    pub(in crate::workspace) account: Option<usize>,
    pub(in crate::workspace) what: What,
    /// What each step is about, in the order the command has them.
    pub(in crate::workspace) steps: Vec<About>,
    pub(in crate::workspace) ready: Ready,
}

/// A job under way, in the hands of the code that carries it out.
pub(in crate::workspace) struct Doing {
    task: u64,
    ways: Option<Ways>,
    workspace: WeakEntity<Workspace>,
}

impl Doing {
    /// Waits for `work`, and lists meanwhile which steps are on their way.
    pub(in crate::workspace) async fn wait<T>(
        &mut self,
        work: impl Future<Output = T>,
        cx: &mut AsyncApp,
    ) -> T {
        self.wait_and(work, |_, _, _| {}, cx).await
    }

    /// As [`Self::wait`], and hands the same to `tell`, for a question that
    /// shows it too.
    pub(in crate::workspace) async fn wait_and<T>(
        &mut self,
        work: impl Future<Output = T>,
        mut tell: impl FnMut(&mut Workspace, Way, &mut Context<'_, Workspace>),
        cx: &mut AsyncApp,
    ) -> T {
        let Self {
            task,
            ways,
            workspace,
        } = self;
        let Some(ways) = ways else {
            return work.await;
        };
        with_ways(ways, work, |new| {
            let _gone = workspace.update(cx, |ws, cx| {
                for (_, way) in &new {
                    tell(ws, *way, cx);
                }
                ws.task_ways(*task, &new, cx);
            });
        })
        .await
    }

    /// The next answers, as many as have come, or none once no more will.
    pub(in crate::workspace) async fn answers<A>(
        &mut self,
        come: &mut UnboundedReceiver<A>,
        cx: &mut AsyncApp,
    ) -> Option<Vec<A>> {
        let mut new = vec![self.wait(come.recv(), cx).await?];
        while let Ok(more) = come.try_recv() {
            new.push(more);
        }
        // What was reported of these came before them.
        let mut late = Vec::new();
        while let Some(Ok(way)) = self.ways.as_mut().map(Ways::try_recv) {
            late.push(way);
        }
        if !late.is_empty() {
            let task = self.task;
            let told = self
                .workspace
                .update(cx, |ws, cx| ws.task_ways(task, &late, cx));
            drop(told);
        }
        Some(new)
    }

    /// How the step at `at` ended, and why where it was not done.
    pub(in crate::workspace) fn heard(
        &self,
        ws: &mut Workspace,
        at: usize,
        (item, why): (Item, Option<String>),
        cx: &mut Context<'_, Workspace>,
    ) {
        ws.task_heard(self.task, at, item, why, cx);
    }

    /// Whether the account stopped before the job was over.
    pub(in crate::workspace) fn was_cut_off(&self, ws: &Workspace) -> bool {
        ws.was_cut_off(self.task)
    }

    /// No more answers come. Only code that says afterwards how the whole
    /// ended has to call this: the end of the code is the end of the task.
    pub(in crate::workspace) fn over(&self, ws: &mut Workspace, cx: &mut Context<'_, Workspace>) {
        ws.task_gone(self.task, cx);
    }
}

/// The next answers to a command that is a job, or only checks what one would
/// do.
pub(in crate::workspace) async fn next_answers<A>(
    doing: Option<&mut Doing>,
    come: &mut UnboundedReceiver<A>,
    cx: &mut AsyncApp,
) -> Option<Vec<A>> {
    if let Some(doing) = doing {
        return doing.answers(come, cx).await;
    }
    let mut new = vec![come.recv().await?];
    while let Ok(more) = come.try_recv() {
        new.push(more);
    }
    Some(new)
}

impl Workspace {
    /// Lists `job`, and has `work` carry it out. The number it answers names
    /// the task from here on.
    pub(in crate::workspace) fn run_job(
        &mut self,
        job: Job,
        cx: &mut Context<'_, Self>,
        work: impl AsyncFnOnce(&mut Doing, WeakEntity<Self>, &mut AsyncApp) + 'static,
    ) -> u64 {
        let mut doing = self.begin_job(job, cx);
        let task = doing.task;
        cx.spawn(async move |this, cx| {
            work(&mut doing, this.clone(), cx).await;
            let _gone = this.update(cx, |ws, cx| doing.over(ws, cx));
        })
        .detach();
        task
    }

    /// As [`Self::run_job`], for work that needs its window.
    pub(in crate::workspace) fn run_job_in(
        &mut self,
        job: Job,
        window: &Window,
        cx: &mut Context<'_, Self>,
        work: impl AsyncFnOnce(&mut Doing, WeakEntity<Self>, &mut AsyncWindowContext) + 'static,
    ) -> u64 {
        let mut doing = self.begin_job(job, cx);
        let task = doing.task;
        cx.spawn_in(window, async move |this, cx| {
            work(&mut doing, this.clone(), cx).await;
            let _gone = this.update(cx, |ws, cx| doing.over(ws, cx));
        })
        .detach();
        task
    }

    fn begin_job(&mut self, job: Job, cx: &mut Context<'_, Self>) -> Doing {
        let Job {
            account,
            what,
            steps,
            ready: Ready(mut stopper),
        } = job;
        let ways = stopper.ways();
        Doing {
            task: self.begin_task(account, what, steps, Some(stopper), cx),
            ways,
            workspace: cx.weak_entity(),
        }
    }
}
