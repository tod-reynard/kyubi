// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Profiles that never run at the same time
//! ([D596](../../../../docs/architecture.md#decision-records);
//! [verification.md §146](../../../../docs/verification.md#146-when-an-account-is-connected)).
//!
//! `privacy.timing.apart` holds groups of profiles. Which profiles have to
//! end before another is connected, how long that one then waits and when
//! its time has come are the core's
//! (`kyubi_core::connect_when::apart::Connections`). The stage asks it, puts
//! the question, disconnects what the user agreed to at the times the core
//! gave, and looks again when a profile has ended and when a time is over.
//!
//! Nothing here connects or disconnects a profile that the user did not ask
//! for. A profile that waits is forgotten when Kyubi quits.

use std::time::{Duration, Instant};

use gpui::{App, Context, Task, Window};
use kyubi_core::connect_when::apart::{Held, WaitDraw, apart};
use kyubi_core::layout::ProfileRef;
use kyubi_core::profiles::{Phase, ProfileDraw, ProfileStep, ShowStep};
use kyubi_settings::groups::Timing;
use kyubi_settings::store::Context as Scope;

use super::switcher::Part;
use super::{Asking, DEFAULT_PROFILE, Names, Stage, title};
use crate::settings::SettingsGlobal;
use crate::waking::{Asked, Look, after_waking};

/// The setting that holds the groups.
const APART: &str = "privacy.timing.apart";

/// How often the time that is left is looked at, so that the list of
/// profiles shows it as it is.
const LOOK: Duration = Duration::from_secs(20);

/// What runs for the profile that waits.
#[derive(Default)]
pub(super) struct Apart {
    /// Looks at the wait again when its time is over.
    look: Option<Look>,
    /// Disconnects what is in the way, each at its time.
    parting: Vec<Task<()>>,
    /// Each profile deleted since Kyubi started, with one it was apart from.
    gone: Vec<Vec<ProfileRef>>,
    /// What times are counted from.
    began: Option<Instant>,
}

/// What a profile that is to be connected waits for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    /// That another profile has ended.
    ForAnother,
    /// That so many minutes have passed, the one that has begun included.
    Minutes(u64),
}

impl Wait {
    /// What the list of profiles says.
    pub(super) fn says(self) -> String {
        match self {
            Self::ForAnother => "Waits until the other profile has ended".to_owned(),
            Self::Minutes(0 | 1) => "Connects in about a minute".to_owned(),
            Self::Minutes(n) => format!("Connects in about {n} minutes"),
        }
    }
}

/// The timing settings, and whether the groups in a file could not be read.
fn timing(cx: &App) -> Option<(Timing, bool)> {
    let settings = &cx.try_global::<SettingsGlobal>()?.0;
    let scope = Scope::Window {
        profile: DEFAULT_PROFILE,
    };
    let stack = settings.stack(&scope).ok()?;
    Some((stack.group().ok()?, stack.is_lost(APART)))
}

/// The groups of `privacy.timing.apart`, by the profiles' numbers. Where they
/// cannot be read, every profile is kept apart from every other: which ones
/// the user meant is not known.
pub(super) fn groups(names: &Names, cx: &App) -> Vec<Vec<ProfileRef>> {
    if !cx.has_global::<SettingsGlobal>() {
        return Vec::new();
    }
    let of = |group: &[String]| group.iter().filter_map(|name| names.of(name)).collect();
    match timing(cx) {
        Some((timing, false)) => timing.apart.iter().map(|group| of(group)).collect(),
        _ => vec![names.iter().filter_map(|name| names.of(name)).collect()],
    }
}

/// Whether a file that may name such groups could not be read.
pub(super) fn unread(cx: &App) -> bool {
    cx.has_global::<SettingsGlobal>() && !matches!(timing(cx), Some((_, false)))
}

