// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What saving and restoring a window's layout decides, over plain data
//! (D110;
//! [ui-and-keyboard.md, Persistence](../../../../docs/ui-and-keyboard.md#persistence)):
//! how a saved panel is loaded ([`classify`]), what an account's answer
//! does to a panel that waited for it ([`revive_plan`]), where saving
//! stands ([`saving_step`]) and whether a restore was as written
//! ([`as_written`]). Each is a synchronous function of its input with no
//! I/O, so that it can move into the verified core (D15, D18; TODO.md,
//! "Saved window layouts"); `session.rs` converts, calls them and carries
//! out what they answer.

use kyubi_core::layout::{PanelRole, SessionCase};

use super::timeline_view::THREADS;
use super::{
    focused, manage, members, person, room_info, search, source, space_browser, threads,
    verification,
};
use crate::views::ViewKind;

/// The view names a saved layout gives the panels that have no
/// [`ViewKind`] and no module of their own here.
pub(super) const TIMELINE_VIEW: &str = "timeline";
pub(super) const SPACE_BROWSER_VIEW: &str = "space_browser";
pub(super) const ROOM_SETTINGS_VIEW: &str = "room_settings";

/// A view whose panel shows one room or thread of one account, and that a
/// restore opens again once the account answers that it still has it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RoomView {
    /// A room's timeline.
    Timeline,
    /// A room's members.
    Members,
    /// What a room is set to.
    Manage,
    /// A search of a room's messages.
    Search,
    /// What a room is.
    RoomInfo,
    /// Who somebody in a room is.
    Person,
    /// A room's thread list.
    ThreadList,
    /// A thread.
    Thread,
    /// The settings editor of a room or a space.
    Settings,
    /// What a space holds, browsed as the account.
    SpaceBrowser,
}

impl RoomView {
    /// The view named `view`, if it is one.
    pub(super) fn of(view: &str) -> Option<Self> {
        [
            Self::Timeline,
            Self::Members,
            Self::Manage,
            Self::Search,
            Self::RoomInfo,
            Self::Person,
            Self::ThreadList,
            Self::Thread,
            Self::Settings,
            Self::SpaceBrowser,
        ]
        .into_iter()
        .find(|v| v.name() == view)
    }

    /// Its name in the file.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::Timeline => TIMELINE_VIEW,
            Self::Members => members::MEMBERS_VIEW,
            Self::Manage => manage::MANAGE_VIEW,
            Self::Search => search::SEARCH_VIEW,
            Self::RoomInfo => room_info::ROOM_INFO_VIEW,
            Self::Person => person::PERSON_VIEW,
            Self::ThreadList => threads::THREAD_LIST_VIEW,
            Self::Thread => threads::THREAD_VIEW,
            Self::Settings => ROOM_SETTINGS_VIEW,
            Self::SpaceBrowser => SPACE_BROWSER_VIEW,
        }
    }

    /// The role the core gives it.
    pub(super) fn role(self) -> PanelRole {
        match self {
            Self::Timeline | Self::Thread => PanelRole::Timeline,
            Self::Members
            | Self::Manage
            | Self::Search
            | Self::RoomInfo
            | Self::Person
            | Self::ThreadList
            | Self::SpaceBrowser => PanelRole::Navigation,
            Self::Settings => PanelRole::Other,
        }
    }

    /// The module it is shown by, only while that is on for its account.
    pub(super) fn needs(self) -> Option<&'static str> {
        match self {
            Self::Thread | Self::ThreadList => Some(THREADS),
            Self::SpaceBrowser => Some(space_browser::MODULE),
            _ => None,
        }
    }
}

/// The role the core gives a view this build has, and whether its context
/// names a room; none for a view it does not have.
pub(super) fn view_role(view: &str) -> Option<(PanelRole, bool)> {
    if let Some(v) = RoomView::of(view) {
        return Some((v.role(), true));
    }
    match view {
        focused::EVENT_VIEW => Some((PanelRole::Timeline, true)),
        source::SOURCE_VIEW => Some((PanelRole::Other, true)),
        super::several::SEVERAL_VIEW => Some((PanelRole::Navigation, false)),
        verification::VERIFICATION_VIEW => Some((PanelRole::Other, false)),
        name => ViewKind::from_name(name).map(|kind| {
            let facts = kind.facts();
            (facts.role, facts.per_room)
        }),
    }
}

