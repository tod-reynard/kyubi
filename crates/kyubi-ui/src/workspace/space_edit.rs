// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Adding and removing a space's children from its browser, and which local
//! accounts have joined each child
//! ([features-and-mscs.md, Spaces](../../../../docs/features-and-mscs.md#spaces);
//! [D63](../../../../docs/architecture.md#decision-records)).
//!
//! `spaces::AddChild` and `spaces::RemoveChild` ask every local account's
//! actor what it knows of the browser's space, from its local state alone
//! (`Command::SpaceEditor`, D11), and ask the core's `space_editors`
//! (RL-7) which accounts to offer, in registry order. The browser shows the
//! offered account the core's `first_editor` names; `spaces::NextEditor`
//! shows the one its `next_editor` names (RL-19). `spaces::ConfirmEdit`
//! asks for that account's permit and sends it, taken by value, to its
//! actor with the space's and the child's handles: `space_edit_permit`
//! (RL-15) for a remove, which acts on the browser's selected child, and
//! `space_add_permit` (RL-22) for an add.
//!
//! An add first opens the room picker over that account's joined rooms
//! (`room_picker.rs`), chosen by keyboard like the palette; no room ID or
//! alias is typed, and the browser's selection is not used (D63). Where the
//! account may also make the space the chosen room's home space, its
//! canonical parent, the core's `parent_offered` says so (RL-21) and the
//! browser asks once more with that as a box to tick
//! (`spaces::ToggleHomeSpace`), unticked at first (D81). Elsewhere the room
//! is added at once.
//!
//! Each row's marks of the local accounts that have joined the child are
//! the core's `joined_by` (SH-7), over each account's joined set as its own
//! actor reports it (`Command::JoinedRooms`, no request) and the window's
//! numbers for rooms, which `SpaceRef`'s equality gives across accounts.

use std::collections::HashMap;
use std::rc::Rc;

use gpui::{AppContext as _, Context, Window};
use kyubi_core::layout::AcctRef;
use kyubi_core::room_list::{
    AddRefusal, EditorFacts, ParentAsk, first_editor, next_editor, parent_offered,
    space_add_permit, space_edit_permit, space_editors,
};
use kyubi_core::space::{JoinedRooms, joined_by, may_remove};
use kyubi_feature_api::host::HostError;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::space_edits::{EditorLocal, SpaceEdit, SpaceEditError};
use kyubi_matrix::account::spaces::{JoinedRoom, SpaceRef, space_reply};

use super::Workspace;
use super::room_picker::RoomPicker;
use super::staged::InPlace as _;
use super::status::StatusLine;
use crate::accounts::Text;
use crate::snapshot::SpaceEditSnap;

/// What an edit of a space's children does.
#[derive(Clone, Debug)]
pub(super) enum EditKind {
    /// Add a room, chosen in the room picker.
    Add {
        /// The room, once chosen, while the browser asks about its home
        /// space.
        chosen: Option<Chosen>,
    },
    /// Remove this child.
    Remove {
        /// The child.
        child: SpaceRef,
        /// Its name, as the browser lists it.
        name: String,
    },
}

/// The room chosen to be added, whose home space the browser asks about.
#[derive(Clone, Debug)]
pub(super) struct Chosen {
    child: SpaceRef,
    /// Its name, as the picker lists it.
    name: String,
    /// What the offered account's actor reported of it (RL-21).
    in_child: EditorFacts,
    /// Whether the box is ticked.
    home: bool,
}

/// An edit of the browser's space, waiting for the user.
pub(super) struct EditUi {
    /// What it does.
    pub(super) kind: EditKind,
    /// What each local account's actor reported, in account order, as the
    /// core reads it; `None` while they are asked.
    candidates: Option<Vec<EditorFacts>>,
    /// The accounts the core offers, as places in `candidates`: account
    /// indices.
    offered: Vec<usize>,
    /// The offered account shown, as a place in `offered`.
    cursor: usize,
    /// Whether the room picker is open for it.
    pub(super) picking: bool,
    /// The pick the offered account's actor is asked about, until it
    /// answers. The answer counts for this pick alone: one that comes after
    /// the user went on is dropped.
    asked: Option<Rc<()>>,
}