/// Between how many and how many minutes a profile waits.
fn bounds(cx: &App) -> (u32, u32) {
    let (read, _) = timing(cx).unwrap_or_default();
    (read.apart_min_minutes, read.apart_max_minutes)
}

/// `titles` in one phrase, as "Home, Work and Side".
fn phrase(titles: &[String]) -> String {
    match titles.split_last() {
        None => String::new(),
        Some((only, [])) => only.clone(),
        Some((last, rest)) => format!("{} and {last}", rest.join(", ")),
    }
}

impl Stage {
    /// The time, in milliseconds of a clock that never goes back.
    pub(super) fn now_ms(&mut self, cx: &App) -> u64 {
        let now = cx.background_executor().now();
        let began = *self.apart.began.get_or_insert(now);
        u64::try_from(now.saturating_duration_since(began).as_millis()).unwrap_or(u64::MAX)
    }

    /// The settings changed, or were read again: the groups may be others.
    pub(super) fn groups_changed(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.regroup(cx);
        self.look_at_wait(window, cx);
    }

    /// Takes the groups as the settings and the names of the profiles have
    /// them now.
    pub(super) fn regroup(&mut self, cx: &App) {
        let mut groups = groups(&self.names, cx);
        groups.extend(self.apart.gone.iter().cloned());
        self.connections.set_groups(groups);
    }

    /// `p` is about to be deleted and to leave its groups. Those it was
    /// apart from still wait for their time after its end, until Kyubi
    /// quits.
    pub(super) fn part_for_good(&mut self, p: ProfileRef, cx: &App) {
        let groups = groups(&self.names, cx);
        let others = groups.iter().filter(|group| group.contains(&p)).flatten();
        let pairs = others.filter(|q| q.raw() != p.raw()).map(|q| vec![p, *q]);
        self.apart.gone.extend(pairs);
    }

    /// The profile that waits to be connected and never runs together with
    /// `p`.
    pub(super) fn waits_for_end_of(&self, p: ProfileRef, cx: &App) -> Option<ProfileRef> {
        let (waiting, _) = self.waits(cx)?;
        apart(&groups(&self.names, cx), p, waiting).then_some(waiting)
    }

    /// Fresh seeds for each profile of `agreed` and for a wait; none where
    /// the system has none.
    pub(super) fn draws(
        &mut self,
        agreed: &[String],
        cx: &App,
    ) -> Option<(Vec<ProfileDraw>, WaitDraw)> {
        let mut draws = Vec::with_capacity(agreed.len());
        for profile in agreed.iter().filter_map(|name| self.names.of(name)) {
            let seed = (self.seeds)().ok()?;
            draws.push(ProfileDraw { profile, seed });
        }
        let (from_minutes, to_minutes) = bounds(cx);
        let draw = WaitDraw {
            seed: (self.seeds)().ok()?,
            from_minutes,
            to_minutes,
        };
        Some((draws, draw))
    }

    /// What profile `p` is called.
    pub(super) fn title_of(&self, p: ProfileRef, cx: &App) -> String {
        self.names
            .name(p)
            .map_or_else(String::new, |name| title(name, cx))
    }

    /// The question before `p` is connected or its wait is left out, with
    /// `others`, which it never runs together with.
    fn part(&self, p: ProfileRef, others: &[ProfileRef], cx: &App) -> Option<Part> {
        let titles: Vec<String> = others.iter().map(|q| self.title_of(*q, cx)).collect();
        let names = others.iter().filter_map(|q| self.names.name(*q));
        Some(Part {
            name: self.names.name(p)?.to_owned(),
            title: self.title_of(p, cx),
            others: names.map(str::to_owned).collect(),
            titles: phrase(&titles),
            disconnects: others
                .iter()
                .any(|q| self.table().phase(*q) == Phase::Active),
            minutes: bounds(cx),
        })
    }

    /// Asks whether `others` may be disconnected for `p`.
    pub(super) fn ask_to_part(
        &mut self,
        p: ProfileRef,
        others: &[ProfileRef],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(part) = self.part(p, others, cx) {
            self.put(Asking::Part(part), window, cx);
        }
    }