/// Why a saved panel is kept as it was written instead of shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Held {
    /// Its view is not one this build has: a module compiled out, or a
    /// later kyubi's.
    UnknownView,
    /// It shows a room or thread its account has not yet said it still
    /// has: the account's actor has not answered, or cannot yet (paused,
    /// locked, starting, or its store not yet synced).
    Waiting,
    /// A thread panel or thread list whose account has the room, while the
    /// threads feature is not on for it.
    ThreadsOff,
    /// A space browser whose account has the space, while its server is not
    /// known to list a space's rooms. Spaces have no switch (D650).
    NoHierarchy,
    /// This build cannot make the panel again from the file: an entry that
    /// lacks its room.
    NotRebuilt,
    /// Its account answered that it no longer has the room, and the panel
    /// was closed; it is back only through undo or reopen.
    Gone,
}

impl Held {
    /// What the placeholder says: a heading, then why.
    pub(super) fn lines(self) -> &'static [&'static str] {
        match self {
            Self::UnknownView => &[
                "Unavailable view",
                "This build has no such view. The panel is kept as it was saved and comes back with the view.",
            ],
            Self::Waiting => &[
                "Waiting for the account",
                "This panel's account has not yet said whether it still has the room. The panel is kept as it was saved.",
            ],
            Self::ThreadsOff => &[
                "Threads are off",
                "Threads are not on for this panel's account. The panel is kept as it was saved and comes back when they are.",
            ],
            Self::NoHierarchy => &[
                "The space cannot be browsed",
                "This account's server has not said that it can list a space's rooms. The panel is kept as it was saved and comes back when it does.",
            ],
            Self::NotRebuilt => &[
                "Unavailable view",
                "This panel cannot be opened again from a saved layout yet. It is kept as it was saved.",
            ],
            Self::Gone => &[
                "No longer here",
                "This panel's account no longer has its room. It is kept as it was saved.",
            ],
        }
    }
}

/// Where a saved panel's account is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AccountIs {
    /// The panel names no account.
    NoneNamed,
    /// In the registry, at this index of the window's accounts.
    Here(usize),
    /// Named, and not in the registry: removed, or another installation's.
    Gone,
}

/// A saved panel, as [`classify`] reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct PanelIn<'a> {
    /// Its view's name.
    pub(super) view: &'a str,
    /// Where its account is.
    pub(super) account: AccountIs,
    /// Whether it names a room.
    pub(super) room: bool,
    /// Whether it names a thread.
    pub(super) thread: bool,
    /// Whether it names a person.
    pub(super) user: bool,
    /// The role the file names for it.
    pub(super) written: Option<PanelRole>,
    /// The role the window's marks and links need it to have.
    pub(super) used_as: Option<PanelRole>,
}

/// How a saved panel is loaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Plan {
    /// Listed for the core to drop: its account is not here (D110), or it
    /// showed what the file does not name (D268): one message, or a space
    /// the account was not in. It loads with its view's role until then.
    Drop { role: PanelRole, per_room: bool },
    /// A view of one context, made as it is.
    View(ViewKind),
    /// The verification panel of an account.
    Verification(usize),
    /// The search of every room of an account.
    Search(usize),
    /// A room or thread panel of an account here: a placeholder with its
    /// view's role until the account answers whether it still has the
    /// room ([`revive_plan`]).
    Wait { view: RoomView, account: usize },
    /// A placeholder that keeps the entry as it was written.
    Keep {
        why: Held,
        account: Option<usize>,
        role: PanelRole,
        per_room: bool,
    },
}

