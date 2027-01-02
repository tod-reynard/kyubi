// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! When the map reads an account's rooms again, and when it builds its graph
//! again (D1274): one reading of an account at a time, and one more when
//! something changed meanwhile, as `kyubi_core::reruns` decides.
//!
//! Each account is read by itself. One whose actor answers late, because its
//! Tor is not up for one, holds back no other, and a change in one account
//! has no other read anew.

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{Context, Task};
use kyubi_core::network_map::{ActivityWindow, window_days};
use kyubi_core::reruns::{Act, Reruns, Told, step};
use kyubi_matrix::account::actor::Command;
use tokio::sync::oneshot;

use super::Workspace;

/// How long after a change an account is read again, so that what one sync
/// brought is read at once.
const REFRESH_PAUSE: Duration = Duration::from_millis(450);
/// Milliseconds in one day.
const DAY_MS: u64 = 86_400_000;

/// One account's reading of its rooms and members.
#[derive(Default)]
pub(super) struct AccountReading {
    state: Reruns,
    /// The pause before the next reading.
    pause: Option<Task<()>>,
    /// Waits for the actor's answer.
    answer: Option<Task<()>>,
}

impl Workspace {
    /// Something that the map shows of account `index` changed.
    pub(in crate::workspace) fn network_map_changed(
        &mut self,
        index: usize,
        cx: &mut Context<'_, Self>,
    ) {
        self.network_map_told(index, Told::Changed, cx);
    }

    /// Reads every live account of the profile, now or right after the
    /// reading that is on its way. Nothing is asked of a homeserver.
    pub(in crate::workspace) fn collect_network_map_now(&mut self, cx: &mut Context<'_, Self>) {
        let live = self.live_accounts();
        // Drop snapshots belonging to accounts no longer live in this profile.
        self.network_map
            .snapshots
            .retain(|index, _| live.contains(index));
        for index in live {
            self.network_map_told(index, Told::Asked, cx);
        }
    }

    /// Nobody looks at the map any more: nothing more is read or built.
    pub(super) fn leave_network_reading(&mut self) {
        for reading in self.network_map.reads.values_mut() {
            reading.state = reading.state.closed();
            reading.pause = None;
        }
        // The task is what builds, so nothing is on its way without it.
        self.network_map.build_task = None;
        self.network_map.builds = Reruns::default();
    }

    /// Whether somebody may look at the map: it is open, and its profile is
    /// the one shown.
    fn network_map_is_looked_at(&self) -> bool {
        self.network_map_is_open() && self.network_map_is_foreground()
    }

    /// Takes in what happened to the reading of account `index`, and does
    /// what follows. While nobody looks only an end counts: everything is
    /// read anew when somebody does again.
    pub(super) fn network_map_told(
        &mut self,
        index: usize,
        told: Told,
        cx: &mut Context<'_, Self>,
    ) {
        // An account that went to another profile leaves its place here.
        let gone = self.accounts.get(index).is_none_or(|of| of.removed);
        if told != Told::Ended && (gone || !self.network_map_is_looked_at()) {
            return;
        }
        let mut told = told;
        loop {
            let reading = self.network_map.reads.entry(index).or_default();
            let (state, act) = step(reading.state, told);
            reading.state = state;
            match act {
                Act::Nothing => {
                    if told == Told::Ended {
                        self.find_wanted_node(cx);
                    }
                    return;
                }
                Act::Pause => {
                    reading.pause = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(REFRESH_PAUSE).await;
                        let _gone = this.update(cx, |this, cx| {
                            this.network_map_told(index, Told::PauseEnded, cx);
                        });
                    }));
                    return;
                }
                Act::Run => {
                    reading.pause = None;
                    if self.read_network_account(index, cx) {
                        return;
                    }
                    told = Told::Ended;
                }
            }
        }
    }

    /// Asks account `index` for what it knows of its rooms. Says whether it
    /// was asked; its answer, or that there is none, ends the reading.
    fn read_network_account(&mut self, index: usize, cx: &mut Context<'_, Self>) -> bool {
        let window = self.network_map.window;
        let cutoff_ms = match window {
            ActivityWindow::All => 0,
            window => now_ms().saturating_sub(window_days(window).saturating_mul(DAY_MS)),
        };
        let (done, answer) = oneshot::channel();
        let Some(account) = self.accounts.get(index) else {
            return false;
        };
        if account
            .handle
            .command(Command::CollectNetworkMap { cutoff_ms, done })
            .is_err()
        {
            return false;
        }
        let waits = cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _gone = this.update(cx, |this, cx| {
                if let Ok(snapshot) = answer
                    && this.network_map_is_looked_at()
                {
                    // Most readings of a busy account find what is known.
                    if this.take_network_snapshot(index, window, snapshot) {
                        this.network_map_graph_told(Told::Asked, cx);
                        cx.notify();
                    }
                }
                this.network_map_told(index, Told::Ended, cx);
            });
        });
        if let Some(reading) = self.network_map.reads.get_mut(&index) {
            reading.answer = Some(waits);
        }
        true
    }

    /// Whether an account is being read or a graph built, so that what the map
    /// lacks may still come.
    pub(super) fn network_map_is_reading(&self) -> bool {
        let map = &self.network_map;
        map.builds.runs() || map.reads.values().any(|reading| reading.state.runs())
    }

    /// Takes in what happened to the building of the graph, and does what
    /// follows. A graph is only ever asked for, so that no pause comes.
    /// While nobody looks none is built.
    pub(super) fn network_map_graph_told(&mut self, told: Told, cx: &mut Context<'_, Self>) {
        if told != Told::Ended && !self.network_map_is_looked_at() {
            return;
        }
        let (state, act) = step(self.network_map.builds, told);
        self.network_map.builds = state;
        if act == Act::Run {
            self.build_network_map_graph(cx);
        } else if told == Told::Ended {
            self.find_wanted_node(cx);
        }
    }
}

/// Milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|since| u64::try_from(since.as_millis()).ok())
        .unwrap_or(0)
}