    /// Asks `asking` in the switcher, which opens for it if it is closed.
    fn put(&mut self, asking: Asking, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.switcher.clone() {
            Some(open) => open.update(cx, |open, cx| open.ask_about(asking, window, cx)),
            None => self.ask(asking, window, cx),
        }
    }

    /// `p` waits to be connected. Disconnects what is in its way, each at its
    /// time, and tells of the wish that `ends` with it.
    pub(super) fn wait_for(
        &mut self,
        p: ProfileRef,
        steps: Vec<ProfileStep>,
        ends: Option<ProfileRef>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.apart.parting = steps
            .into_iter()
            .map(|step| {
                let at = Duration::from_millis(u64::from(step.at));
                let timer = cx.background_executor().timer(at);
                cx.spawn_in(window, async move |this, cx| {
                    timer.await;
                    let _gone = this.update_in(cx, |this, window, cx| {
                        this.part_with(step.profile, p, window, cx);
                    });
                })
            })
            .collect();
        let title = self.title_of(p, cx);
        let mut says = match self.waits(cx) {
            Some((_, Wait::Minutes(n))) if n > 1 => {
                format!("{title} waits, and connects in about {n} minutes")
            }
            _ => format!("{title} waits, and connects by itself when its time has come"),
        };
        if let Some(ends) = ends {
            let ends = self.title_of(ends, cx);
            says = format!("{says}. {ends} does not wait any more");
        }
        self.tell(says.into(), false, cx);
        self.look_at_wait(window, cx);
    }

    /// The wish for `ends` is over, since the user asked for another.
    pub(super) fn say_ended(&self, ends: Option<ProfileRef>, cx: &mut App) {
        if let Some(ends) = ends {
            let title = self.title_of(ends, cx);
            let says = format!("{title}, which waited, is not connected any more");
            self.tell(says.into(), false, cx);
        }
    }

    /// The profile that waits, and what for.
    pub(super) fn waits(&self, cx: &App) -> Option<(ProfileRef, Wait)> {
        let began = self.apart.began?;
        let now = cx.background_executor().now();
        let now = now.saturating_duration_since(began).as_millis();
        match self
            .connections
            .held(u64::try_from(now).unwrap_or(u64::MAX))
        {
            Held::Nobody => None,
            Held::ForAnother(p) => Some((p, Wait::ForAnother)),
            Held::For(p, ms) => Some((p, Wait::Minutes(ms.div_ceil(60_000)))),
        }
    }

    /// Disconnects `q`, which is in the way of `p`, if `p` still waits.
    fn part_with(
        &mut self,
        q: ProfileRef,
        p: ProfileRef,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let waits = self.waits(cx).is_some_and(|(waiting, _)| waiting == p);
        let name = self.names.name(q).map(str::to_owned);
        let Some(name) = name.filter(|_| waits && self.table().phase(q) == Phase::Active) else {
            return;
        };
        if let Err(why) = self.disconnect(&name, window, cx) {
            let left = self.title_of(q, cx);
            self.give_up(p, &format!("{left} was not disconnected: {why}"), cx);
        }
    }

    /// Ends the wait of `p`, which cannot be connected, and says why.
    fn give_up(&mut self, p: ProfileRef, why: &str, cx: &mut Context<'_, Self>) {
        if self.connections.leave(p) {
            let title = self.title_of(p, cx);
            let says = format!("{title} is not connected. {why}");
            self.tell(says.into(), true, cx);
        }
        cx.notify();
    }

