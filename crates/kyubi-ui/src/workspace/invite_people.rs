// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The people the invite dialog suggests
//! ([D498](../../../../docs/architecture.md#decision-records)): those the
//! dialog's account has a direct chat with and who are not in the room yet,
//! so that nobody has to know a user ID to invite a friend.
//!
//! They come from the account's own store alone
//! (`MembersCommand::Mentionable` without `full`): opening the dialog asks
//! the homeserver nothing, and no other account's people are listed (D11).
//! What is typed is ranked against their names and then their user IDs, as
//! the composer's completion does. Taking an entry only fills the field;
//! the invite is a press of its own.

use std::collections::{BTreeMap, HashSet};

use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, Context, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window, div,
};
use kyubi_core::completion::{MenuStep, menu_move};
use kyubi_core::composer::{CompletionMenu, EnterKey, EnterStep, enter_step};
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::crypto::Invitee;
use kyubi_matrix::account::members::{Candidate, MembersCommand};
use kyubi_matrix::account::rows::{Membership, RoomKey, UserKey};
use tokio::sync::oneshot;

use super::Workspace;
use super::completion::{local_part, person_name, ranked};
use super::invites::actions;
use super::navigator_view::id_line;
use crate::a11y::{Pressable as _, click_handler};
use crate::theme::{RADIUS_CONTROL, scaled};

/// How many people the dialog lists at once.
const SHOWN: usize = 5;

/// How many direct chats are read for them, the first of the room list.
const CHATS: usize = 60;

/// The height of an entry, in pixels before scaling.
const ENTRY_HEIGHT: f32 = 28.;

/// What the dialog says when the text finds nobody.
pub(super) const NOBODY: &str = "Nobody to suggest. Type the whole user ID, such as @name:server.";

/// Whom an open dialog may suggest, and whom it lists.
#[derive(Default)]
pub(super) struct Suggestions {
    /// Who is in the room, invited to it or banned from it; `None` until
    /// the store has said, and nobody is listed before.
    here: Option<HashSet<UserKey>>,
    /// The people of each direct chat read so far, by its place in the room
    /// list.
    chats: BTreeMap<usize, Vec<Candidate>>,
    /// The people listed.
    listed: Vec<Candidate>,
    /// The place of the selected one.
    selected: Option<usize>,
}

impl Suggestions {
    /// Lists whom `typed` finds. The selection stays on its person while
    /// they are listed (`keep`); after a change of the text it is on the
    /// first, or nowhere while nothing or a whole user ID is typed, which
    /// `enter` then invites as it stands.
    fn list(&mut self, typed: &str, keep: bool) {
        let before = self.selected.and_then(|at| self.listed.get(at));
        let before = before.filter(|_| keep).map(|person| person.user);
        self.listed = self.found(typed);
        let typed = typed.trim();
        let asks = !typed.is_empty() && Invitee::parse(typed).is_none();
        let first = (asks && !self.listed.is_empty()).then_some(0);
        self.selected = before
            .and_then(|user| self.listed.iter().position(|person| person.user == user))
            .or(first);
    }

    /// The people `typed` finds, the best first, without the one whose user
    /// ID it is.
    fn found(&self, typed: &str) -> Vec<Candidate> {
        let typed = typed.trim();
        let Some(here) = &self.here else {
            return Vec::new();
        };
        let mut seen = here.clone();
        let everyone = self.chats.values().flatten();
        let mut all: Vec<Candidate> = everyone
            .filter(|person| seen.insert(person.user) && person.user_id != typed)
            .cloned()
            .collect();
        let query = typed.strip_prefix('@').unwrap_or(typed);
        let mut found = if query.is_empty() {
            all
        } else {
            let mut found = ranked(query, all.clone(), |person| {
                person_name(person).unwrap_or_default()
            });
            let named: HashSet<UserKey> = found.iter().map(|person| person.user).collect();
            all.retain(|person| !named.contains(&person.user));
            // Behind a colon the server is typed, and before it only whom.
            let whole = query.contains(':');
            found.extend(ranked(query, all, |person| {
                let id = &person.user_id;
                if whole {
                    id.trim_start_matches('@').to_owned()
                } else {
                    local_part(id).to_owned()
                }
            }));
            found
        };
        found.truncate(SHOWN);
        found
    }

    /// Whether `typed` is neither a user ID nor finds anybody, once the
    /// store has said who is in the room.
    pub(super) fn finds_nobody(&self, typed: &str) -> bool {
        let typed = typed.trim();
        self.here.is_some()
            && self.listed.is_empty()
            && !typed.is_empty()
            && Invitee::parse(typed).is_none()
    }

    /// What `enter` does: takes the selected person, or sends.
    pub(super) fn enter(&self) -> EnterStep {
        let menu = CompletionMenu {
            entries: self.listed.len(),
            selected: self.selected,
        };
        enter_step(EnterKey::Enter, (menu.entries > 0).then_some(menu))
    }

    /// The names of those listed, without a user ID, and the place of the
    /// selected one, from 1.
    pub(super) fn snap(&self) -> (Vec<String>, Option<usize>) {
        let names = self.listed.iter().map(label).collect();
        (names, self.selected.map(|at| at + 1))
    }
}

/// What a label and a snapshot call a person: no user ID (D92).
fn label(person: &Candidate) -> String {
    person_name(person).unwrap_or_else(|| super::people::UNNAMED_PERSON.to_owned())
}

