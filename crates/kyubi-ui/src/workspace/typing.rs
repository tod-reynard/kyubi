// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Who is typing in a room, in a line between a timeline panel's rows and
//! its composer (D186,
//! [ui-and-keyboard.md, Who is typing](../../../../docs/ui-and-keyboard.md#who-is-typing)).
//! The line is as tall with nobody typing, so nothing moves when somebody
//! starts. It is not announced (ui-and-keyboard.md, Accessibility).

use gpui::prelude::*;
use gpui::{AnyElement, Role, SharedString, div};
use kyubi_matrix::account::rows::{Person, RoomKey};

use super::people::{Naming, joint, label_of, listed};
use super::{Workspace, id_draw};
use crate::theme::scaled;

/// The line's height, in design pixels.
const LINE: f32 = 18.;

/// The most people the line names; of more, it names one fewer and counts
/// the rest, which are then two at least.
const NAMED: usize = 3;

/// How many of `people` typists the line names, and how many it counts.
fn named(people: usize) -> (usize, usize) {
    if people <= NAMED {
        (people, 0)
    } else {
        (NAMED - 1, people + 1 - NAMED)
    }
}

/// What ends a sentence about `people` typists: what they do.
fn verb(people: usize, bots: bool) -> &'static str {
    match (bots, people) {
        (false, 1) => " is typing…",
        (false, _) => " are typing…",
        (true, 1) => " is preparing a reply…",
        (true, _) => " are preparing replies…",
    }
}

/// Between what people do and what bots do.
const APART: &str = "  \u{b7}  ";

/// The line's label, by display names alone (D92): who of `people` types and
/// which `bots` prepare a reply (D922). None for nobody.
pub(super) fn said(people: &[Person], bots: &[Person]) -> Option<String> {
    let sentence = |(people, bots): (&[Person], bool)| {
        let (by_name, counted) = named(people.len());
        let mut parts: Vec<String> = people.iter().take(by_name).map(label_of).collect();
        if counted > 0 {
            parts.push(format!("{counted} others"));
        }
        format!("{}{}", listed(&parts), verb(people.len(), bots))
    };
    let all = [(people, false), (bots, true)].into_iter();
    let sentences: Vec<String> = all
        .filter(|(people, _)| !people.is_empty())
        .map(sentence)
        .collect();
    (!sentences.is_empty()).then(|| sentences.join(" "))
}

/// The line as drawn.
fn drawn(people: &[Person], bots: &[Person]) -> id_draw::Drawn {
    let mut text = Naming::default();
    let both = !people.is_empty() && !bots.is_empty();
    for (people, bots) in [(people, false), (bots, true)] {
        if people.is_empty() {
            continue;
        }
        if both && bots {
            text.say(APART);
        }
        let (by_name, counted) = named(people.len());
        let parts = by_name + usize::from(counted > 0);
        for (i, person) in people.iter().take(by_name).enumerate() {
            text.say(joint(i, parts));
            text.name(person);
        }
        if counted > 0 {
            text.say(&format!(" and {counted} others"));
        }
        text.say(verb(people.len(), bots));
    }
    text.drawn()
}

impl Workspace {
    /// The people typing in `room`, as `account` was last told.
    pub(super) fn typists(&self, account: usize, room: RoomKey) -> &[Person] {
        self.accounts
            .get(account)
            .and_then(|model| model.typing.get(&room))
            .map_or(&[], Vec::as_slice)
    }

    /// Timeline panel `p`'s line of the people typing in its room.
    pub(super) fn render_typing(&self, p: u64, account: usize, room: RoomKey) -> AnyElement {
        let (bots, people): (Vec<Person>, Vec<Person>) = self
            .typists(account, room)
            .iter()
            .cloned()
            .partition(|person| self.is_bot(account, room, person.user));
        div()
            .flex_none()
            .h(scaled(LINE))
            .px(scaled(28.))
            .flex()
            .flex_row()
            .items_center()
            .text_size(scaled(11.5))
            .text_color(self.tokens.text_muted)
            .debug_selector(|| format!("typing-line-{p}"))
            .children(said(&people, &bots).map(|label| {
                div()
                    .id(SharedString::from(format!("typing-{p}")))
                    .role(Role::Status)
                    .aria_label(label)
                    .accessibility_id(format!("kyubi.panel.timeline.{p}.typing"))
                    .min_w_0()
                    .truncate()
                    .child(id_draw::styled(drawn(&people, &bots), &[]))
                    .debug_selector(|| format!("typing-{p}"))
            }))
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use kyubi_matrix::account::rows::Person;

    use super::super::people::UNNAMED_PERSON;
    use super::super::people::tests::person;
    use super::{drawn, said};

    fn people(n: usize) -> Vec<Person> {
        ["Ann", "Bob", "Cy", "Di", "Ed"]
            .into_iter()
            .zip(1..)
            .take(n)
            .map(|(name, user)| person(user, Some(name), "@p:example.org"))
            .collect()
    }

    /// The label and the drawn line say the same of people with names, and
    /// never count one person alone.
    #[test]
    fn the_line_names_three_people_and_counts_more() {
        assert_eq!(said(&[], &[]), None);
        for (n, line) in [
            (1, "Ann is typing…"),
            (2, "Ann and Bob are typing…"),
            (3, "Ann, Bob and Cy are typing…"),
            (4, "Ann, Bob and 2 others are typing…"),
            (5, "Ann, Bob and 3 others are typing…"),
        ] {
            assert_eq!(said(&people(n), &[]).as_deref(), Some(line));
            assert_eq!(drawn(&people(n), &[]).text, line);
        }
    }

    #[test]
    fn a_user_id_is_drawn_and_never_said() {
        let who = [person(1, None, "@ann:example.org")];
        assert_eq!(drawn(&who, &[]).text, "@ann:example.org is typing…");
        let label = said(&who, &[]).unwrap_or_default();
        assert_eq!(label, format!("{UNNAMED_PERSON} is typing…"));
    }

    /// D922: a bot prepares a reply. The label and the drawn line say the
    /// same but for what parts the two halves.
    #[test]
    fn bots_prepare_replies_beside_people_who_type() {
        for (typing, bots, line) in [
            (0, 1, "Ann is preparing a reply…"),
            (0, 2, "Ann and Bob are preparing replies…"),
            (0, 4, "Ann, Bob and 2 others are preparing replies…"),
            (1, 1, "Ann is typing… Ann is preparing a reply…"),
        ] {
            let (typing, bots) = (people(typing), people(bots));
            assert_eq!(said(&typing, &bots).as_deref(), Some(line));
            assert_eq!(drawn(&typing, &bots).text.replace(super::APART, " "), line);
        }
    }
}
