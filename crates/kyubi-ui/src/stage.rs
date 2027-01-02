// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the window shows of the profiles (D134, D240;
//! [ui-and-keyboard.md, Profiles in the window](../../../docs/ui-and-keyboard.md#profiles-in-the-window)).
//!
//! Each active profile has a [`Workspace`] of its own, which holds that
//! profile's accounts and no other's. The stage holds them all, draws the one
//! that is shown, and is the one place where a profile is activated, shown
//! and disconnected. Which profile launch activates, what a switch does, what
//! is shown after a profile is disconnected and when each stops at a quit are
//! the core's (`kyubi_core::profiles`, verification.md §92); the stage
//! carries the answers out.
//!
//! With no profile active the window shows the *resting* workspace, which has
//! no account, saves nothing and shows the list of profiles.
//!
//! A workspace never calls the stage while it is itself being updated: it
//! dispatches an action or defers the call to the end of the update.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    App, AppContext as _, AsyncApp, BorrowAppContext as _, Context, Entity, FocusHandle, Global,
    InteractiveElement as _, IntoElement, MouseDownEvent, MouseMoveEvent, ParentElement as _,
    QuitMode, Render, ScrollEvent, SharedString, Styled as _, Subscription, Window, canvas, div,
};
use kyubi_core::choose_profile::{OnWish, Showing, launch_or_ask, on_wish};
use kyubi_core::connect_when::apart::{AskStep, Connections};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::ProfileRef;
use kyubi_core::lock::LockCause;
use kyubi_core::outside_link::{Opens, OutsideLink};
use kyubi_core::profiles::{
    self, Exit, Launch, Phase, ProfileDraw, Profiles, Start, StepEnd, UnloadStep, Wanted, Work,
    WorkRefusal, WorkTicket,
};
use kyubi_core::settings::DEFAULT_PROFILE;
use kyubi_core::taskbar::ProfileUnread;
use kyubi_matrix::account::actor::{AccountHandle, Command};
use kyubi_matrix::account::manager::{ClientSettings, Listing, RestoreInputs, Seeds, WindowsRead};
use kyubi_matrix::storage::AcctId;
use kyubi_matrix::storage::keys::random_seed;
use kyubi_settings::edit::EditOp;
use kyubi_settings::store::{AccountInfo, Settings};
use kyubi_settings::write::{Edit, Target};
use tokio::sync::oneshot;

use self::outside::Outside;
use self::switcher::{Asking, Moving, Switcher};
use self::work::{Doing, Leaving};
use crate::accounts::AccountsGlobal;
use crate::actions::{self, link_question, profile};
use crate::at_rest::actions as passphrase;
use crate::at_rest::{Again, IdleWatch};
use crate::capture;
use crate::settings::SettingsGlobal;
use crate::taskbar;
use crate::text_edit;
use crate::theme::{scaled, spaced};
use crate::workspace::link_actions as link;
use crate::workspace::{LastShown, Seat, Windows, Workspace};

mod apart;
mod outside;
mod switcher;
mod work;
pub use apart::Wait;
pub(crate) use outside::launch_wish;
pub use outside::{CHOOSE_PROFILE, take_brought};
pub(crate) use switcher::tag;

/// The setting that says what a profile is called.
const LABEL: &str = "profile.label";
/// How far the switcher stands from the window's left edge, under the chip.
const SWITCHER_LEFT: f32 = 72.;
/// How far below the window's top edge it starts: under the window bar.
const SWITCHER_TOP: f32 = 40.;

/// How soon something must be asked for again to be done although messages
/// are still being sent.
const ASKED_FOR: Duration = Duration::from_secs(30);

/// How long a quit waits for accounts to end after the last was asked to.
const QUIT_GRACE: Duration = Duration::from_secs(3);

/// What ends accounts that may still be sending.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Stopping {
    /// Disconnecting this profile.
    Profile(ProfileRef),
    /// Moving the account at this place out of this profile.
    Account(ProfileRef, usize),
    /// Renaming this profile, which disconnects it for a moment.
    Renaming(ProfileRef),
    /// Deleting this profile.
    Deleting(ProfileRef),
}

/// What was refused at `at` because something was still being sent.
struct Asked {
    what: Stopping,
    at: Instant,
}

/// What an activation or a login needs of one profile's settings, as the
/// store resolves them at that moment.
pub struct ProfileSettings {
    /// What a login into the profile is built with.
    pub client: ClientSettings,
    /// What each of its accounts is built with, and which of them wait
    /// before they start and stop.
    pub restore: RestoreInputs,
}

/// How [`ProfileSettings`] are read, which the binary installs.
type ReadSettings = dyn Fn(&Settings, &str) -> Result<ProfileSettings, String>;

/// How [`ProfileSettings`] are read: the resolver of the `kyubi` binary,
/// which names no setting's value in its errors. Without it, as in tests, a
/// profile takes the built-in settings.
pub struct ProfileSettingsGlobal(pub Rc<ReadSettings>);

impl Global for ProfileSettingsGlobal {}

/// The settings of profile `name` now; none without something that reads
/// them.
pub(crate) fn profile_settings(name: &str, cx: &App) -> Result<Option<ProfileSettings>, String> {
    match (
        cx.try_global::<ProfileSettingsGlobal>(),
        cx.try_global::<SettingsGlobal>(),
    ) {
        (Some(read), Some(settings)) => (read.0)(&settings.0, name).map(Some),
        _ => Ok(None),
    }
}

/// The profiles by name, each with the number the core knows it by for as
/// long as kyubi runs: `default` first, then in the order they were met. A
/// profile keeps its number when it is renamed, and nobody else gets the
/// number of one that was deleted.
#[derive(Clone, Debug)]
struct Names(Vec<Option<String>>);

impl Names {
    fn new(there_are: Vec<String>) -> Self {
        let mut names = Self(vec![Some(DEFAULT_PROFILE.to_owned())]);
        for name in there_are {
            let _known = names.meet(&name);
        }
        names
    }

    /// Every name, in the order of the numbers.
    fn iter(&self) -> impl Iterator<Item = &String> {
        self.0.iter().flatten()
    }

    fn of(&self, name: &str) -> Option<ProfileRef> {
        let at = self.0.iter().position(|n| n.as_deref() == Some(name))?;
        u32::try_from(at).ok().map(ProfileRef::new)
    }

    fn meet(&mut self, name: &str) -> Option<ProfileRef> {
        self.of(name).or_else(|| {
            self.0.push(Some(name.to_owned()));
            self.of(name)
        })
    }

    /// Has profile `p` called `name` from now on, or none that was deleted.
    fn change(&mut self, p: ProfileRef, name: Option<String>) {
        let at = usize::try_from(p.raw()).ok();
        if let Some(there) = at.and_then(|at| self.0.get_mut(at)) {
            *there = name;
        }
    }

    fn name(&self, p: ProfileRef) -> Option<&str> {
        let at = usize::try_from(p.raw()).ok()?;
        self.0.get(at)?.as_deref()
    }

    /// `name` as one input of the core's `launch_profile`.
    fn wanted(&self, name: Option<&str>) -> Wanted {
        name.map_or(Wanted::Unset, |name| {
            self.of(name).map_or(Wanted::Unknown, Wanted::Known)
        })
    }
}

/// `application.start_profile` as the core's launch reads it: one that
/// cannot be read asks.
fn start(settings: Option<&Settings>, names: &Names) -> Start {
    let Some(settings) = settings else {
        return Start::Last;
    };
    let read = settings
        .stack(&kyubi_settings::store::Context::Window {
            profile: DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.group::<kyubi_settings::groups::Application>());
    match read.as_ref().map(|group| group.start_profile.0.as_str()) {
        Ok("last") => Start::Last,
        Ok("ask") | Err(_) => Start::Ask,
        Ok(name) => Start::Named(names.wanted(Some(name))),
    }
}

/// Whether `kyubi --profile <name>` is refused, because `settings` know no
/// such profile (PF-1): asked before any account store opens.
#[must_use]
pub fn refuses_launch(name: &str, settings: &Settings) -> bool {
    let names = Names::new(settings.profiles());
    matches!(
        profiles::launch_profile(
            names.wanted(Some(name)),
            Start::Ask,
            Wanted::Unset,
            ProfileRef::new(0),
        ),
        Launch::Refuse
    )
}

/// The file `read` holds.
fn windows_of(read: Option<&WindowsRead>) -> Windows {
    match read {
        Some(WindowsRead::Read(bytes)) => Windows::parse(bytes),
        // A file that was there and is not read may have named a profile.
        Some(WindowsRead::SetAside | WindowsRead::Failed) => {
            let mut windows = Windows::default();
            windows.last = LastShown::Nobody;
            windows
        }
        Some(WindowsRead::None | WindowsRead::NoRegistry) | None => Windows::default(),
    }
}

/// The profile launch activates, by name; none when it asks, or refuses,
/// which the binary found out before ([`refuses_launch`]). `flag` is
/// `kyubi --profile`'s, and `read` the windows' saved layouts, which name
/// the profile shown last. Where somebody has asked for the list of profiles
/// since kyubi began (D1340), it asks whatever they say.
pub(crate) fn launch(
    flag: Option<&str>,
    read: Option<&WindowsRead>,
    cx: &mut App,
) -> Option<String> {
    let asked = launch_wish(cx);
    let settings = cx.try_global::<SettingsGlobal>().map(|g| &g.0);
    let names = Names::new(settings.map_or_default(Settings::profiles));
    let last = match windows_of(read).last {
        LastShown::Unrecorded => Wanted::Unset,
        LastShown::Nobody => Wanted::Unknown,
        LastShown::Profile(name) => names.wanted(Some(&name)),
    };
    let launch = launch_or_ask(
        asked,
        names.wanted(flag),
        start(settings, &names),
        last,
        ProfileRef::new(0),
    );
    match launch {
        Launch::Activate(p) => names.name(p).map(str::to_owned),
        Launch::Ask | Launch::Refuse => None,
    }
}

/// What a profile is doing, for the switcher and the snapshot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProfileState {
    /// Its workspace is the one the window shows.
    Shown,
    /// Its accounts run behind the one shown.
    Background,
    /// It was disconnected and its accounts have not all ended.
    Stopping,
    /// None of its accounts runs.
    Inactive,
    /// As inactive, but it is to be connected once it has waited (D596).
    Waiting(Wait),
}