    /// Looks at the profile that waits: connects it if its time has come, or
    /// looks again later. After the computer slept it first waits a random
    /// time more.
    pub(super) fn look_at_wait(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let now = cx.background_executor().now();
        match self.apart.look.as_ref().map(|look| look.asked(now)) {
            Some(Asked::Waits) => return cx.notify(),
            Some(Asked::HeldUp) => {
                if let Ok(seed) = (self.seeds)() {
                    return self.look_in(after_waking(seed), true, window, cx);
                }
            }
            Some(Asked::Now) | None => {}
        }
        self.apart.look = None;
        // Held back while an account is moved or a profile is renamed or
        // deleted: the end of that looks again.
        if self.quitting || !self.work.may_start_or_stop() {
            return;
        }
        let now = self.now_ms(cx);
        match self.connections.held(now) {
            Held::Nobody => self.apart.parting.clear(),
            Held::ForAnother(_) => {}
            Held::For(p, 0) => self.connect_waiting(p, window, cx),
            Held::For(_, ms) => {
                self.look_in(LOOK.min(Duration::from_millis(ms)), false, window, cx);
            }
        }
        if let Some(switcher) = &self.switcher {
            switcher.update(cx, |_, cx| cx.notify());
        }
        cx.notify();
    }

    /// Looks again after `wait`. `woke` says that the wait is the one after a
    /// sleep.
    fn look_in(&mut self, wait: Duration, woke: bool, window: &Window, cx: &mut Context<'_, Self>) {
        let due = cx.background_executor().now() + wait;
        let timer = cx.background_executor().timer(wait);
        let task = cx.spawn_in(window, async move |this, cx| {
            timer.await;
            let _gone = this.update_in(cx, Self::look_at_wait);
        });
        self.apart.look = Some(Look::new(due, woke, task));
    }

    /// The time of `p` has come.
    fn connect_waiting(&mut self, p: ProfileRef, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(name) = self.names.name(p).map(str::to_owned) else {
            return;
        };
        let gone = name != DEFAULT_PROFILE
            && cx
                .try_global::<SettingsGlobal>()
                .is_some_and(|g| !g.0.profiles().contains(&name));
        if gone {
            return self.give_up(p, "Its folder is gone", cx);
        }
        let settings = match super::profile_settings(&name, cx) {
            Ok(settings) => settings,
            Err(why) => return self.give_up(p, &why, cx),
        };
        let now = self.now_ms(cx);
        let leaving = self.workspace().clone();
        if !self.connections.connect_due(p, now) {
            return;
        }
        // It comes behind the profile that is shown, and into a window that
        // shows none.
        let shown = self.table().shown() == Some(p);
        self.start(p, &name, settings, shown.then_some(&leaving), window, cx);
        self.switches += 1;
        let title = title(&name, cx);
        self.tell(format!("{title} is connected").into(), false, cx);
    }

    /// Connects profile `name`, or the one that waits, without the rest of
    /// its wait (`profile::ConnectNow`), once the user `agreed` to what that
    /// gives away.
    pub(super) fn connect_now(
        &mut self,
        name: Option<&str>,
        agreed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let waiting = self.waits(cx).map(|(p, _)| p);
        let named = name.map(|name| self.names.of(name));
        let Some(p) = named.unwrap_or(waiting).filter(|p| Some(*p) == waiting) else {
            return self.say("Refused: no such profile waits to be connected", cx);
        };
        if self.quitting {
            return;
        }
        if !agreed {
            if let Some(part) = self.part(p, &[], cx) {
                self.put(Asking::Now(part), window, cx);
            }
            return;
        }
        let Some(name) = self.names.name(p).map(str::to_owned) else {
            return;
        };
        let settings = match self.settings_to_connect(p, &name, cx) {
            Ok(settings) => settings,
            Err(why) => return self.say(why, cx),
        };
        let leaving = self.workspace().clone();
        match self.connections.connect_now(p) {
            ShowStep::Started => {
                self.start(p, &name, settings, Some(&leaving), window, cx);
                self.look_at_wait(window, cx);
            }
            _ => self.say(
                "Refused: a profile that never runs together with it has not ended yet",
                cx,
            ),
        }
        cx.notify();
    }
}