/// How the saved panel `p` is loaded. Only a panel whose account is not
/// here, or that showed one message, is dropped; a room or thread panel waits for its account's own
/// answer; anything this build cannot show is kept as written, with the
/// role its view has, else the role the file names (never a start
/// panel's), else the one its marks and links need, so that they hold.
pub(super) fn classify(p: &PanelIn<'_>) -> Plan {
    let known = view_role(p.view);
    let (role, per_room) = known.unwrap_or_else(|| {
        let role = match p.written.or(p.used_as) {
            Some(PanelRole::Start) | None => PanelRole::Other,
            Some(role) => role,
        };
        (role, p.room || p.thread)
    });
    let here = match p.account {
        AccountIs::Gone => return Plan::Drop { role, per_room },
        AccountIs::Here(a) => Some(a),
        AccountIs::NoneNamed => None,
    };
    let keep = |why| Plan::Keep {
        why,
        account: here,
        role,
        per_room,
    };
    if known.is_none() {
        return keep(Held::UnknownView);
    }
    // A search without a room is one of every room of its account.
    if let (search::SEARCH_VIEW, Some(a), false) = (p.view, here, p.room) {
        return Plan::Search(a);
    }
    if let Some(view) = RoomView::of(p.view) {
        let complete = p.room
            && match view {
                RoomView::Thread => p.thread,
                RoomView::Person => p.user,
                _ => true,
            };
        return match here {
            Some(account) if complete => Plan::Wait { view, account },
            _ if view == RoomView::SpaceBrowser => Plan::Drop { role, per_room },
            _ => keep(Held::NotRebuilt),
        };
    }
    match (p.view, here) {
        // They show one message, or several rooms, that the file does not
        // name.
        (source::SOURCE_VIEW | focused::EVENT_VIEW | super::several::SEVERAL_VIEW, _) => {
            Plan::Drop { role, per_room }
        }
        (verification::VERIFICATION_VIEW, Some(a)) => Plan::Verification(a),
        // Until D660 a settings editor was one account's.
        (name, Some(_)) if name == ViewKind::Settings.name() => Plan::View(ViewKind::Settings),
        (name, None) => ViewKind::from_name(name).map_or(keep(Held::NotRebuilt), Plan::View),
        _ => keep(Held::NotRebuilt),
    }
}

/// What an account's answer does to a panel that waited for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Revive {
    /// Shown again, under the same panel, with nothing else changed.
    Show,
    /// Closed by `close`'s rules: the account no longer has the room
    /// (D110).
    Close,
    /// Kept, for this reason, until the module that shows it is on for the
    /// account.
    WaitForModule(Held),
}

/// What the answer does to a panel of `view`: `found` whether the account
/// still has its room (and thread), `on` whether the module it
/// [needs](RoomView::needs) is on for the account, none before its server
/// facts.
pub(super) fn revive_plan(view: RoomView, found: bool, on: Option<bool>) -> Revive {
    if !found {
        return Revive::Close;
    }
    if view.needs().is_some() && on != Some(true) {
        return Revive::WaitForModule(if view == RoomView::SpaceBrowser {
            Held::NoHierarchy
        } else {
            Held::ThreadsOff
        });
    }
    Revive::Show
}

/// Where saving stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Saving {
    /// The saved layout has not been read yet: a save now would overwrite
    /// it with the layout the window started with.
    #[default]
    Waiting,
    /// Every edit is saved.
    On,
    /// Nothing is saved in this run, so the file is not overwritten.
    Off,
}

/// What happened to the saved layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SavingEvent {
    /// The accounts were not listed: no restore.
    NotListed,
    /// There was nothing to restore.
    Nothing,
    /// The file did not open and was set aside before the answer.
    SetAsideAtRead,
    /// The file could not be read, which may pass, or not set aside.
    ReadFailed,
    /// The file opened and did not parse.
    Unparsed,
    /// The file was restored; `as_written` as [`as_written`] says.
    Restored { as_written: bool },
    /// A set-aside asked for failed: the file is still there.
    SetAsideFailed,
}

/// What saving asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum SavingAction {
    /// Set the file aside for `reason`, then save; the writer carries them
    /// out in that order, and refuses the save if the set-aside fails.
    SetAsideThenSave(&'static str),
}

/// Where saving stands after `event`, and what it asks for. The start's
/// events count only while saving waits for them; a failed set-aside turns
/// it off whenever it comes.
pub(super) fn saving_step(state: Saving, event: SavingEvent) -> (Saving, Option<SavingAction>) {
    use SavingEvent as E;
    match (state, event) {
        (_, E::SetAsideFailed) | (Saving::Waiting, E::NotListed | E::ReadFailed) => {
            (Saving::Off, None)
        }
        (Saving::Waiting, E::Nothing | E::SetAsideAtRead | E::Restored { as_written: true }) => {
            (Saving::On, None)
        }
        (Saving::Waiting, E::Unparsed) => {
            (Saving::On, Some(SavingAction::SetAsideThenSave("unparsed")))
        }
        (Saving::Waiting, E::Restored { as_written: false }) => (
            Saving::On,
            Some(SavingAction::SetAsideThenSave("not_as_written")),
        ),
        (state @ (Saving::On | Saving::Off), _) => (state, None),
    }
}

/// Whether a restore loaded the file as it was written: the core's case
/// is `AsWritten`, and its loader dropped no panel but the `absent` ones
/// listed because their account is not in the registry or they showed one
/// message, which the file does not name (D268). Otherwise the file
/// is set aside before the first save, so that what the load lost is kept.
/// A panel of a removed account has nothing to keep: its account's keys
/// and data are gone, and a copy set aside would only hold its `acct-id`
/// and room IDs after the account's removal deleted every other copy.
pub(super) fn as_written(case: SessionCase, dropped_panels: usize, absent: usize) -> bool {
    case == SessionCase::AsWritten && dropped_panels == absent
}