impl ProfileState {
    /// The snapshot's name for it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Shown => "shown",
            Self::Background => "background",
            Self::Stopping => "stopping",
            Self::Inactive => "inactive",
            Self::Waiting(_) => "waiting",
        }
    }
}

/// One profile as the switcher lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRow {
    /// Its number, which names it in accessibility IDs and snapshots.
    pub number: u32,
    /// Its name: its settings directory's.
    pub name: String,
    /// What it is called: its label, or its name with a capital.
    pub title: String,
    /// What it is doing.
    pub state: ProfileState,
    /// How many accounts it has.
    pub accounts: usize,
    /// Its unread mentions; none while it is not active, since nothing then
    /// asks its servers.
    pub mentions: Option<u64>,
    /// For a profile that is not active, an active one whose accounts reach
    /// servers from the same address, by what it is called: once both are
    /// connected, whoever sees both sees that address twice (Q415).
    pub shares_address_with: Option<String>,
    /// What is being done to it, while it is renamed or deleted.
    pub work: Option<&'static str>,
}

/// What `name` is called with no label of its own.
fn title_of(name: &str) -> String {
    sentence(name)
}

/// `text` with a capital first letter.
fn sentence(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(chars).collect()
    })
}

/// What profile `name` is called.
pub(crate) fn title(name: &str, cx: &App) -> String {
    cx.try_global::<SettingsGlobal>()
        .and_then(|g| g.0.profile_label(name).map(str::to_owned))
        .unwrap_or_else(|| title_of(name))
}

/// What of a workspace that has gone still counts, so that the numbers the
/// automation endpoint reports never go back.
#[derive(Clone, Copy, Default)]
struct Counts {
    revision: u64,
    data_revision: u64,
    frames: u64,
}

/// The window's root below the components' own: the workspaces of the
/// active profiles, one of them drawn.
pub struct Stage {
    /// The table of profiles, those that may not run together, and the one
    /// that waits (`apart.rs`).
    connections: Connections,
    apart: apart::Apart,
    names: Names,
    /// The workspace of each profile that is active or stopping.
    seats: BTreeMap<u32, Entity<Workspace>>,
    /// Counts again when a workspace of [`Self::seats`] changes.
    counting: BTreeMap<u32, Subscription>,
    /// Counts again when the settings change, and tells the taskbar when the
    /// window becomes the active one.
    _watching: [Subscription; 2],
    /// The window's title, once it was set.
    title: Option<String>,
    resting: Entity<Workspace>,
    /// The windows' file as this process holds it, shared by every
    /// workspace.
    windows: Rc<RefCell<Windows>>,
    /// The file as it was read at launch, which the first profile to be
    /// activated restores from, and sets aside if it must.
    read: Option<WindowsRead>,
    tracks: bool,
    gone: Counts,
    /// How many times what the window shows has changed.
    switches: u64,
    /// The profile switcher, while it is open; always while no profile is
    /// active.
    switcher: Option<Entity<Switcher>>,
    /// What had the focus when the switcher opened, and gets it back.
    back: Option<FocusHandle>,
    /// Since when nobody has touched the window (D636).
    pub(crate) idle: IdleWatch,
    /// What was refused because something is still being sent, and is done
    /// when it is asked for again soon.
    asked: Option<Asked>,
    /// The switch since which the window is hidden from capture, until a
    /// frame of the profile entered has been drawn.
    hidden_since: Option<u64>,
    /// Where servers see each profile's accounts come from, as of the last
    /// time the switcher opened or a profile started or stopped.
    exits: BTreeMap<String, Vec<Exit>>,
    /// What a quit draws its delays from: the OS, or a test's own numbers.
    pub(crate) seeds: Seeds,
    quitting: bool,
    /// The rename, the deletion or the move of an account that is under way,
    /// one at a time (PF-18 to PF-24). No profile starts or stops meanwhile
    /// but by its steps.
    work: Work,
    /// What that work is about; none while there is none.
    doing: Option<Doing>,
    /// The ticket of its step that waits for accounts to end.
    waiting: Option<WorkTicket>,
    /// The deletion the switcher asks about, or that runs.
    leaving: Option<Leaving>,
    /// Whether the mouse press under way closed the switcher, so that a
    /// press on the chip that opened it closes it and leaves it closed.
    pressed_shut: bool,
    /// The question about a link from outside Kyubi (D711).
    outside: Entity<Outside>,
}

