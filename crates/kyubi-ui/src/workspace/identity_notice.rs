// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What an encrypted room says of its members' changed identities
//! ([D870, D871](../../../../docs/architecture.md#decision-records);
//! [accounts-and-crypto.md](../../../../docs/accounts-and-crypto.md#when-somebodys-identity-changes)).
//!
//! A bar over the composer of every timeline and thread panel of the room,
//! with a button for each way to settle it. The account decides whom it is
//! about and whether it holds back what is sent
//! (`kyubi_matrix::account::identities`); an answer gives back the identity
//! that was shown, so that it settles no other.

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, Context, InteractiveElement as _, IntoElement as _, MouseButton,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use kyubi_core::identity_change::{Answer, Seen};
use kyubi_core::layout::PanelId;
use kyubi_core::person_block::offers_block;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::crypto::CryptoError;
use kyubi_matrix::account::identities::{
    ChangedPerson, IdentityChange, IdentityCommand, IdentityNotice,
};
use kyubi_matrix::account::person::PersonRef;
use kyubi_matrix::account::rows::UserKey;
use tokio::sync::oneshot;

use super::device_blocks::BLOCK_ALL;
use super::messages_at::MessagesAt;
use super::people::{Naming, joint, label_of, listed};
use super::status::StatusLine;
use super::{Workspace, id_draw, questions};
use crate::accounts::Text;
use crate::assets::{Icon, icon};
use crate::snapshot::IdentitySnap;
use crate::theme::{Mark, OUTLINE, RADIUS_CONTROL, scaled};

/// The ways to settle what a room says of an identity.
pub mod actions {
    gpui::actions!(
        timeline,
        [
            /// Verify the person whose identity the room says has changed.
            VerifyIdentity,
            /// Take note of the changed identities the room tells of. A
            /// verified person's stops counting as verified, and messages
            /// go out again.
            AcceptIdentity,
            /// Block all devices of the people whose identity the room says
            /// has changed, those they add later too. It asks first.
            BlockIdentity,
            /// Block the people the room asks about, and take note of their
            /// changed identities.
            ConfirmBlock,
            /// Block nobody, and leave what the room says as it is.
            CancelBlock,
        ]
    );
}

/// The most people the bar names; of more, it names one fewer and counts
/// the rest.
const NAMED: usize = 3;

/// What the bar says before the people and after them.
struct Words {
    before: &'static str,
    after: String,
}

fn words(notice: &IdentityNotice) -> Words {
    let one = notice.people.len() == 1;
    let held = if notice.holds {
        if one {
            " Nothing encrypted is sent here until you verify them again or go on without."
        } else {
            " Nothing encrypted is sent here until you verify them again, from their profiles, \
             or go on without."
        }
    } else {
        ""
    };
    match notice.change {
        IdentityChange::Broken => Words {
            before: "The identity you had verified has changed: ",
            after: format!(
                ". They may have reset it, or somebody else may be reading along.{held}"
            ),
        },
        IdentityChange::Lapsed => Words {
            before: "Your own identity was reset, so you have no longer verified ",
            after: format!(". Nothing changed on their side.{held}"),
        },
        IdentityChange::Reset => Words {
            before: if one {
                "Identity reset: "
            } else {
                "Identities reset: "
            },
            after: ". This is usual for somebody who lost their devices. Only verifying them \
                    makes sure that it is still them."
                .to_owned(),
        },
    }
}

/// A part of what the bar says.
enum Part<'n> {
    Words(String),
    Person(&'n ChangedPerson),
}

/// What the bar says, in order.
fn parts(notice: &IdentityNotice) -> Vec<Part<'_>> {
    let people = &notice.people;
    let named = if people.len() <= NAMED {
        people.len()
    } else {
        NAMED - 1
    };
    let counted = people.len() - named;
    let parts = named + usize::from(counted > 0);
    let words = words(notice);
    let mut out = vec![Part::Words(words.before.into())];
    for (i, person) in people.iter().take(named).enumerate() {
        out.push(Part::Words(joint(i, parts).into()));
        out.push(Part::Person(person));
    }
    if counted > 0 {
        out.push(Part::Words(format!(" and {counted} others")));
    }
    out.push(Part::Words(words.after));
    out
}

/// The bar's label, by display names alone (D92).
pub(super) fn said(notice: &IdentityNotice) -> String {
    parts(notice)
        .into_iter()
        .map(|part| match part {
            Part::Words(words) => words,
            Part::Person(person) => label_of(&person.person),
        })
        .collect()
}