impl EditUi {
    /// The account the edit would go through, by its index.
    fn editor(&self) -> Option<usize> {
        self.offered.get(self.cursor).copied()
    }

    /// What snapshots show of it.
    pub(super) fn snap(&self) -> SpaceEditSnap {
        SpaceEditSnap {
            kind: match self.kind {
                EditKind::Add { .. } => "add",
                EditKind::Remove { .. } => "remove",
            },
            loading: self.candidates.is_none(),
            account: self.editor().map(|i| i + 1),
            offered: self.offered.iter().map(|i| i + 1).collect(),
            picking: self.picking,
            home: self.home(),
        }
    }

    /// Whether the box that makes the space the room's home space is
    /// ticked; none while the browser does not show it.
    pub(super) const fn home(&self) -> Option<bool> {
        match &self.kind {
            EditKind::Add { chosen: Some(room) } => Some(room.home),
            _ => None,
        }
    }

    /// Whether the user can go on, and whether another account could.
    pub(super) fn offers(&self) -> (bool, bool) {
        // Only cancelling answers while the account is asked.
        let free = self.asked.is_none();
        (
            free && self.editor().is_some(),
            free && self.offered.len() > 1,
        )
    }

    /// The question the browser shows, naming the space, the child and the
    /// account.
    pub(super) fn prompt(&self, space: &str, label: Option<&str>) -> String {
        let Some(label) = label.filter(|_| self.candidates.is_some()) else {
            return format!("Checking which of your accounts may change {space}");
        };
        match &self.kind {
            EditKind::Add { .. } if self.asked.is_some() => {
                format!("Adding a room to {space} as {label}: asking the account")
            }
            EditKind::Add { chosen: None } => format!("Add a room to {space} as {label}?"),
            EditKind::Add { chosen: Some(room) } => {
                format!("Add {} to {space} as {label}?", room.name)
            }
            EditKind::Remove { name, .. } => format!("Remove {name} from {space} as {label}?"),
        }
    }
}

/// An edit on its way to the core for its permit.
#[derive(Clone, Copy)]
enum Edit {
    /// Add the room, given what the account's actor reported of it and what
    /// the user chose of its home space.
    Add(Option<EditorFacts>, ParentAsk),
    /// Remove the child.
    Remove,
}

/// The core's name for the account at `index`.
fn acct_ref(index: usize) -> Option<AcctRef> {
    let raw = u32::try_from(index.checked_add(1)?).ok()?;
    Some(AcctRef::new(raw))
}

/// The window's numbers for rooms, equal for one room across accounts.
#[derive(Default)]
pub(super) struct RoomIds {
    ids: HashMap<SpaceRef, u64>,
}

impl RoomIds {
    /// The window's number for a room.
    pub(super) fn id(&mut self, room: &SpaceRef) -> u64 {
        let next = u64::try_from(self.ids.len())
            .unwrap_or(u64::MAX)
            .saturating_add(1);
        *self.ids.entry(room.clone()).or_insert(next)
    }
}

/// What the window knows of each account's joined rooms, for the rows'
/// marks.
#[derive(Default)]
pub(super) struct JoinedSets {
    /// Each account's joined rooms in the window's numbers, by its index.
    by_account: HashMap<usize, Vec<u64>>,
    /// The numbers.
    pub(super) rooms: RoomIds,
}

impl JoinedSets {
    /// Forgets the rooms of an account that was removed: it has joined
    /// nothing any more (bug B323).
    pub(super) fn forget_account(&mut self, index: usize) {
        self.by_account.remove(&index);
    }