impl Stage {
    /// The stage of a window that is opening, with the resting workspace in
    /// it: [`Self::show`] activates the launch's profile.
    pub(crate) fn new(
        read: Option<WindowsRead>,
        tracks: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let there_are = cx
            .try_global::<SettingsGlobal>()
            .map_or_default(|g| g.0.profiles());
        let windows = Rc::new(RefCell::new(windows_of(read.as_ref())));
        let stage = cx.entity().downgrade();
        let idle = IdleWatch::default();
        let seat = Seat {
            stage: Some(stage.clone()),
            profile: None,
            number: 0,
            resting: true,
            windows: Rc::default(),
            touched: idle.last_touch(),
        };
        let resting = cx.new(|cx| Workspace::seated(seat, window, cx));
        window.on_window_should_close(cx, move |window, cx| {
            stage
                .update(cx, |stage, cx| stage.closing(window, cx))
                .unwrap_or(true)
        });
        resting.update(cx, |ws, cx| {
            ws.come_forward(window, cx);
            ws.apply_capture(window, cx);
        });
        let names = Names::new(there_are);
        let stage = cx.entity().downgrade();
        let own = window.window_handle();
        cx.intercept_keystrokes(move |_, window, cx| {
            if window.window_handle() == own {
                let _gone = stage.update(cx, |stage, _| stage.idle.touch()());
            }
        })
        .detach();
        cx.observe_global_in::<SettingsGlobal>(window, |this, window, cx| {
            this.watch_idle(window, cx);
        })
        .detach();
        taskbar::active(window.is_window_active(), cx);
        let shown_in = own.window_id();
        // Not the stage's to drop: it may go before its window is told gone.
        cx.on_window_closed(move |cx, closed| {
            if closed == shown_in {
                taskbar::closed(cx);
            }
        })
        .detach();
        let watching = [
            cx.observe_global_in::<SettingsGlobal>(window, Self::count_unread),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    // Whoever comes to the window is there, by a key of the
                    // desktop's too.
                    this.idle.touch()();
                }
                taskbar::active(window.is_window_active(), cx);
            }),
        ];
        let mut this = Self {
            connections: Connections::new(apart::groups(&names, cx)),
            apart: apart::Apart::default(),
            names,
            seats: BTreeMap::new(),
            counting: BTreeMap::new(),
            _watching: watching,
            title: None,
            resting,
            windows,
            read,
            tracks,
            gone: Counts::default(),
            switches: 0,
            switcher: None,
            back: None,
            idle,
            asked: None,
            hidden_since: None,
            exits: BTreeMap::new(),
            seeds: Box::new(random_seed),
            quitting: false,
            work: Work::idle(),
            doing: None,
            waiting: None,
            leaving: None,
            pressed_shut: false,
            outside: outside::of_process(cx),
        };
        cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.outside.update(cx, Outside::window_active);
            }
        })
        .detach();
        let outside = this.outside.clone();
        cx.observe_in(&outside, window, |this, _, window, cx| {
            this.cover(window, cx);
            this.switches += 1;
            cx.notify();
        })
        .detach();
        // Once the profile that the launch shows has taken the keys, which
        // the question then takes from it.
        cx.defer_in(window, |this, window, cx| {
            this.count_unread(window, cx);
            let stage = cx.entity().downgrade();
            let sit = |outside: &mut Outside, cx: &mut Context<'_, Outside>| {
                outside.sit(stage, window, cx);
            };
            // One that came once the window had been made. Before the
            // question has the window: this turn holds it, so nothing that is
            // given could reach it.
            let asked = outside::take_wish(cx);
            this.outside.update(cx, sit);
            if asked {
                this.come_to_choose(window, cx);
            }
        });
        cx.observe_global_in::<SettingsGlobal>(window, Self::groups_changed)
            .detach();
        this.ask(Asking::Which, window, cx);
        this.watch_idle(window, cx);
        this.count_unread(window, cx);
        this
    }

    /// Gives profile `p` its workspace, whose unread messages count from now
    /// on.
    fn seat(
        &mut self,
        p: ProfileRef,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let counting = cx.observe_in(workspace, window, |this, _, window, cx| {
            this.count_unread(window, cx);
        });
        self.counting.insert(p.raw(), counting);
        self.seats.insert(p.raw(), workspace.clone());
    }

    /// Counts the unread messages that notify in every profile whose
    /// accounts run, for the taskbar's icon and the window's title (D830).
    /// The title is set here and not when a frame is drawn: a minimized
    /// window draws none.
    fn count_unread(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let shown = self.table().shown();
        let profiles: Vec<ProfileUnread> = self
            .table()
            .active()
            .into_iter()
            .filter_map(|p| {
                let (total, unread) = self.seats.get(&p.raw())?.read(cx).unread_in_all();
                Some(ProfileUnread {
                    shown: shown == Some(p),
                    total,
                    unread,
                })
            })
            .collect();
        let title = taskbar::title(taskbar::count(&profiles, window, cx));
        if self.title.as_deref() != Some(title.as_str()) {
            window.set_window_title(&title);
            self.title = Some(title);
        }
        self.tell_accounts(cx);
    }

    /// Tells the question about a link from outside which accounts the
    /// window has.
    fn tell_accounts(&self, cx: &mut Context<'_, Self>) {
        let accounts = self.workspace().read(cx).accounts_to_ask();
        let resting = self.table().shown().is_none();
        self.outside.update(cx, |outside, cx| {
            outside.accounts_are(&accounts, resting, cx);
        });
    }

    /// Whether something lies over the workspace and has its keys: the
    /// switcher, or the question about a link.
    fn cover(&self, window: &Window, cx: &mut Context<'_, Self>) {
        let covered = self.switcher.is_some() || self.outside.read(cx).has_keys(window);
        self.workspace()
            .clone()
            .update(cx, |ws, _| ws.cover(covered));
    }

    /// The question about a link gives the keys back: to `back`, which had
    /// them, or to the switcher or the workspace. It may be updating itself.
    fn after_question(
        &self,
        back: Option<FocusHandle>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let workspace = self.workspace().clone();
        workspace.update(cx, |ws, _| ws.cover(self.switcher.is_some()));
        match (back, &self.switcher) {
            (Some(back), _) => window.focus(&back, cx),
            (None, Some(switcher)) => {
                let switcher = switcher.clone();
                switcher.update(cx, |switcher, cx| switcher.focus(window, cx));
            }
            (None, None) => workspace.update(cx, |ws, cx| ws.give_focus(window, cx)),
        }
    }

    /// Opens `link` from outside, as `account` where it needs one: the user
    /// chose both.
    fn open_from_outside(
        &mut self,
        link: &OutsideLink,
        account: Option<AcctId>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match (link.opens(), account) {
            (Opens::Kyubi { link }, _) => {
                let workspace = self.uncovered(window, cx);
                workspace.update(cx, |ws, cx| ws.open_app_link(link, window, cx));
            }
            (Opens::Matrix, Some(account)) => {
                self.follow_from_outside(account, link.text().to_owned(), false, window, cx);
            }
            (Opens::Matrix, None) => {}
        }
    }

    /// Opens the `matrix:` link `href` as `account`; with `confirmed`, joins
    /// the room it names.
    fn follow_from_outside(
        &mut self,
        account: AcctId,
        href: String,
        confirmed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let workspace = self.uncovered(window, cx);
        workspace.update(cx, |ws, cx| {
            ws.follow_from_outside(account, href, confirmed, window, cx);
        });
    }

    /// Asks whether `account` is to join the room `href` names.
    pub(crate) fn ask_join_from_outside(
        &self,
        account: AcctId,
        href: String,
        waited: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.outside.update(cx, |outside, cx| {
            outside.ask_join(account, href, waited, window, cx);
        });
    }

    /// The workspace shown, with nothing open over it that would keep what a
    /// link opens from having the keys.
    fn uncovered(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> Entity<Workspace> {
        self.close_switcher(window, cx);
        self.cover(window, cx);
        let workspace = self.workspace().clone();
        workspace.update(cx, |ws, cx| ws.close_palette(window, cx));
        workspace
    }

    /// The question about a link from outside, for the snapshot.
    pub fn link_question(&self, cx: &App) -> Option<(&'static str, usize, Option<usize>)> {
        let asks = self.outside.read(cx).asks(cx)?;
        Some((asks.about, asks.answers, asks.chosen))
    }

    /// A stage around `workspace`, the default profile's, for the tests of
    /// what drives a window through its stage.
    pub fn around(
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut App,
    ) -> Entity<Self> {
        cx.new(|cx| {
            let mut stage = Self::new(None, false, window, cx);
            stage.switcher = None;
            let default = ProfileRef::new(0);
            let _started = stage.connections.connect_now(default);
            stage.seat(default, workspace, window, cx);
            stage
        })
    }

    /// The table of profiles, which only [`Self::connections`] changes.
    fn table(&self) -> &Profiles {
        self.connections.table()
    }

    /// The workspace the window shows.
    pub fn workspace(&self) -> &Entity<Workspace> {
        self.table()
            .shown()
            .and_then(|p| self.seats.get(&p.raw()))
            .unwrap_or(&self.resting)
    }

    /// Every workspace: the active profiles', those of profiles still
    /// stopping, and the resting one.
    fn workspaces(&self) -> impl Iterator<Item = &Entity<Workspace>> {
        self.seats.values().chain([&self.resting])
    }

    /// The handles of every account of every active profile: for the
    /// platform's wake reports, which every running account gets (D107).
    pub fn account_handles(&self, cx: &App) -> Vec<Arc<dyn AccountHandle>> {
        self.seats
            .values()
            .flat_map(|ws| ws.read(cx).account_handles())
            .collect()
    }

    /// The homeservers of every account that runs, whatever profile the
    /// window shows, for the automation endpoint's fixture-session check: a
    /// profile in the background is as able to put its text in a log as the
    /// one shown.
    pub fn account_homeservers(&self, cx: &App) -> Vec<String> {
        self.seats
            .values()
            .flat_map(|ws| ws.read(cx).account_homeservers())
            .collect()
    }

    /// How many edits have succeeded in any workspace, and how often the
    /// window has changed what it shows: it never goes back.
    pub fn revision(&self, cx: &App) -> u64 {
        self.switches + self.gone.revision + self.sum(cx, Workspace::revision)
    }

    /// An action is about to be dispatched through `kyubi-ctl do`: what any
    /// workspace's status line holds is not its answer (AG-9). Every one,
    /// since the action may show another.
    pub fn before_action(&self, cx: &mut App) {
        for workspace in self.workspaces().cloned().collect::<Vec<_>>() {
            workspace.update(cx, |ws, _| ws.before_action());
        }
    }

    /// How many frames the workspaces have drawn.
    pub fn frames(&self, cx: &App) -> u64 {
        self.gone.frames + self.sum(cx, Workspace::frames)
    }

    fn sum(&self, cx: &App, of: impl Fn(&Workspace) -> u64) -> u64 {
        self.workspaces().map(|ws| of(ws.read(cx))).sum()
    }

    /// The idle signal's inputs over every workspace, a profile that is
    /// still stopping, and the work on one, counted as one operation each.
    pub fn busy_and_data_revision(&self, cx: &App) -> (usize, u64) {
        let busy: usize = self
            .workspaces()
            .map(|ws| ws.read(cx).busy_and_data_revision().0)
            .sum();
        let stopping = self
            .seats
            .keys()
            .filter(|raw| self.table().phase(ProfileRef::new(**raw)) == Phase::Stopping)
            .count();
        let data = self.sum(cx, |ws| ws.busy_and_data_revision().1);
        (
            busy + stopping + usize::from(!self.work.may_start_or_stop()),
            self.switches + self.gone.data_revision + data,
        )
    }

    /// Every profile there is, in the switcher's order: `default` first, the
    /// others by what they are called.
    pub fn rows(&self, cx: &App) -> Vec<ProfileRow> {
        let mut rows = self.list(cx);
        for row in &mut rows {
            if matches!(row.state, ProfileState::Shown | ProfileState::Background) {
                row.mentions = self.seats.get(&row.number).map(|ws| ws.read(cx).mentions());
            }
        }
        rows
    }

    /// Whether a profile in the background has unread mentions.
    pub(crate) fn mentions_elsewhere(&self, cx: &App) -> bool {
        let shown = self.table().shown().map(ProfileRef::raw);
        self.seats
            .iter()
            .filter(|(raw, _)| {
                Some(**raw) != shown && self.table().phase(ProfileRef::new(**raw)) == Phase::Active
            })
            .any(|(_, ws)| ws.read(cx).mentions() > 0)
    }

    /// An active profile whose accounts reach servers from an address that
    /// those of `name` would reach them from too.
    fn shares_address(&self, name: &str, cx: &App) -> Option<String> {
        let own = self.exits.get(name)?;
        self.table()
            .active()
            .into_iter()
            .filter_map(|p| self.names.name(p))
            .filter(|other| *other != name)
            .find(|other| {
                self.exits
                    .get(*other)
                    .is_some_and(|theirs| profiles::share_an_exit(own, theirs))
            })
            .map(|other| title(other, cx))
    }

    /// [`Self::rows`] without the mentions, which reads no workspace: for a
    /// workspace that is itself being updated.
    pub(crate) fn list(&self, cx: &App) -> Vec<ProfileRow> {
        let settings = cx.try_global::<SettingsGlobal>().map(|g| &g.0);
        let shown = self.table().shown();
        let waits = self.waits(cx);
        let mut rows: Vec<ProfileRow> = self
            .names
            .iter()
            .filter_map(|name| {
                let p = self.names.of(name)?;
                let state = match self.table().phase(p) {
                    Phase::Active if shown == Some(p) => ProfileState::Shown,
                    Phase::Active => ProfileState::Background,
                    Phase::Stopping => ProfileState::Stopping,
                    Phase::Inactive => waits
                        .filter(|(waiting, _)| *waiting == p)
                        .map_or(ProfileState::Inactive, |(_, wait)| {
                            ProfileState::Waiting(wait)
                        }),
                };
                Some(ProfileRow {
                    number: p.raw(),
                    name: name.clone(),
                    title: title(name, cx),
                    state,
                    accounts: settings.map_or(0, |settings| {
                        settings
                            .accounts()
                            .filter(|(_, info)| info.profile == *name)
                            .count()
                    }),
                    mentions: None,
                    shares_address_with: matches!(
                        state,
                        ProfileState::Inactive | ProfileState::Waiting(_)
                    )
                    .then(|| self.shares_address(name, cx))
                    .flatten(),
                    work: self.doing.as_ref().and_then(|doing| doing.to(p)),
                })
            })
            .collect();
        rows.sort_by(|a, b| {
            (a.number != 0, a.title.to_lowercase(), &a.name).cmp(&(
                b.number != 0,
                b.title.to_lowercase(),
                &b.name,
            ))
        });
        rows
    }

    /// Reads again where servers see each profile's accounts come from.
    fn read_exits(&mut self, cx: &App) {
        if let Some(manager) = cx.try_global::<AccountsGlobal>() {
            self.exits = manager.0.exits();
        }
    }

    /// Opens the switcher (`profile::OpenSwitcher`), or closes it when it is
    /// open already.
    fn toggle_switcher(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match &self.switcher {
            Some(open) if !open.read(cx).resting() => self.close_switcher(window, cx),
            Some(_) => {}
            None => self.ask(Asking::Which, window, cx),
        }
    }

    /// What the window shows, as the wish for the list of profiles asks.
    fn showing(&self, cx: &App) -> Showing {
        match &self.switcher {
            None => Showing::Profile,
            Some(open) => {
                let open = open.read(cx);
                match open.asking() {
                    Asking::Which => Showing::List {
                        fills: open.resting(),
                    },
                    _ => Showing::Question,
                }
            }
        }
    }

    /// Whether the next start, after a lock, is to begin at the list of
    /// profiles again ([`Outside::awaits_choice`]).
    pub(crate) fn awaits_choice(&self, cx: &App) -> bool {
        self.outside.read(cx).awaits_choice()
    }

    /// Brings the window to the front with the list of profiles
    /// (`profile::Choose`, D1340). Nothing is connected or disconnected.
    fn come_to_choose(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        window.activate_window();
        let done = on_wish(self.showing(cx));
        if self.table().shown().is_none() {
            self.outside
                .update(cx, |outside, _| outside.awaits_profile());
        }
        outside::log_wish(done);
        match done {
            OnWish::Opens => self.ask(Asking::Which, window, cx),
            // A stage is not there before its window is.
            OnWish::Stays | OnWish::Waits => {}
        }
    }

    /// Opens the switcher to ask for `asking`.
    fn ask(&mut self, asking: Asking, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.read_exits(cx);
        let resting = self.table().shown().is_none();
        if self.switcher.is_none() {
            self.back = window.focused(cx).filter(|_| !resting);
        }
        let rows = (self.rows(cx), self.leaving.clone());
        let workspace = self.workspace().clone();
        workspace.update(cx, |ws, _| ws.cover(true));
        let tokens = workspace.read(cx).tokens();
        let stage = cx.entity().downgrade();
        let switcher = cx.new(|cx| Switcher::new(stage, asking, resting, rows, tokens, window, cx));
        switcher.update(cx, |switcher, cx| switcher.focus(window, cx));
        self.switcher = Some(switcher);
        self.switches += 1;
        cx.notify();
    }

    /// Closes the switcher because the mouse was pressed outside it.
    fn press_away(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.close_switcher(window, cx);
        self.pressed_shut = true;
    }

    /// Whether the press that a click ends closed the switcher.
    pub(crate) const fn pressed_shut(&self) -> bool {
        self.pressed_shut
    }

    /// Closes the switcher and gives the focus back.
    pub(crate) fn close_switcher(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.table().shown().is_none() || self.switcher.take().is_none() {
            return;
        }
        self.switches += 1;
        self.drop_question();
        let workspace = self.workspace().clone();
        workspace.update(cx, |ws, _| ws.cover(false));
        match self.back.take() {
            Some(back) => window.focus(&back, cx),
            None => workspace.update(cx, |ws, cx| ws.give_focus(window, cx)),
        }
        // The question about a link may have had the keys before it.
        self.cover(window, cx);
        cx.notify();
    }

    /// Says `text`, a refusal, in the switcher while it is open, and in the
    /// status line of what is shown.
    pub(crate) fn say(&self, text: impl Into<SharedString>, cx: &mut App) {
        self.tell(text.into(), false, cx);
    }

    /// As [`Stage::say`], with whether the text says that something
    /// `failed`, which stands in the status line until it is dismissed.
    pub(crate) fn tell(&self, text: SharedString, failed: bool, cx: &mut App) {
        if let Some(switcher) = &self.switcher {
            let why = text.strip_prefix("Refused: ");
            let bad = failed || why.is_some();
            let says = sentence(why.unwrap_or(&text));
            switcher.update(cx, |switcher, cx| switcher.answer(says.into(), bad, cx));
        }
        self.workspace()
            .clone()
            .update(cx, |ws, cx| ws.stage_says(text, failed, cx));
    }

    /// Shows profile `name`, activating it if it is not active
    /// (`profile::Switch`).
    pub fn show(&mut self, name: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.show_after(name, &[], window, cx);
    }

    /// Shows profile `name`, activating it if it is not active. The user
    /// agreed to disconnect those of `agreed` for it, where they are in its
    /// way (D596); where others are, asks.
    fn show_after(
        &mut self,
        name: &str,
        agreed: &[String],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(p) = self.known(name, cx) else {
            self.say("Refused: there is no such profile", cx);
            return;
        };
        if self.quitting {
            return;
        }
        let settings = match self.settings_to_connect(p, name, cx) {
            Ok(settings) => settings,
            Err(why) => return self.say(why, cx),
        };
        let Some((agreed, draw)) = self.draws(agreed, cx) else {
            return self.say("Refused: the system gave no random number", cx);
        };
        self.asked = None;
        let leaving = self.workspace().clone();
        let now = self.now_ms(cx);
        match self.connections.ask(p, &agreed, draw, now) {
            AskStep::Already => self.close_switcher(window, cx),
            AskStep::Refused => {
                self.say("Refused: the profile is still disconnecting", cx);
            }
            AskStep::Switched => self.change(&leaving, window, cx),
            AskStep::Started { ends } => {
                self.start(p, name, settings, Some(&leaving), window, cx);
                self.say_ended(ends, cx);
            }
            AskStep::Ask(others) => self.ask_to_part(p, &others, window, cx),
            AskStep::Waits { disconnect, ends } => {
                self.close_switcher(window, cx);
                self.wait_for(p, disconnect, ends, window, cx);
            }
        }
        cx.notify();
    }

    /// The settings that `p`, called `name`, would be connected with, none
    /// where it is connected already, or why it cannot be. Whether its accounts may be
    /// built at all is settled before the table changes.
    fn settings_to_connect(
        &self,
        p: ProfileRef,
        name: &str,
        cx: &App,
    ) -> Result<Option<ProfileSettings>, String> {
        if self.table().phase(p) != Phase::Inactive {
            return Ok(None);
        }
        if !self.work.may_start_or_stop() {
            return Err(self.at_work().to_owned());
        }
        profile_settings(name, cx)
            .map_err(|why| format!("Refused: the profile was not connected. {why}"))
    }

    /// Gives `p`, which was just connected, its workspace and accounts. It is
    /// in the window now in the place of `leaving`, or behind what is there.
    fn start(
        &mut self,
        p: ProfileRef,
        name: &str,
        settings: Option<ProfileSettings>,
        leaving: Option<&Entity<Workspace>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let seat = Seat {
            stage: Some(cx.entity().downgrade()),
            profile: (name != DEFAULT_PROFILE).then(|| name.to_owned()),
            number: p.raw(),
            resting: false,
            windows: Rc::clone(&self.windows),
            touched: self.idle.last_touch(),
        };
        let workspace = cx.new(|cx| Workspace::seated(seat, window, cx));
        self.seat(p, &workspace, window, cx);
        if let Some(leaving) = leaving {
            self.change(leaving, window, cx);
        }
        let listing = activate(name, settings, cx);
        self.restore(p, &workspace, listing, cx);
    }

    /// The number of profile `name`, which may have been made since the last
    /// look: by the switcher, or on disk.
    fn known(&mut self, name: &str, cx: &App) -> Option<ProfileRef> {
        self.names.of(name).or_else(|| {
            let met = cx
                .try_global::<SettingsGlobal>()
                .is_some_and(|g| g.0.profiles().iter().any(|p| p == name))
                .then(|| self.names.meet(name))
                .flatten();
            // A group may name it already.
            if met.is_some() {
                self.regroup(cx);
            }
            met
        })
    }

    /// Hands a new workspace its profile's saved layout and accounts.
    fn restore(
        &mut self,
        p: ProfileRef,
        workspace: &Entity<Workspace>,
        listing: Option<Listing>,
        cx: &mut Context<'_, Self>,
    ) {
        let name = self.names.name(p).map(str::to_owned);
        let entry = name.as_deref().filter(|name| *name != DEFAULT_PROFILE);
        let geometry = self.windows.borrow().geometry(entry);
        let tracks = self.tracks;
        workspace.update(cx, |ws, _| ws.window_opened(geometry, tracks));
        // Without an account manager, as in tests, there is nothing to
        // restore from.
        if let Some(listing) = listing {
            let read = self.layouts();
            workspace.update(cx, |ws, cx| ws.restore_accounts(listing, read, cx));
        }
    }

    /// The windows' file for the next profile to restore from. The first one
    /// takes it as it was read, so that a file that does not parse is set
    /// aside; the later ones take what the process holds of it. Nothing may
    /// be written over a file that could not be read, whichever profile
    /// asks.
    pub(crate) fn layouts(&mut self) -> WindowsRead {
        match self.read.take() {
            Some(WindowsRead::Failed) => {
                self.read = Some(WindowsRead::Failed);
                WindowsRead::Failed
            }
            Some(WindowsRead::NoRegistry) => {
                self.read = Some(WindowsRead::NoRegistry);
                WindowsRead::NoRegistry
            }
            Some(read) => read,
            None => self
                .windows
                .borrow()
                .bytes()
                .map_or(WindowsRead::Failed, |bytes| WindowsRead::Read(bytes.into())),
        }
    }

    /// Puts the workspace the table now shows in the window, in the place of
    /// `leaving`.
    fn change(
        &mut self,
        leaving: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let entering = self.workspace().clone();
        self.outside
            .update(cx, |outside, _| outside.chosen_profile());
        let asked = self.outside.read(cx).has_keys(window);
        self.switches += 1;
        self.windows.borrow_mut().last = self
            .table()
            .shown()
            .and_then(|p| self.names.name(p))
            .map_or(LastShown::Nobody, |name| {
                LastShown::Profile(name.to_owned())
            });
        // Before anything of the one entered is drawn, the window is hidden
        // from capture unless both profiles allow it (PF-16). Hidden still
        // from the switch before, the window shows a frame of a profile that
        // does not.
        let hide = profiles::hide_while_switching(
            self.hidden_since.is_some() || leaving.read(cx).capture_excluded(cx),
            entering.read(cx).capture_excluded(cx),
        );
        if hide {
            let _hidden = capture::apply(window, true);
        }
        self.hidden_since = hide.then_some(self.switches);
        leaving.update(cx, |ws, cx| ws.step_back(window, cx));
        self.switcher = None;
        self.back = None;
        entering.update(cx, |ws, cx| ws.come_forward(window, cx));
        self.tell_accounts(cx);
        if self.table().shown().is_none() {
            self.ask(Asking::Which, window, cx);
        }
        if asked {
            self.outside
                .update(cx, |outside, cx| outside.keep_keys(window, cx));
            self.cover(window, cx);
        }
        // The entered profile's own answer stands once a frame of it has been
        // drawn over the last of the other's: at the start of the frame after.
        if hide {
            let stage = cx.entity().downgrade();
            let since = self.hidden_since;
            window.on_next_frame(move |window, _| {
                window.on_next_frame(move |window, cx| {
                    let _gone = stage.update(cx, |stage, cx| stage.settle(since, window, cx));
                });
            });
        } else {
            entering.update(cx, |ws, cx| ws.apply_capture(window, cx));
        }
        cx.notify();
    }

    /// Whether the window is hidden from capture for a switch.
    pub(crate) const fn hides(&self) -> bool {
        self.hidden_since.is_some()
    }

    /// Lets the shown profile say again whether the window may be captured,
    /// unless another switch has hidden it since.
    fn settle(&mut self, since: Option<u64>, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.hidden_since == since {
            self.hidden_since = None;
            self.workspace()
                .clone()
                .update(cx, |ws, cx| ws.apply_capture(window, cx));
        }
    }

    /// Whether `what` may go on although `workspace` may still be sending:
    /// nothing is being sent, or it was asked for just before.
    fn may_stop(&mut self, what: Stopping, workspace: &Entity<Workspace>, cx: &App) -> bool {
        let now = cx.background_executor().now();
        let again = self
            .asked
            .take()
            .is_some_and(|asked| asked.what == what && now - asked.at <= ASKED_FOR);
        let may = again || workspace.read(cx).busy_and_data_revision().0 == 0;
        if !may {
            self.asked = Some(Asked { what, at: now });
        }
        may
    }

    /// Disconnects profile `name` (`profile::Unload`): its accounts stop,
    /// those its settings spread after their own delay, and the profile shown
    /// before it is shown if it was the one in the window. Refused while a
    /// login or a removal of it runs, whose account would outlive it, and the
    /// first time while something is still being sent. One that waits to be
    /// connected does not wait any more.
    pub fn unload(&mut self, name: &str, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(p) = self.names.of(name)
            && self.connections.leave(p)
        {
            let title = title(name, cx);
            self.tell(format!("{title} is not connected").into(), false, cx);
            return cx.notify();
        }
        if let Err(why) = self.disconnect(name, window, cx) {
            self.say(format!("Refused: {why}"), cx);
        }
    }

    /// Disconnects profile `name`, or says why not.
    fn disconnect(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), &'static str> {
        let (p, workspace) = self
            .names
            .of(name)
            .and_then(|p| Some((p, self.seats.get(&p.raw())?.clone())))
            .filter(|(p, _)| self.table().phase(*p) == Phase::Active)
            .ok_or("the profile is not connected")?;
        if workspace.read(cx).changes_accounts() {
            return Err("an account of the profile is still being added, read or removed");
        }
        if !self.work.may_start_or_stop() {
            return Err(self.at_work().trim_start_matches("Refused: "));
        }
        if !self.may_stop(Stopping::Profile(p), &workspace, cx) {
            return Err("the profile is still sending something. Disconnect it again to stop it");
        }
        let _asked_to = self.stop(p, &workspace, window, cx);
        Ok(())
    }

    /// Stops the accounts of profile `p`, whose workspace is `workspace`,
    /// after what may keep it was asked. Its end is reported to the work
    /// that waits for it. Answers whether they were asked to stop.
    fn stop(
        &mut self,
        p: ProfileRef,
        workspace: &Entity<Workspace>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(name) = self.names.name(p).map(str::to_owned) else {
            return false;
        };
        // Settings that cannot be read stop nobody late.
        let inputs = profile_settings(&name, cx)
            .ok()
            .flatten()
            .map_or_default(|settings| settings.restore);
        let leaving = self.workspace().clone();
        let UnloadStep::Stop { shown_changes, .. } = self.connections.unload(p) else {
            return false;
        };
        if shown_changes {
            self.change(&leaving, window, cx);
        }
        self.count_unread(window, cx);
        let accounts = workspace.update(cx, Workspace::retire);
        let ended = if let Some(manager) = cx.try_global::<AccountsGlobal>() {
            manager
                .0
                .deactivate(&name, accounts, &inputs, Box::new(random_seed))
        } else {
            stop_apart(accounts, (), cx)
        };
        cx.spawn_in(window, async move |this, cx| {
            let _ended = ended.await;
            let _gone = this.update_in(cx, |this, window, cx| {
                this.stopped(p, cx);
                this.rested(p, window, cx);
                this.look_at_wait(window, cx);
            });
        })
        .detach();
        cx.notify();
        true
    }

    /// Takes the report that every account of `p` has ended: its workspace
    /// goes, and it may be activated again.
    fn stopped(&mut self, p: ProfileRef, cx: &mut Context<'_, Self>) {
        let now = self.now_ms(cx);
        if !self.connections.stopped(p, now) {
            return;
        }
        self.counting.remove(&p.raw());
        if let Some(workspace) = self.seats.remove(&p.raw()) {
            let ws = workspace.read(cx);
            self.gone.revision += ws.revision();
            self.gone.frames += ws.frames();
            self.gone.data_revision += ws.busy_and_data_revision().1 + 1;
        }
        cx.notify();
    }

    /// Shows the next or the previous active profile in the switcher's order
    /// (PF-6), activating none.
    pub fn step(&mut self, forward: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let order: Vec<ProfileRef> = self
            .rows(cx)
            .iter()
            .map(|row| ProfileRef::new(row.number))
            .collect();
        let next = self
            .table()
            .neighbour(&order, forward)
            .and_then(|p| self.names.name(p))
            .map(str::to_owned);
        match next {
            Some(name) => self.show(&name, window, cx),
            None => self.say("Refused: no other profile is connected", cx),
        }
    }

    /// Opens what notification `id` of `workspace` names, showing its profile
    /// first.
    pub(crate) fn open_notified(
        &mut self,
        workspace: &Entity<Workspace>,
        id: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let name = self
            .seats
            .iter()
            .find(|(_, ws)| *ws == workspace)
            .and_then(|(raw, _)| self.names.name(ProfileRef::new(*raw)))
            .map(str::to_owned);
        if let Some(name) = name {
            self.show(&name, window, cx);
        }
        if self.workspace() == workspace {
            workspace.update(cx, |ws, cx| ws.open_notified(Some(id), window, cx));
        }
    }

    /// A workspace wrote a setting, which it has read again itself: the
    /// others read theirs, since the setting may be one of every profile's.
    pub(crate) fn settings_written(&mut self, by: &Entity<Workspace>, cx: &mut Context<'_, Self>) {
        for ws in self.workspaces().filter(|ws| *ws != by) {
            ws.update(cx, Workspace::settings_written_elsewhere);
        }
        cx.notify();
    }

    /// The names taken for a new profile: every profile known, whatever has a
    /// settings directory, and every one with a saved layout.
    fn taken(&self, cx: &App) -> Vec<Vec<u8>> {
        let mut taken: Vec<String> = self.names.iter().cloned().collect();
        if let Some(settings) = cx.try_global::<SettingsGlobal>() {
            taken.extend(settings.0.profiles());
            taken.extend(settings.0.profile_entries());
        }
        taken.extend(self.windows.borrow().profiles());
        taken
            .into_iter()
            .map(|name| name.to_ascii_lowercase().into_bytes())
            .collect()
    }

    /// The name a profile called `label` gets: the core's (PF-14); none when
    /// it finds none that is free.
    pub(crate) fn name_for(&self, label: &str, cx: &App) -> Option<String> {
        let label: Vec<char> = label.chars().collect();
        profiles::profile_name(&label, &self.taken(cx))
            .and_then(|name| String::from_utf8(name).ok())
    }

    /// Makes a profile called `label` and shows it (`profile::Create`); with
    /// no label, asks for one. Its settings file holds the label, and it has
    /// no account yet.
    pub fn create(&mut self, label: Option<&str>, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(label) = label else {
            return self.ask(Asking::NewLabel, window, cx);
        };
        match self.make(label, cx) {
            Ok(name) => self.show(&name, window, cx),
            Err(why) => self.say(why, cx),
        }
    }

    /// Makes a profile called `label` and answers its name, or why not.
    fn make(&self, label: &str, cx: &mut App) -> Result<String, String> {
        let label = label.trim();
        if label.is_empty() {
            return Err("Refused: a profile needs a name".to_owned());
        }
        if self
            .names
            .iter()
            .any(|name| title(name, cx).to_lowercase() == label.to_lowercase())
        {
            return Err("Refused: there is a profile of that name".to_owned());
        }
        let Some(name) = self.name_for(label, cx) else {
            return Err("Refused: no more profiles of that name can be made".to_owned());
        };
        write_label(&name, Some(label), cx)
            .map_err(|why| format!("Refused: the profile was not made: {why}"))?;
        Ok(name)
    }

    /// Moves account `account` of the profile shown to profile `to`, or to a
    /// new one called `new` (`profile::MoveAccount`, D242); with neither,
    /// asks which. Its panels close, its actor ends, the registry is written,
    /// and only then does it start in the other profile, if that one is
    /// connected. Refused as disconnecting a profile is.
    pub fn move_account(
        &mut self,
        ask: &profile::MoveAccount,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let workspace = self.workspace().clone();
        let Some((from, index)) = self
            .table()
            .shown()
            .zip(workspace.read(cx).account_to_move(ask.account))
        else {
            return self.say("Refused: there is no such account", cx);
        };
        if !self.work.may_start_or_stop() {
            return self.say(self.at_work(), cx);
        }
        if workspace.read(cx).changes_accounts() {
            return self.say(
                "Refused: an account of the profile is still being added, read or removed",
                cx,
            );
        }
        if ask.to.is_none() && ask.new.is_none() {
            let title = workspace.read(cx).account_title(index);
            let moving = Moving {
                account: index + 1,
                drawn: title.drawn,
                label: title.label,
            };
            self.close_switcher(window, cx);
            return self.ask(Asking::MoveTo(moving), window, cx);
        }
        // Before a profile is made for it, which asking again would refuse.
        if !self.may_stop(Stopping::Account(from, index), &workspace, cx) {
            return self.say(
                "Refused: the profile is still sending something. Move the account again to stop \
                 it",
                cx,
            );
        }
        let to = match (&ask.to, &ask.new) {
            (Some(name), _) => name.clone(),
            (None, label) => match self.make(label.as_deref().unwrap_or_default(), cx) {
                Ok(name) => name,
                Err(why) => return self.say(why, cx),
            },
        };
        let Some(p) = self.known(&to, cx) else {
            return self.say("Refused: there is no such profile", cx);
        };
        let ticket = match self
            .work
            .begin_move(self.connections.table(), from, p, false)
        {
            Ok(ticket) => ticket,
            Err(WorkRefusal::Busy) => return self.say(self.at_work(), cx),
            Err(_refused) => {
                return self.say(
                    "Refused: the account is in that profile, or the profile is still \
                     disconnecting",
                    cx,
                );
            }
        };
        self.doing = Some(Doing::Move);
        self.close_switcher(window, cx);
        let Some((handle, network)) =
            workspace.update(cx, |ws, cx| ws.part_with(index, window, cx))
        else {
            let _not_moved = self
                .work
                .done(self.connections.table(), ticket, StepEnd::Failed);
            self.doing = None;
            return self.say("Refused: the account's panels could not be closed", cx);
        };
        self.waiting = Some(ticket);
        let acct = handle.acct();
        let moved = if let Some(manager) = cx.try_global::<AccountsGlobal>() {
            manager.0.move_account(handle, &to)
        } else {
            stop_apart(vec![handle], true, cx)
        };
        cx.spawn_in(window, async move |this, cx| {
            let ok = moved.await.unwrap_or(false);
            let _gone = this.update_in(cx, |this, window, cx| {
                this.moved(acct, network, if ok { p } else { from }, ok, cx);
                // A profile that fell due meanwhile was held back.
                this.look_at_wait(window, cx);
            });
        })
        .detach();
        cx.notify();
    }

    /// As if the move of `acct` had ended with it in profile `name`.
    #[cfg(test)]
    pub(crate) fn end_move(
        &mut self,
        acct: AcctId,
        name: &str,
        ok: bool,
        cx: &mut Context<'_, Self>,
    ) {
        let home = self.names.of(name).expect("the profile is known");
        self.moved(acct, NetworkPolicy::Direct, home, ok, cx);
    }

    /// The account has ended and belongs to `home`, the profile it was to
    /// move to if `ok`: it starts there if that one is connected.
    fn moved(
        &mut self,
        acct: AcctId,
        network: NetworkPolicy,
        home: ProfileRef,
        ok: bool,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ticket) = self.waiting.take() {
            let end = if ok {
                StepEnd::Done { left: 0 }
            } else {
                StepEnd::Failed
            };
            let _moved_or_not = self.work.done(self.connections.table(), ticket, end);
            self.doing = None;
        }
        let Some(name) = self.names.name(home).map(str::to_owned) else {
            return;
        };
        if cx.has_global::<SettingsGlobal>() {
            let info = AccountInfo {
                profile: name.clone(),
                network,
            };
            cx.update_global::<SettingsGlobal, _>(|g, _| {
                g.0.set_account(&acct.to_string(), info);
            });
        }
        if self.quitting {
            return;
        }
        if ok {
            // Its panels go from the layouts of the profile it left once it
            // has left (D480); a start does the same for one that was not
            // open.
            let left = self.seats.iter().filter(|(seat, _)| **seat != home.raw());
            let left: Vec<_> = left.map(|(_, workspace)| workspace.clone()).collect();
            for workspace in left {
                workspace.update(cx, |ws, cx| ws.drop_layout_account(&acct.to_string(), cx));
            }
        }
        let connected = self.table().phase(home) == Phase::Active;
        let title = title(&name, cx);
        let mut failed = !ok;
        let mut says = match (ok, connected) {
            (true, true) => format!("Moved to {title}"),
            (true, false) => format!("Moved to {title}. It connects when that profile does"),
            (false, _) => {
                "The account was not moved: the list of accounts could not be written".to_owned()
            }
        };
        if let Err(why) = self.start_moved(acct, home, cx) {
            says = format!("{says}, and not connected. {why}");
            failed = true;
        }
        self.read_exits(cx);
        self.tell(says.into(), failed, cx);
        cx.notify();
    }

    /// Starts `acct`, which was put in profile `home`, if that one is
    /// connected. An error says why its settings could not be read.
    fn start_moved(
        &self,
        acct: AcctId,
        home: ProfileRef,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), String> {
        let name = self.names.name(home).map(str::to_owned);
        let seat = self.seats.get(&home.raw()).cloned();
        let Some((name, seat)) = name
            .zip(seat)
            .filter(|_| self.table().phase(home) == Phase::Active)
        else {
            return Ok(());
        };
        let inputs = profile_settings(&name, cx)?.map_or_default(|s| s.restore);
        if let Some(manager) = cx.try_global::<AccountsGlobal>().map(|g| Arc::clone(&g.0)) {
            let listing = manager.start_moved(acct, &name, inputs, Box::new(random_seed));
            seat.update(cx, |ws, cx| ws.take_listing(listing, None, cx));
        }
        Ok(())
    }

    /// The profile an action names, or the one shown when it names none.
    fn named(&self, name: Option<&str>) -> Option<String> {
        match name {
            Some(name) => self.names.of(name).and_then(|p| self.names.name(p)),
            None => self.table().shown().and_then(|p| self.names.name(p)),
        }
        .map(str::to_owned)
    }

    /// Why [`Self::named`] found none.
    const fn not_named(name: Option<&str>) -> &'static str {
        match name {
            Some(_) => "Refused: there is no such profile",
            None => "Refused: no profile is connected",
        }
    }

    /// The switcher, for the snapshot: what it asks for, and the number of
    /// the profile selected in it.
    pub fn switcher(&self, cx: &App) -> Option<(&'static str, Option<u32>)> {
        let switcher = self.switcher.as_ref()?.read(cx);
        let asking = match switcher.asking() {
            Asking::Which => "profile",
            Asking::NewLabel => "new_label",
            Asking::LabelOf(_) => "label",
            Asking::MoveTo(_) => "move_to",
            Asking::NewFor(_) => "new_for",
            Asking::Delete(_) => "delete",
            Asking::Fate(..) => "fate",
            Asking::Part(_) => "disconnect",
            Asking::Now(_) => "connect_now",
        };
        Some((asking, switcher.selected()))
    }

    /// The window's frame was asked to close; true lets it. With one profile
    /// the layout is saved and the platform decides whether that ends kyubi;
    /// with several, closing the window quits, each at its own moment.
    fn closing(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        if self.seats.len() > 1 {
            self.quit(window, cx);
        } else if !self.quitting && text_edit::any(cx) {
            // As in `quit`, the last saves of texts come first.
            let texts = text_edit::end_all(cx);
            cx.spawn_in(window, async move |this, cx| {
                texts.await;
                // Else the window is gone already.
                let _closed = this.update_in(cx, |this, window, cx| {
                    this.save_at_close(window, cx);
                    window.remove_window();
                });
            })
            .detach();
        } else if !self.quitting {
            self.save_at_close(window, cx);
        }
        // While texts end the window stays, and is closed after them. On
        // most systems the last window takes the process with it.
        !text_edit::any(cx)
    }

    fn save_at_close(&self, window: &Window, cx: &mut Context<'_, Self>) {
        let shown = self.workspace().clone();
        shown.update(cx, |ws, cx| {
            ws.see_window(window, cx);
            ws.save_at_close(cx);
        });
    }

    /// Whether a quit has begun.
    pub(crate) fn is_quitting(&self) -> bool {
        self.quitting
    }

    /// Quits kyubi (`app::Quit`, or the window's close button). The layouts
    /// are saved, the window closes, and each profile that runs stops at its
    /// own moment, all its accounts together (PF-10, D240); the process ends
    /// when the last has. A lone profile stops at once.
    pub fn quit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if std::mem::replace(&mut self.quitting, true) {
            return;
        }
        self.outside.update(cx, Outside::stop);
        if let Some(manager) = cx.try_global::<AccountsGlobal>() {
            manager.0.close();
        }
        if !text_edit::any(cx) {
            self.quit_now(window, cx);
            return;
        }
        // The last saves of texts are taken before the accounts stop (D622).
        let texts = text_edit::end_all(cx);
        cx.spawn_in(window, async move |this, cx| {
            texts.await;
            if this.update_in(cx, Self::quit_now).is_err() {
                // Without its window: through the app, which is still there.
                AsyncApp::update(cx, |cx| cx.quit());
            }
        })
        .detach();
    }

    fn quit_now(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let shown = self.workspace().clone();
        shown.update(cx, |ws, cx| ws.see_window(window, cx));
        let mut saves = Vec::new();
        for ws in self.seats.values() {
            saves.extend(ws.update(cx, |ws, cx| {
                ws.cut_tasks(cx);
                ws.save_now(cx)
            }));
            saves.extend(ws.update(cx, Workspace::save_drafts_now));
        }
        if self.seats.len() <= 1 {
            // The app's own quit waits for the save (`Workspace`,
            // `save_at_quit`), and there is no other profile to keep apart.
            cx.quit();
            return;
        }
        let mut draws = Vec::with_capacity(self.seats.len());
        for raw in self.seats.keys() {
            draws.push(ProfileDraw {
                profile: ProfileRef::new(*raw),
                // Without a seed they stop together, which nothing here can
                // mend: a quit is never refused.
                seed: (self.seeds)().unwrap_or(0),
            });
        }
        let steps = profiles::quit_schedule(&draws);
        let mut stops = Vec::with_capacity(steps.len());
        for step in steps {
            let Some(ws) = self.seats.get(&step.profile.raw()).cloned() else {
                continue;
            };
            let timer = cx
                .background_executor()
                .timer(Duration::from_millis(u64::from(step.at)));
            stops.push(cx.spawn(async move |_, cx| {
                timer.await;
                // The accounts there are by then: a listing or a login may
                // have been on its way.
                let accounts = ws.read_with(cx, |ws, _| ws.account_handles());
                stop_together(accounts).await;
            }));
        }
        // The last window's close must not end the process while profiles
        // are still stopping.
        cx.set_quit_mode(QuitMode::Explicit);
        let limit = Duration::from_millis(u64::from(profiles::QUIT_TOTAL_MS)) + QUIT_GRACE;
        let late = cx.background_executor().timer(limit);
        cx.spawn(async move |_, cx| {
            late.await;
            cx.update(|cx| cx.quit());
        })
        .detach();
        // The workspaces hold their accounts' handles, and an account whose
        // handles are gone may end by itself: the stage outlives its window
        // until the last profile has stopped.
        let stage = cx.entity();
        cx.spawn(async move |_, cx| {
            for save in saves {
                let _saved = save.await;
            }
            for stop in stops {
                stop.await;
            }
            drop(stage);
            cx.update(|cx| cx.quit());
        })
        .detach();
        window.defer(cx, |window, _| window.remove_window());
    }
}