/// The bar's text as drawn, with the user IDs, which tell people of one name
/// apart.
fn drawn(notice: &IdentityNotice) -> id_draw::Drawn {
    let mut text = Naming::default();
    for part in parts(notice) {
        match part {
            Part::Words(words) => text.say(&words),
            Part::Person(person) => text.name_and_id(&person.person),
        }
    }
    text.drawn()
}

/// The label of what takes note.
const fn accept_label(change: IdentityChange) -> &'static str {
    match change {
        IdentityChange::Reset => "OK",
        IdentityChange::Broken | IdentityChange::Lapsed => "Go on without verifying",
    }
}

/// The question before whoever a notice is about is blocked (D1301).
pub(super) struct BlockAsk {
    /// Where it was asked.
    at: MessagesAt,
    /// The people it names, with the identities that were shown.
    people: Vec<(UserKey, Seen)>,
    /// Whether the user was writing, and goes on once it is answered.
    writing: bool,
}

fn shown(people: &[&ChangedPerson]) -> Vec<(UserKey, Seen)> {
    people.iter().map(|p| (p.person.user, p.seen)).collect()
}

impl Workspace {
    /// The people `notice` is about whom the answer that blocks covers: none
    /// of the user's own accounts (D1301).
    fn blockable<'n>(&self, notice: &'n IdentityNotice) -> Vec<&'n ChangedPerson> {
        let covers = |changed: &&ChangedPerson| {
            let who = PersonRef::of(changed.person.user_id());
            who.is_some_and(|who| offers_block(changed.seen.standing, &self.locals(&who)))
        };
        notice.people.iter().filter(covers).collect()
    }

    /// Whether the focused panel's room offers to block somebody.
    pub(super) fn identity_blocks(&self) -> bool {
        self.identity_in(self.layout.focused_panel())
            .is_some_and(|(_, notice)| !self.blockable(notice).is_empty())
    }

    /// Whom panel `p` asks about before it blocks them. A question about
    /// somebody who stands elsewhere by now is none any more.
    fn identity_ask(&self, p: u64) -> Option<(MessagesAt, Vec<&ChangedPerson>)> {
        let asked = self.timeline_ui.get(&p)?.identity.as_ref()?;
        let (at, notice) = self.identity_in(self.panel_numbered(p)?)?;
        let people = self.blockable(notice);
        (at == asked.at && shown(&people) == asked.people).then_some((at, people))
    }

    /// Drops each question that no longer fits what its panel says, so that
    /// it does not come back with a notice that does. Whoever was writing has
    /// the keys back.
    pub(super) fn reconcile_identity_asks(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let asks = self
            .timeline_ui
            .iter()
            .filter(|(_, ui)| ui.identity.is_some());
        let gone: Vec<u64> = asks.map(|(p, _)| *p).collect();
        for p in gone
            .into_iter()
            .filter(|p| !self.identity_asking(*p))
            .collect::<Vec<_>>()
        {
            self.drop_ask_of(p, window, cx);
        }
    }

    /// Drops the question of panel `p`, which gives up the keys where it has
    /// them.
    fn drop_ask_of(&mut self, p: u64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let ui = self.timeline_ui.get_mut(&p);
        let Some(asked) = ui.and_then(|ui| ui.identity.take()) else {
            return;
        };
        self.data_revision += 1;
        cx.notify();
        if self.layout.focused_panel().raw() != p || !self.holds_focus(p, window, cx) {
            return;
        }
        let here = self.messages_in(p).filter(|at| *at == asked.at);
        match here.filter(|_| asked.writing) {
            Some(at) => self.focus_composer_at(at, window, cx),
            None => self.sync_focus(window, cx),
        }
    }

    /// Whether panel `p` asks before it blocks somebody.
    pub(super) fn identity_asking(&self, p: u64) -> bool {
        self.identity_ask(p).is_some()
    }

    /// `timeline::BlockIdentity`: asks whether to block whom the notice is
    /// about.
    pub(super) fn ask_to_block_identity(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let panel = self.layout.focused_panel();
        let Some((at, notice)) = self.identity_in(panel) else {
            return self.refuse("Refused: no identity changed here", cx);
        };
        let people = shown(&self.blockable(notice));
        if people.is_empty() {
            return self.refuse("Refused: nobody here can be blocked for this", cx);
        }
        if self.question_waits(panel.raw()) {
            return self.refuse(super::link_opener::LINK_WAITS, cx);
        }
        let writing = self.has_a_composers_keys(panel, window, cx);
        self.timeline_ui.entry(panel.raw()).or_default().identity = Some(BlockAsk {
            at,
            people,
            writing,
        });
        self.status = None;
        // The question takes the keys from the composer.
        self.sync_focus(window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// `timeline::ConfirmBlock`.
    pub(super) fn block_identity(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        let asked = self.identity_ask(panel);
        let asked = asked.map(|(at, people)| (at.account, shown(&people)));
        self.drop_identity_ask(window, cx);
        let Some((account, people)) = asked else {
            return self.refuse("Refused: this panel asks about nobody", cx);
        };
        let (done, settled) = oneshot::channel();
        let block = IdentityCommand::Block { people, done };
        self.settle_identity(account, block, settled, Some("The block is set"), cx);
    }

    /// `timeline::CancelBlock`.
    pub(super) fn drop_identity_ask(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel().raw();
        self.drop_ask_of(panel, window, cx);
    }

    /// The question's words.
    fn identity_ask_text(&self, at: MessagesAt, people: &[&ChangedPerson]) -> Text {
        let names: Vec<String> = people.iter().map(|p| label_of(&p.person)).collect();
        let names = listed(&names);
        Text::new(|reader| {
            let through = self.through_account(reader, at.account);
            format!(
                "Block all devices of {names}{through}? {BLOCK_ALL} You can unblock them in \
                 their profile."
            )
        })
    }

    /// What the room `panel` shows says of an identity.
    fn identity_in(&self, panel: PanelId) -> Option<(MessagesAt, &IdentityNotice)> {
        let at = self.messages_at(panel)?;
        let notice = self.accounts.get(at.account)?.identities.get(&at.room)?;
        Some((at, notice))
    }

    /// What the focused panel's room says of an identity: whether something,
    /// and whether it is about one person.
    pub(super) fn identity_told(&self) -> (bool, bool) {
        self.identity_in(self.layout.focused_panel())
            .map_or((false, false), |(_, n)| (true, n.people.len() == 1))
    }

    /// `timeline::VerifyIdentity`.
    pub(super) fn verify_identity(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some((at, notice)) = self.identity_in(self.layout.focused_panel()) else {
            return self.refuse("Refused: no identity changed here", cx);
        };
        let [person] = notice.people.as_slice() else {
            return self.refuse("Refused: verify each of them from their profile", cx);
        };
        let (user, seen) = (person.person.user, person.seen);
        self.ask_to_verify(at.account, user, Some(seen), window, cx);
    }

    /// `timeline::AcceptIdentity`.
    pub(super) fn accept_identity(&mut self, cx: &mut Context<'_, Self>) {
        let Some((at, notice)) = self.identity_in(self.layout.focused_panel()) else {
            return self.refuse("Refused: no identity changed here", cx);
        };
        let answer = match notice.change {
            IdentityChange::Reset => Answer::Dismiss,
            IdentityChange::Broken | IdentityChange::Lapsed => Answer::GoOn,
        };
        let people = notice
            .people
            .iter()
            .map(|p| (p.person.user, p.seen))
            .collect();
        let (done, settled) = oneshot::channel();
        let settle = IdentityCommand::Settle {
            answer,
            people,
            done,
        };
        self.settle_identity(at.account, settle, settled, None, cx);
    }

    /// `verification::NoteIdentity`: the user takes note that the identity
    /// of the focused verification panel's account was replaced.
    pub(super) fn note_own_identity(&mut self, cx: &mut Context<'_, Self>) {
        let Some(account) = self.acting_verification(cx) else {
            return self.refuse("Refused: answer this in the verification panel", cx);
        };
        let Some(shown) = self.verification.replaced(account) else {
            return self.refuse("Refused: this account's identity was not replaced", cx);
        };
        let (done, settled) = oneshot::channel();
        self.settle_identity(
            account,
            IdentityCommand::NoteOwn { shown, done },
            settled,
            None,
            cx,
        );
    }

    /// Sends `command` to `account`. What is said of the identity goes away
    /// when the account says so; a failure is said here, and `said` where it
    /// is done.
    pub(super) fn settle_identity(
        &mut self,
        account: usize,
        command: IdentityCommand,
        settled: oneshot::Receiver<kyubi_matrix::account::crypto::CryptoOutcome>,
        said: Option<&'static str>,
        cx: &mut Context<'_, Self>,
    ) {
        const STOPPED: &str = "Refused: the account has stopped";
        let sent = self
            .accounts
            .get(account)
            .is_some_and(|m| m.handle.command(Command::Identities(command)).is_ok());
        if !sent {
            return self.refuse(STOPPED, cx);
        }
        self.settling_identities += 1;
        cx.spawn(async move |this, cx| {
            let outcome = settled.await;
            let _updated = this.update(cx, |this, cx| {
                this.settling_identities = this.settling_identities.saturating_sub(1);
                match outcome {
                    Ok(Ok(())) => {
                        if let Some(said) = said {
                            this.status = Some(said.into());
                        }
                    }
                    Ok(Err(e)) => {
                        let done = match e {
                            CryptoError::BlockedInPart | CryptoError::BlockedNotSettled => {
                                "Done in part"
                            }
                            _ => "Not done",
                        };
                        this.status = Some(StatusLine::failed(format!("{done}: {e}")));
                    }
                    Err(_) => this.status = Some(STOPPED.into()),
                }
                this.data_revision += 1;
                cx.notify();
            });
        })
        .detach();
    }

    /// The bar over panel `p`'s composer that says whose identity changed,
    /// while it is not settled.
    pub(super) fn render_identity(&self, p: u64) -> Option<AnyElement> {
        let (at, notice) = self.identity_in(self.panel_numbered(p)?)?;
        let t = &self.tokens;
        // Kyubi's own colours, which no theme changes (D885).
        let mark = match notice.change {
            IdentityChange::Broken => Mark::Broken,
            IdentityChange::Lapsed | IdentityChange::Reset => Mark::Careful,
        };
        let color = t.mark(mark, t.surface);
        let base = format!("kyubi.panel.{}.{p}.identity", at.view());
        let verify = match notice.change {
            _ if notice.people.len() != 1 => None,
            IdentityChange::Reset => Some("Verify"),
            IdentityChange::Broken | IdentityChange::Lapsed => Some("Verify again"),
        };
        let verify = verify.map(|label| {
            self.text_button(
                p,
                format!("{base}.verify"),
                label,
                notice.change != IdentityChange::Reset,
                Box::new(actions::VerifyIdentity),
            )
        });
        let accept = {
            let keyed = self.layout.focused_panel().raw() == p;
            let action: Box<dyn Action> = Box::new(actions::AcceptIdentity);
            self.text_button_pressed(
                self.focus_handles.get(&p).cloned().into_iter().collect(),
                format!("{base}.accept"),
                accept_label(notice.change),
                notice.change == IdentityChange::Reset,
                Some(action.boxed_clone()),
                questions::press(p, keyed, action),
            )
        };
        let block = (!self.blockable(notice).is_empty()).then(|| {
            self.text_button(
                p,
                format!("{base}.block"),
                if notice.people.len() == 1 {
                    "Block their devices"
                } else {
                    "Block all their devices"
                },
                false,
                Box::new(actions::BlockIdentity),
            )
        });
        let asked = self.identity_ask(p).map(|(at, people)| {
            let answers = vec![
                questions::Answer::strong("confirm", "Block".to_owned(), actions::ConfirmBlock),
                questions::Answer::cancel(actions::CancelBlock),
            ];
            let text = self.identity_ask_text(at, &people);
            let ids = self.drawn_ids([at.account]);
            self.ask(p, &format!("{base}.ask"), text, answers, &ids)
        });
        let answers = asked.is_none();
        let bar = div()
            .my(scaled(5.))
            .px(scaled(11.))
            .py(scaled(6.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(color)
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap(scaled(8.))
            .child(icon(Icon::ShieldWarning, 14.).text_color(color))
            .child(
                div()
                    .id(SharedString::from(format!("identity-{p}")))
                    .role(if notice.holds {
                        Role::Alert
                    } else {
                        Role::Status
                    })
                    .aria_label(said(notice))
                    .accessibility_id(base)
                    .flex_1()
                    .min_w(scaled(180.))
                    .text_size(scaled(12.))
                    .child(id_draw::wrapped(
                        &drawn(notice),
                        &[],
                        &format!("identity-{p}-text"),
                    )),
            )
            // While the question waits it alone has buttons.
            .when(answers, |bar| {
                // The buttons go to the next line together.
                let buttons = div().flex().flex_wrap().gap(scaled(8.)).max_w_full();
                bar.child(
                    buttons.children(verify).children(block).child(
                        // Whoever is writing goes on writing.
                        div()
                            .flex_none()
                            .on_mouse_down(MouseButton::Left, questions::keep_focus)
                            .child(accept),
                    ),
                )
            });
        Some(
            div()
                .flex()
                .flex_col()
                .child(bar)
                .children(asked)
                .into_any_element(),
        )
    }

    /// What panel `p`'s room says of an identity, for its snapshot.
    pub(super) fn identity_snap(&self, p: u64) -> Option<IdentitySnap> {
        let (_, notice) = self.identity_in(self.panel_numbered(p)?)?;
        Some(IdentitySnap {
            change: notice.change.name(),
            people: notice.people.len(),
            holds: notice.holds,
            blockable: self.blockable(notice).len(),
            asks: self
                .identity_ask(p)
                .map(|(at, people)| self.identity_ask_text(at, &people).label),
        })
    }
}