impl Workspace {
    /// Reads from the store of panel `p`'s account who is in the dialog's
    /// room and whom the account chats with.
    pub(super) fn ask_invitable(
        &self,
        p: u64,
        account: usize,
        room: RoomKey,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let chats = model
            .rooms
            .iter()
            .filter(|e| e.direct && e.room != room && e.membership == Membership::Joined);
        let chats = chats.take(CHATS).map(|e| e.room).enumerate();
        let asked = std::iter::once((None, room)).chain(chats.map(|(at, r)| (Some(at), r)));
        for (at, of) in asked {
            let (done, answer) = oneshot::channel();
            let command = MembersCommand::Mentionable {
                room: of,
                full: false,
                done,
            };
            if model.handle.command(Command::Members(command)).is_err() {
                return;
            }
            cx.spawn(async move |this, cx| {
                let known = answer.await.ok().flatten();
                let _updated = this.update(cx, |this, cx| {
                    let Some((people, typed)) = this.suggesting(p, (account, room), cx) else {
                        return;
                    };
                    match (at, known) {
                        // Without an answer the server says who is there.
                        (None, known) => {
                            let known = known.unwrap_or_default();
                            let all = known.people.iter().chain(&known.banned);
                            people.here = Some(all.map(|person| person.user).collect());
                        }
                        (Some(at), Some(known)) => {
                            people.chats.insert(at, known.people);
                        }
                        (Some(_), None) => return,
                    }
                    people.list(&typed, true);
                    this.data_revision += 1;
                    cx.notify();
                });
            })
            .detach();
        }
    }

    /// Lists whom the changed text of panel `p`'s dialog finds.
    pub(super) fn suggest_people(
        &mut self,
        p: u64,
        at: (usize, RoomKey),
        cx: &mut Context<'_, Self>,
    ) {
        if let Some((people, typed)) = self.suggesting(p, at, cx) {
            people.list(&typed, false);
        }
        self.data_revision += 1;
        cx.notify();
    }

    /// `invite_dialog::SelectNext` and `SelectPrev`.
    pub(super) fn step_invitee(&mut self, step: MenuStep, cx: &mut Context<'_, Self>) {
        let p = self.layout.focused_panel().raw();
        if let Some(people) = self.invites.people_mut(p)
            && !people.listed.is_empty()
        {
            // A place the list does not hold counts as none selected.
            let from = people.selected.unwrap_or(usize::MAX);
            people.selected = Some(menu_move(people.listed.len(), from, step));
            self.data_revision += 1;
            cx.notify();
        }
    }

    /// `invite_dialog::Take`: puts the user ID of `user`, or of the selected
    /// person, in the focused panel's field. Nothing is sent.
    pub(super) fn take_invitee(
        &mut self,
        user: Option<UserKey>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let p = self.layout.focused_panel().raw();
        let person = self.invites.people_mut(p).and_then(|people| {
            let selected = people.selected.and_then(|at| people.listed.get(at));
            match user {
                Some(user) => people.listed.iter().find(|person| person.user == user),
                None => selected,
            }
            .cloned()
        });
        let input = self.invites.input(p);
        let (Some(person), Some(input)) = (person, input) else {
            self.refuse("Refused: select somebody first", cx);
            return;
        };
        input.update(cx, |state, cx| {
            state.set_value(person.user_id, window, cx);
            state.focus(window, cx);
        });
        if let Some(at) = self.invites.place(p) {
            self.suggest_people(p, at, cx);
        }
    }

    /// The people panel `p`'s dialog lists.
    pub(super) fn render_suggestions(
        &self,
        (p, view): (u64, &str),
        (account, room): (usize, RoomKey),
        people: &Suggestions,
    ) -> Option<AnyElement> {
        if people.listed.is_empty() {
            return None;
        }
        let t = &self.tokens;
        let base = format!("kyubi.panel.{view}.{p}.invite.people");
        let count = people.listed.len();
        let chosen = people.selected.and_then(|at| people.listed.get(at));
        let chosen = crate::live_region::selection(
            "kyubi.invite.selection",
            chosen.map(label).as_deref(),
            people.selected.unwrap_or_default(),
            count,
        );
        let rows = people.listed.iter().enumerate().map(|(n, person)| {
            let selected = people.selected == Some(n);
            let named = person_name(person);
            let shown = named.clone().unwrap_or_else(|| person.user_id.clone());
            let avatar = self.sender_face(account, room, person.face, &shown, 20.);
            let id = id_line(person.user_id.clone(), &[&person.user_id], true)
                .flex_1()
                .text_size(scaled(11.5))
                .text_color(t.text_muted);
            div()
                .id(SharedString::from(format!("invitee-{p}-{n}")))
                .role(Role::ListBoxOption)
                .aria_label(label(person))
                .aria_selected(selected)
                .aria_position_in_set(n + 1)
                .aria_size_of_set(count)
                .pressable(
                    format!("{base}.{}", n + 1),
                    click_handler(
                        Some(p),
                        Box::new(actions::Take {
                            user: Some(person.user.0),
                        }),
                    ),
                )
                .debug_selector(|| format!("invitee-{p}-{n}"))
                .cursor_pointer()
                .flex_none()
                .h(scaled(ENTRY_HEIGHT))
                .px(scaled(8.))
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(8.))
                .rounded(RADIUS_CONTROL)
                .when(selected, |d| d.bg(t.selection))
                .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
                .child(avatar.flex_none())
                .children(named.map(|named| {
                    div()
                        .flex_none()
                        .max_w(gpui::relative(0.6))
                        .truncate()
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(t.hashed(person.face.seed))
                        .child(crate::emoji::text(named))
                }))
                .child(id)
        });
        Some(
            div()
                .id(SharedString::from(format!("invitees-{p}")))
                .role(Role::ListBox)
                .aria_label("People you have a direct chat with")
                .accessibility_id(base.clone())
                .flex()
                .flex_col()
                .children(rows)
                .children(chosen)
                .into_any_element(),
        )
    }
}