/// Activates profile `name` in the account manager with `settings`: its
/// accounts are read and started (D134).
fn activate(name: &str, settings: Option<ProfileSettings>, cx: &App) -> Option<Listing> {
    let manager = Arc::clone(&cx.try_global::<AccountsGlobal>()?.0);
    let restore = settings.map_or_default(|settings| {
        manager.set_profile(name, settings.client);
        settings.restore
    });
    Some(manager.activate(name, restore))
}

/// Stops `accounts` without an account manager, as in tests, where they are
/// the window's own, and answers `then` once the last has ended.
fn stop_apart<T: Send + 'static>(
    accounts: Vec<Arc<dyn AccountHandle>>,
    then: T,
    cx: &App,
) -> oneshot::Receiver<T> {
    let (done, ended) = oneshot::channel();
    let stop = stop_together(accounts);
    cx.background_executor()
        .spawn(async move {
            stop.await;
            let _gone = done.send(then);
        })
        .detach();
    ended
}

/// Stops every one of `accounts` at once: all are asked first, and only
/// then waited for. One whose actor is gone has stopped.
async fn stop_together(accounts: Vec<Arc<dyn AccountHandle>>) {
    let mut ended = Vec::with_capacity(accounts.len());
    for account in &accounts {
        let (done, stopped) = oneshot::channel();
        let _sent = account.command(Command::Stop { done });
        ended.push(stopped);
    }
    for stopped in ended {
        let _answered_or_gone = stopped.await;
    }
}