    /// The rooms the account at `index` was last known to have joined.
    pub(super) fn of(&self, index: usize) -> &[u64] {
        self.by_account.get(&index).map_or(&[], Vec::as_slice)
    }

    /// The accounts, by their indices, that have joined `room`: the core's
    /// `joined_by` over the sets known, in account order.
    pub(super) fn joined(&self, room: &SpaceRef) -> Vec<usize> {
        // A room no account has reported has no number yet; 0 is no room's
        // number, so the core finds it in no set.
        let id = self.rooms.ids.get(room).copied().unwrap_or(0);
        let mut accounts: Vec<&usize> = self.by_account.keys().collect();
        accounts.sort_unstable();
        let sets: Vec<JoinedRooms> = accounts
            .iter()
            .filter_map(|&&index| {
                Some(JoinedRooms {
                    account: acct_ref(index)?,
                    rooms: self.by_account.get(&index)?.clone(),
                })
            })
            .collect();
        joined_by(&sets, id)
            .into_iter()
            .filter_map(|account| usize::try_from(account.raw()).ok()?.checked_sub(1))
            .collect()
    }
}

impl Workspace {
    /// Asks every local account's actor for its joined rooms, for the
    /// rows' marks. Local state only: nothing is requested (D11).
    pub(super) fn refresh_joined(&mut self, cx: &mut Context<'_, Self>) {
        for (index, model) in self.accounts.iter().enumerate() {
            let (done, answer) = space_reply();
            if model.handle.command(Command::JoinedRooms { done }).is_err() {
                continue;
            }
            cx.spawn(async move |this, cx| {
                let Ok(rooms) = answer.await else {
                    return;
                };
                let _updated = this.update(cx, |this, cx| {
                    let ids: Vec<u64> = rooms
                        .iter()
                        .map(|r| this.joined.rooms.id(&r.handle))
                        .collect();
                    // An answer sent just before the account was removed.
                    if this.accounts.get(index).is_none_or(|model| model.removed) {
                        return;
                    }
                    this.joined.by_account.insert(index, ids);
                    this.data_revision += 1;
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// `spaces::AddChild` and `spaces::RemoveChild`: asks every local
    /// account what it knows of the browser's space, and offers the
    /// accounts the core names.
    pub(super) fn browser_edit(
        &mut self,
        context: u64,
        add: bool,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(ui) = self.browsers.get(&context) else {
            return Err(HostError::NotHere);
        };
        let Some(space) = ui.handle.clone() else {
            self.refuse("Refused: the space has not loaded yet", cx);
            return Err(HostError::NotHere);
        };
        let kind = if add {
            EditKind::Add { chosen: None }
        } else {
            let Some(selected) = ui.selected() else {
                self.refuse("Refused: no room is selected", cx);
                return Err(HostError::NothingSelected);
            };
            // A child shown in place belongs to its subspace, whose own
            // browser edits it: whether the row can be removed here is the
            // core's answer (SH-12).
            if !may_remove(selected.list) {
                self.refuse("Refused: remove it from its own space's browser", cx);
                return Err(HostError::NotHere);
            }
            let child = selected.child;
            EditKind::Remove {
                child: child.handle.clone(),
                name: child.name.clone(),
            }
        };
        let answers: Vec<_> = self
            .accounts
            .iter()
            .map(|model| {
                let (done, answer) = space_reply::<EditorLocal>();
                let sent = model.handle.command(Command::SpaceEditor {
                    space: space.clone(),
                    done,
                });
                sent.ok().map(|()| answer)
            })
            .collect();
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.confirm = None;
            ui.preview = None;
            ui.edit = Some(EditUi {
                kind,
                candidates: None,
                offered: Vec::new(),
                cursor: 0,
                picking: false,
                asked: None,
            });
        }
        cx.spawn(async move |this, cx| {
            let mut reports = Vec::with_capacity(answers.len());
            for answer in answers {
                // An account whose actor has stopped reports nothing: it has
                // joined nothing the core could offer.
                let report = match answer {
                    Some(answer) => answer.await.unwrap_or_default(),
                    None => EditorLocal::default(),
                };
                reports.push(report);
            }
            let _updated = this.update(cx, |this, cx| {
                this.editors_reported(context, &reports, cx);
            });
        })
        .detach();
        Ok(())
    }

    /// Carries out the reports: the core's candidates and offer.
    fn editors_reported(
        &mut self,
        context: u64,
        reports: &[EditorLocal],
        cx: &mut Context<'_, Self>,
    ) {
        let candidates: Vec<EditorFacts> = reports
            .iter()
            .enumerate()
            .filter_map(|(index, report)| Some(report.facts(acct_ref(index)?)))
            .collect();
        let offered = space_editors(&candidates);
        let Some(edit) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.edit.as_mut())
        else {
            return;
        };
        // Which offered account is shown first is the core's answer; it
        // names none exactly when none is offered (RL-19).
        let Some(first) = first_editor(offered.len()) else {
            if let Some(ui) = self.browsers.get_mut(&context) {
                ui.edit = None;
            }
            self.refuse(
                "Refused: none of your accounts here may change this space's rooms",
                cx,
            );
            return;
        };
        edit.candidates = Some(candidates);
        edit.offered = offered;
        edit.cursor = first;
        self.data_revision += 1;
        cx.notify();
    }

    /// `spaces::NextEditor`: offers the next account the core names.
    pub(super) fn browser_next_editor(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(edit) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.edit.as_mut())
            .filter(|e| !e.offered.is_empty())
        else {
            self.refuse("Refused: no change to the space is waiting", cx);
            return Err(HostError::NotHere);
        };
        // The next offered account, round the list, is the core's answer
        // (RL-19).
        let Some(next) = next_editor(edit.offered.len(), edit.cursor) else {
            return Ok(());
        };
        // Another account's rooms are its own, so the room is chosen anew.
        if next != edit.cursor
            && let EditKind::Add { chosen } = &mut edit.kind
        {
            *chosen = None;
            edit.asked = None;
        }
        edit.cursor = next;
        Ok(())
    }

    /// `spaces::ToggleHomeSpace`: ticks or unticks the box that makes the
    /// space the home space of the room to add.
    pub(super) fn browser_toggle_home(
        &mut self,
        context: u64,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let chosen = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.edit.as_mut())
            .and_then(|edit| match &mut edit.kind {
                EditKind::Add { chosen } => chosen.as_mut(),
                EditKind::Remove { .. } => None,
            });
        let Some(chosen) = chosen else {
            self.refuse("Refused: no room is being added with that choice", cx);
            return Err(HostError::NotHere);
        };
        chosen.home = !chosen.home;
        Ok(())
    }

    /// `spaces::CancelEdit`.
    pub(super) fn browser_cancel_edit(&mut self, context: u64) {
        if let Some(ui) = self.browsers.get_mut(&context) {
            ui.edit = None;
        }
        self.room_picker = None;
    }

    /// `spaces::ConfirmEdit`: removes the child, adds the room chosen, or
    /// opens the room picker over the offered account's joined rooms.
    pub(super) fn browser_confirm_edit(
        &mut self,
        context: u64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(edit) = self.browsers.get(&context).and_then(|ui| ui.edit.as_ref()) else {
            self.refuse("Refused: no change to the space is waiting", cx);
            return Err(HostError::NotHere);
        };
        let Some(editor) = edit.editor().filter(|_| edit.candidates.is_some()) else {
            self.refuse("Refused: your accounts are still being asked", cx);
            return Err(HostError::NotHere);
        };
        if edit.asked.is_some() {
            self.refuse("Refused: the account is still being asked", cx);
            return Err(HostError::NotHere);
        }
        match edit.kind.clone() {
            EditKind::Remove { child, .. } => {
                self.send_space_edit(context, Edit::Remove, child, cx);
                Ok(())
            }
            EditKind::Add { chosen: Some(room) } => {
                let ask = if room.home {
                    ParentAsk::Canonical
                } else {
                    ParentAsk::ChildOnly
                };
                self.send_space_edit(context, Edit::Add(Some(room.in_child), ask), room.child, cx);
                Ok(())
            }
            EditKind::Add { chosen: None } => self.open_room_picker(context, editor, window, cx),
        }
    }

    /// Asks the account `editor`'s actor for its joined rooms and opens the
    /// room picker over them.
    fn open_room_picker(
        &mut self,
        context: u64,
        editor: usize,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), HostError> {
        let Some(model) = self.accounts.get(editor) else {
            return Err(HostError::NotHere);
        };
        let name = Text::new(|reader| model.name(reader).to_owned());
        let (done, answer) = space_reply::<Vec<JoinedRoom>>();
        if model.handle.command(Command::JoinedRooms { done }).is_err() {
            self.refuse("Refused: the account is not connected", cx);
            return Err(HostError::NotHere);
        }
        cx.spawn_in(window, async move |this, cx| {
            let Ok(mut rooms) = answer.await else {
                return;
            };
            let _updated = this.in_place(cx, |this, window, cx| {
                let still = this
                    .browsers
                    .get(&context)
                    .and_then(|ui| ui.edit.as_ref())
                    .is_some_and(|e| e.editor() == Some(editor));
                if !still {
                    return;
                }
                // A space is no room of its own (bug B326).
                let space = this.browsers.get(&context).and_then(|b| b.handle.clone());
                rooms.retain(|r| Some(&r.handle) != space.as_ref());
                let workspace = cx.entity().downgrade();
                let tokens = this.tokens.clone();
                let picker = cx
                    .new(|cx| RoomPicker::new(workspace, context, rooms, name, tokens, window, cx));
                picker.update(cx, |p, cx| p.focus(window, cx));
                this.room_picker = Some(picker);
                if let Some(edit) = this
                    .browsers
                    .get_mut(&context)
                    .and_then(|ui| ui.edit.as_mut())
                {
                    edit.picking = true;
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
        Ok(())
    }

    /// The room picker's choice: asks the offered account's actor what it
    /// may do in the room, and then adds the room to the browser's space, or
    /// asks about its home space first where the core offers that (RL-21).
    pub(crate) fn space_child_picked(
        &mut self,
        context: u64,
        room: &JoinedRoom,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.close_room_picker(window, cx);
        let Some(editor) = self.editor_of(context) else {
            return;
        };
        let Some(account) = acct_ref(editor) else {
            return;
        };
        let Some(model) = self.accounts.get(editor) else {
            return;
        };
        let (done, answer) = space_reply::<EditorLocal>();
        let child = room.handle.clone();
        if model
            .handle
            .command(Command::SpaceParentEditor {
                child: child.clone(),
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        let name = if room.name.is_empty() {
            "the unnamed room".to_owned()
        } else {
            room.name.clone()
        };
        let pick = Rc::new(());
        if let Some(edit) = self
            .browsers
            .get_mut(&context)
            .and_then(|ui| ui.edit.as_mut())
        {
            edit.asked = Some(Rc::clone(&pick));
        }
        cx.spawn(async move |this, cx| {
            let report = answer.await.ok().map(|report| report.facts(account));
            let _updated = this.update(cx, |this, cx| {
                // The user may have cancelled or moved to another account
                // while the actor was asked, and come back since.
                let Some(edit) = this
                    .browsers
                    .get_mut(&context)
                    .and_then(|ui| ui.edit.as_mut())
                    .filter(|e| e.asked.as_ref().is_some_and(|a| Rc::ptr_eq(a, &pick)))
                else {
                    return;
                };
                edit.asked = None;
                let offered = parent_offered(report, account);
                let Some(in_child) = report.filter(|_| offered) else {
                    let edit = Edit::Add(report, ParentAsk::ChildOnly);
                    this.send_space_edit(context, edit, child, cx);
                    return;
                };
                edit.kind = EditKind::Add {
                    chosen: Some(Chosen {
                        child,
                        name,
                        in_child,
                        home: false,
                    }),
                };
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The account that the add waiting in browser `context` goes through,
    /// by its index; none while no add waits.
    fn editor_of(&self, context: u64) -> Option<usize> {
        let edit = self.browsers.get(&context)?.edit.as_ref()?;
        matches!(edit.kind, EditKind::Add { .. })
            .then(|| edit.editor())
            .flatten()
    }

    /// Closes the room picker; an add it was open for waits again for the
    /// user.
    pub(crate) fn close_room_picker(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.room_picker = None;
        for ui in self.browsers.values_mut() {
            if let Some(edit) = ui.edit.as_mut() {
                edit.picking = false;
            }
        }
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// Asks the core for the permit of the offered account and sends the
    /// edit with it to that account's actor.
    fn send_space_edit(
        &mut self,
        context: u64,
        what: Edit,
        child: SpaceRef,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.browsers.get_mut(&context) else {
            return;
        };
        let space = ui.space;
        let handle = ui.handle.clone();
        let Some(edit) = ui.edit.take() else {
            return;
        };
        let (Some(editor), Some(candidates), Some(handle)) =
            (edit.editor(), edit.candidates.as_ref(), handle)
        else {
            return;
        };
        let Some(account) = acct_ref(editor) else {
            return;
        };
        let edit = match what {
            Edit::Add(in_child, ask) => {
                let room = self.joined.rooms.id(&child);
                space_add_permit(space, candidates, account, room, in_child, ask)
                    .map(SpaceEdit::Add)
            }
            Edit::Remove => space_edit_permit(space, candidates, account)
                .map(SpaceEdit::Remove)
                .ok_or(AddRefusal::Space),
        };
        let edit = match edit {
            Ok(edit) => edit,
            Err(AddRefusal::Space) => {
                self.refuse(
                    "Refused: that account may not change this space's rooms",
                    cx,
                );
                return;
            }
            Err(AddRefusal::Parent) => {
                self.refuse(
                    "Refused: that account may not set the room's home space",
                    cx,
                );
                return;
            }
        };
        let Some(model) = self.accounts.get(editor) else {
            return;
        };
        let (done, answer) = space_reply::<Result<(), SpaceEditError>>();
        if model
            .handle
            .command(Command::EditSpaceChild {
                space: handle,
                child,
                edit,
                done,
            })
            .is_err()
        {
            self.refuse("Refused: the account is not connected", cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let outcome = answer.await;
            let _updated = this.update(cx, |this, cx| {
                // The space's children changed: the browser lists them
                // again from the first page.
                if matches!(outcome, Ok(Ok(()) | Err(SpaceEditError::Parent(_)))) {
                    this.reload_browser(context, cx);
                }
                this.status = Some(match (outcome, what) {
                    (Ok(Ok(())), Edit::Add(_, ParentAsk::Canonical)) => {
                        "Added the room, and made this its home space".into()
                    }
                    (Ok(Ok(())), Edit::Add(..)) => "Added the room to the space".into(),
                    (Ok(Ok(())), Edit::Remove) => "Removed the room from the space".into(),
                    (Ok(Err(SpaceEditError::NotAllowed)), _) => {
                        "Refused: that account may no longer change this space's rooms".into()
                    }
                    (Ok(Err(SpaceEditError::ParentNotAllowed)), _) => {
                        "Refused: that account may no longer set the room's home space".into()
                    }
                    (Ok(Err(SpaceEditError::Parent(_))), _) => {
                        StatusLine::failed("Added the room, but its home space could not be set")
                    }
                    _ => StatusLine::failed("The space's rooms could not be changed"),
                });
                this.refresh_joined(cx);
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }
}