/// What a save keeps of the window's geometry (D121) once it was read as
/// `seen`, `before` being what it kept until then: what was seen, while
/// the window `tracks` its geometry (it opened `Shown`) and is `visible`;
/// otherwise what it kept. A minimized window is not visible, and what the
/// platform reports of it then is not what it returns to, so it keeps the
/// state it had before; an automation window never writes its own bounds
/// over the saved ones.
pub(super) fn window_seen<G>(tracks: bool, visible: bool, seen: G, before: Option<G>) -> Option<G> {
    if tracks && visible {
        Some(seen)
    } else {
        before
    }
}

#[cfg(test)]
mod tests {
    use kyubi_core::layout::{PanelRole, SessionCase};

    use super::{
        AccountIs, Held, PanelIn, Plan, Revive, RoomView, Saving, SavingAction, SavingEvent,
        as_written, classify, revive_plan, saving_step, window_seen,
    };
    use crate::views::ViewKind;

    fn panel(view: &str, account: AccountIs) -> PanelIn<'_> {
        PanelIn {
            view,
            account,
            room: false,
            thread: false,
            user: false,
            written: None,
            used_as: None,
        }
    }

    /// Only an account not here drops a panel; a room or thread panel of
    /// an account here waits for its answer; what this build cannot show
    /// is kept; each keeps its view's role, or what its marks need.
    #[test]
    fn a_saved_panel_is_dropped_only_for_its_account() {
        let room = |view, account| PanelIn {
            room: true,
            ..panel(view, account)
        };
        assert_eq!(
            classify(&room("timeline", AccountIs::Gone)),
            Plan::Drop {
                role: PanelRole::Timeline,
                per_room: true
            }
        );
        assert_eq!(
            classify(&room("members", AccountIs::Gone)),
            Plan::Drop {
                role: PanelRole::Navigation,
                per_room: true
            }
        );
        assert_eq!(
            classify(&room("timeline", AccountIs::Here(2))),
            Plan::Wait {
                view: RoomView::Timeline,
                account: 2
            }
        );
        // A thread entry without its root cannot be made again.
        assert!(matches!(
            classify(&room("thread", AccountIs::Here(0))),
            Plan::Keep {
                why: Held::NotRebuilt,
                role: PanelRole::Timeline,
                ..
            }
        ));
        assert_eq!(
            classify(&PanelIn {
                thread: true,
                ..room("thread", AccountIs::Here(0))
            }),
            Plan::Wait {
                view: RoomView::Thread,
                account: 0
            }
        );
        for (view, role) in [("source", PanelRole::Other), ("event", PanelRole::Timeline)] {
            assert_eq!(
                classify(&panel(view, AccountIs::Here(0))),
                Plan::Drop {
                    role,
                    per_room: true
                },
                "{view}"
            );
        }
        assert_eq!(
            classify(&room("space_browser", AccountIs::Here(0))),
            Plan::Wait {
                view: RoomView::SpaceBrowser,
                account: 0
            }
        );
        // One of a space the account was not in names none.
        assert_eq!(
            classify(&panel("space_browser", AccountIs::Here(0))),
            Plan::Drop {
                role: PanelRole::Navigation,
                per_room: true
            }
        );
        assert_eq!(
            classify(&panel("navigator", AccountIs::NoneNamed)),
            Plan::View(ViewKind::Navigator)
        );
        assert_eq!(
            classify(&panel("settings", AccountIs::Here(1))),
            Plan::View(ViewKind::Settings)
        );
        assert_eq!(
            classify(&panel("verification", AccountIs::Here(1))),
            Plan::Verification(1)
        );
    }

    /// A view this build does not have keeps the role its file names,
    /// never a start panel's, else the one its marks and links need.
    #[test]
    fn an_unknown_view_keeps_a_role_its_marks_can_hold() {
        let unknown = |written, used_as| PanelIn {
            written,
            used_as,
            ..panel("poll_board", AccountIs::NoneNamed)
        };
        let role = |p: &PanelIn<'_>| match classify(p) {
            Plan::Keep {
                why: Held::UnknownView,
                role,
                ..
            } => role,
            other => panic!("{other:?}"),
        };
        assert_eq!(
            role(&unknown(
                Some(PanelRole::Timeline),
                Some(PanelRole::Navigation)
            )),
            PanelRole::Timeline
        );
        assert_eq!(
            role(&unknown(None, Some(PanelRole::Navigation))),
            PanelRole::Navigation
        );
        assert_eq!(
            role(&unknown(Some(PanelRole::Start), None)),
            PanelRole::Other
        );
        assert_eq!(role(&unknown(None, None)), PanelRole::Other);
        // Its account gone, it is dropped with that role.
        assert_eq!(
            classify(&PanelIn {
                account: AccountIs::Gone,
                ..unknown(None, Some(PanelRole::Navigation))
            }),
            Plan::Drop {
                role: PanelRole::Navigation,
                per_room: false
            }
        );
    }

    /// A room the account no longer has closes its panel; a thread panel
    /// is shown only while threads are on, and a space browser while spaces
    /// are.
    #[test]
    fn an_answer_shows_closes_or_keeps_waiting() {
        for view in [
            RoomView::Timeline,
            RoomView::Members,
            RoomView::Manage,
            RoomView::Search,
            RoomView::RoomInfo,
            RoomView::Person,
            RoomView::ThreadList,
            RoomView::Thread,
            RoomView::Settings,
            RoomView::SpaceBrowser,
        ] {
            assert_eq!(revive_plan(view, false, Some(true)), Revive::Close);
            assert_eq!(revive_plan(view, true, Some(true)), Revive::Show);
        }
        assert_eq!(revive_plan(RoomView::Timeline, true, None), Revive::Show);
        for on in [None, Some(false)] {
            for (view, why) in [
                (RoomView::Thread, Held::ThreadsOff),
                (RoomView::ThreadList, Held::ThreadsOff),
                (RoomView::SpaceBrowser, Held::NoHierarchy),
            ] {
                assert_eq!(revive_plan(view, true, on), Revive::WaitForModule(why));
            }
        }
    }

    /// Saving starts only once the file was read; a registry not listed or
    /// a file not read turns it off; a file not as written is set aside
    /// first; a failed set-aside turns it off at any time.
    #[test]
    fn saving_starts_once_and_stops_on_a_failed_set_aside() {
        use SavingEvent as E;
        let w = Saving::Waiting;
        assert_eq!(saving_step(w, E::NotListed), (Saving::Off, None));
        assert_eq!(saving_step(w, E::ReadFailed), (Saving::Off, None));
        assert_eq!(saving_step(w, E::Nothing), (Saving::On, None));
        assert_eq!(saving_step(w, E::SetAsideAtRead), (Saving::On, None));
        assert_eq!(
            saving_step(w, E::Restored { as_written: true }),
            (Saving::On, None)
        );
        assert_eq!(
            saving_step(w, E::Restored { as_written: false }),
            (
                Saving::On,
                Some(SavingAction::SetAsideThenSave("not_as_written"))
            )
        );
        assert_eq!(
            saving_step(w, E::Unparsed),
            (Saving::On, Some(SavingAction::SetAsideThenSave("unparsed")))
        );
        assert_eq!(
            saving_step(Saving::On, E::SetAsideFailed),
            (Saving::Off, None)
        );
        // A second start event changes nothing.
        assert_eq!(saving_step(Saving::Off, E::Nothing), (Saving::Off, None));
        assert_eq!(saving_step(Saving::On, E::NotListed), (Saving::On, None));
        assert!(as_written(SessionCase::AsWritten, 0, 0));
        // Dropped only for an account not in the registry: as written.
        assert!(as_written(SessionCase::AsWritten, 2, 2));
        // Dropped for another reason too (an account of another profile).
        assert!(!as_written(SessionCase::AsWritten, 1, 0));
        assert!(!as_written(SessionCase::AsWritten, 3, 2));
        assert!(!as_written(SessionCase::Merged, 0, 0));
        assert!(!as_written(SessionCase::Merged, 1, 1));
    }

    /// A shown window keeps what it sees; a minimized one, and a window
    /// that does not track its geometry, keep what they had (D121).
    #[test]
    fn a_minimized_or_automation_window_keeps_its_geometry() {
        assert_eq!(window_seen(true, true, 2, Some(1)), Some(2));
        assert_eq!(window_seen(true, true, 2, None), Some(2));
        assert_eq!(window_seen(true, false, 2, Some(1)), Some(1));
        assert_eq!(window_seen(true, false, 2, None), None);
        assert_eq!(window_seen(false, true, 2, Some(1)), Some(1));
        assert_eq!(window_seen(false, true, 2, None), None);
    }
}