/// Writes `label` as what profile `name` is called, in its own settings
/// file, or takes it out.
fn write_label(name: &str, label: Option<&str>, cx: &mut App) -> Result<(), String> {
    if !cx.has_global::<SettingsGlobal>() {
        return Err("no settings are loaded".to_owned());
    }
    let edit = Edit {
        target: Target::Profile(name.to_owned()),
        condition: None,
        key: LABEL.to_owned(),
        op: label.map_or(EditOp::Remove, |label| EditOp::Set(label.into())),
    };
    cx.update_global::<SettingsGlobal, _>(|settings, _| settings.0.write(&edit))
        .map_err(|why| why.to_string())
}

impl Render for Stage {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let resting = self.table().shown().is_none();
        let ground = gpui_component::Theme::global(cx).background;
        div()
            .relative()
            .size_full()
            // Without a workspace nothing else paints a ground where the
            // window is see-through.
            .when(resting, |d| d.bg(ground))
            // Each workspace hears every key that goes down, one that is not
            // shown too, and must hear it let go, also in the switcher.
            .capture_key_up(cx.listener(|this, event: &gpui::KeyUpEvent, _, cx| {
                for workspace in this.workspaces() {
                    workspace.read(cx).key_released(&event.keystroke);
                }
            }))
            .on_modifiers_changed(cx.listener(|this, _: &gpui::ModifiersChangedEvent, _, cx| {
                for workspace in this.workspaces() {
                    workspace.read(cx).key_modifiers_changed();
                }
            }))
            .on_action(cx.listener(|this, a: &link::FromOutside, w, cx| {
                this.outside.update(cx, |o, cx| o.given(&a.uri, w, cx));
            }))
            .on_action(cx.listener(|this, _: &link_question::GoTo, w, cx| {
                this.outside.update(cx, |o, cx| o.go_to(w, cx));
            }))
            .on_action(cx.listener(|this, _: &link_question::Next, w, cx| {
                this.outside.update(cx, |o, cx| o.step(true, w, cx));
            }))
            .on_action(cx.listener(|this, _: &link_question::Prev, w, cx| {
                this.outside.update(cx, |o, cx| o.step(false, w, cx));
            }))
            .on_action(cx.listener(|this, _: &link_question::Confirm, w, cx| {
                this.outside.update(cx, |o, cx| o.confirm(w, cx));
            }))
            .on_action(cx.listener(|this, _: &link_question::Dismiss, w, cx| {
                this.outside.update(cx, |o, cx| o.dismiss(w, cx));
            }))
            .on_action(cx.listener(|this, _: &link_question::ScrollDown, _, cx| {
                this.outside.update(cx, |o, cx| o.scroll(true, cx));
            }))
            .on_action(cx.listener(|this, _: &link_question::ScrollUp, _, cx| {
                this.outside.update(cx, |o, cx| o.scroll(false, cx));
            }))
            .on_action(cx.listener(|this, _: &profile::OpenSwitcher, w, cx| {
                this.toggle_switcher(w, cx);
            }))
            .on_action(cx.listener(|this, _: &profile::Choose, w, cx| this.come_to_choose(w, cx)))
            .on_action(cx.listener(|this, a: &profile::Switch, w, cx| {
                this.show_after(&a.name, &a.disconnect, w, cx);
            }))
            .on_action(cx.listener(|this, a: &profile::ConnectNow, w, cx| {
                this.connect_now(a.name.as_deref(), a.agreed, w, cx);
            }))
            .on_action(cx.listener(|this, _: &profile::Next, w, cx| this.step(true, w, cx)))
            .on_action(cx.listener(|this, _: &profile::Previous, w, cx| {
                this.step(false, w, cx);
            }))
            .on_action(cx.listener(|this, a: &profile::Unload, w, cx| {
                match this.named(a.name.as_deref()) {
                    Some(name) => this.unload(&name, w, cx),
                    None => this.say(Self::not_named(a.name.as_deref()), cx),
                }
            }))
            .on_action(cx.listener(|this, a: &profile::Create, w, cx| {
                this.create(a.label.as_deref(), w, cx);
            }))
            .on_action(cx.listener(|this, a: &profile::MoveAccount, w, cx| {
                this.move_account(a, w, cx);
            }))
            .on_action(cx.listener(|this, a: &profile::Rename, w, cx| {
                this.rename(a.name.as_deref(), a.label.as_deref(), w, cx);
            }))
            .on_action(cx.listener(|this, a: &profile::Delete, w, cx| {
                this.delete(a.name.as_deref(), w, cx);
            }))
            .on_action(cx.listener(|this, _: &actions::Quit, w, cx| this.quit(w, cx)))
            .on_action(cx.listener(|this, _: &actions::Escape, w, cx| {
                // What the workspace hears it answers itself.
                if this.switcher.is_some() {
                    let workspace = this.workspace().clone();
                    workspace.update(cx, |ws, cx| ws.press_escape(w, cx));
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(|this, _: &actions::Lock, w, cx| {
                let _said = this.lock_for(LockCause::Asked, w, cx);
            }))
            .on_action(cx.listener(|this, _: &passphrase::Set, w, cx| {
                this.move_keys(Again::Set, w, cx);
            }))
            .on_action(cx.listener(|this, _: &passphrase::Change, w, cx| {
                this.move_keys(Again::Change, w, cx);
            }))
            .on_action(cx.listener(|this, _: &passphrase::UseKeyring, w, cx| {
                this.move_keys(Again::UseKeyring, w, cx);
            }))
            // First, so that it hears of a press before the switcher does.
            .child(canvas(|_, _, _| (), {
                let stage = cx.entity().downgrade();
                let (moved, scrolled) = (self.idle.touch(), self.idle.touch());
                move |_, (), window, _| {
                    window.on_mouse_event(move |_: &MouseMoveEvent, _, _, _| moved());
                    window.on_mouse_event(move |_: &ScrollEvent, _, _, _| scrolled());
                    window.on_mouse_event(move |_: &MouseDownEvent, phase, _, cx| {
                        if phase.capture() {
                            let _gone = stage.update(cx, |stage, _| {
                                stage.pressed_shut = false;
                                stage.idle.touch()();
                            });
                        }
                    });
                }
            }))
            .child(self.workspace().clone())
            .children(self.switcher.clone().map(|switcher| {
                // The workspace's own keys that work in text, such as the
                // one that quits, work in the switcher too.
                let over = div()
                    .key_context("Workspace")
                    .absolute()
                    .top(scaled(SWITCHER_TOP));
                if resting {
                    over.left_0()
                        .right_0()
                        .bottom_0()
                        .flex()
                        .flex_row()
                        .items_start()
                        .justify_center()
                        .pt(spaced(48.))
                        .child(switcher)
                } else {
                    over.left(scaled(SWITCHER_LEFT)).child(switcher)
                }
            }))
            .children(self.outside.read(cx).shows().then(|| {
                div()
                    .key_context("Workspace")
                    .absolute()
                    .top(scaled(SWITCHER_TOP))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .child(self.outside.clone())
            }))
    }
}
