// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! People named beside a room's rows: those who have read up to a row
//! (D185) and those who type (D186). A drawn text names each by their
//! display name, or by their user ID in the monospace face and escaped
//! where they set none (D123, D124). A label, a snapshot and the status
//! line never hold a user ID (D92): there such a person is
//! [`UNNAMED_PERSON`].

use std::ops::Range;

use kyubi_matrix::account::rows::Person;

use super::id_draw::{self, Drawn};

/// What a label calls a person whose only name is their user ID.
pub(super) const UNNAMED_PERSON: &str = "someone without a display name";

/// `name` for a text of several names: on one line and in one direction, so
/// that no name forges another line or reorders what follows it. Line
/// breaks and other controls become spaces, and direction controls go.
pub(crate) fn plain_name(name: &str) -> String {
    let kept: String = name
        .chars()
        .filter(|c| {
            !matches!(c, '\u{200E}' | '\u{200F}' | '\u{061C}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
        })
        .map(|c| {
            if c.is_control() || matches!(c, '\u{2028}' | '\u{2029}') {
                ' '
            } else {
                c
            }
        })
        .collect();
    kept.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a label calls `person`.
pub(super) fn label_of(person: &Person) -> String {
    person
        .display_name()
        .map(plain_name)
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| UNNAMED_PERSON.to_owned())
}

/// A text to draw, built up from words and people, which knows where its
/// user IDs stand.
#[derive(Default)]
pub(super) struct Naming {
    text: String,
    ids: Vec<Range<usize>>,
}

impl Naming {
    pub(super) fn say(&mut self, words: &str) {
        self.text.push_str(words);
    }

    /// The text so far.
    pub(super) fn text(&self) -> &str {
        &self.text
    }

    /// How long it is, in bytes.
    pub(super) const fn len(&self) -> usize {
        self.text.len()
    }

    /// Goes on with `other`.
    pub(super) fn join(&mut self, other: Self) {
        let by = self.text.len();
        self.text.push_str(&other.text);
        let moved = other.ids.into_iter().map(|id| id.start + by..id.end + by);
        self.ids.extend(moved);
    }

    pub(super) fn id(&mut self, id: &str) {
        let from = self.text.len();
        self.text.push_str(id);
        self.ids.push(from..self.text.len());
    }

    /// Names `person` by their display name, or by their user ID.
    pub(super) fn name(&mut self, person: &Person) {
        match &person.id {
            Some(id) => {
                let name = plain_name(&person.name);
                if name.is_empty() {
                    self.id(id);
                } else {
                    self.say(&name);
                }
            }
            None => self.id(&person.name),
        }
    }

    /// Names `person` by their display name and their user ID.
    pub(super) fn name_and_id(&mut self, person: &Person) {
        self.name(person);
        if let Some(id) = &person.id
            && !plain_name(&person.name).is_empty()
        {
            self.say(" ");
            self.id(id);
        }
    }

    /// The text for a line of its own.
    pub(super) fn drawn(&self) -> Drawn {
        id_draw::draw_ids(&self.text, &self.ids)
    }
}

/// What comes before item `i` of `of` in a list such as "a, b and c".
pub(super) fn joint(i: usize, of: usize) -> &'static str {
    match i {
        0 => "",
        _ if i + 1 == of => " and ",
        _ => ", ",
    }
}

/// `parts` as "a", "a and b", or "a, b and c".
pub(super) fn listed(parts: &[String]) -> String {
    let mut out = String::new();
    for (i, part) in parts.iter().enumerate() {
        out.push_str(joint(i, parts.len()));
        out.push_str(part);
    }
    out
}

#[cfg(test)]
pub(super) mod tests {
    use kyubi_matrix::account::avatars::Face;
    use kyubi_matrix::account::rows::{Person, UserKey};

    use super::{Naming, UNNAMED_PERSON, label_of, listed, plain_name};

    /// The person with key `user`, by a display name or by their ID alone.
    pub(in crate::workspace) fn person(user: u64, name: Option<&str>, id: &str) -> Person {
        Person {
            user: UserKey(user),
            name: name.unwrap_or(id).to_owned(),
            id: name.map(|_| id.to_owned()),
            face: Face::default(),
        }
    }

    #[test]
    fn a_name_stays_on_its_line_and_in_its_direction() {
        assert_eq!(plain_name("Carol\nDave  Eve"), "Carol Dave Eve");
        assert_eq!(plain_name("a\u{202E}b\u{2066}c\u{200F}"), "abc");
        assert_eq!(plain_name("x\u{2028}y\u{7}z"), "x y z");
        assert_eq!(plain_name(" \n"), "");
    }

    #[test]
    fn a_label_names_nobody_by_their_id() {
        let id = "@dave:example.org";
        assert_eq!(label_of(&person(1, Some("Dave"), id)), "Dave");
        assert_eq!(label_of(&person(1, None, id)), UNNAMED_PERSON);
        assert_eq!(label_of(&person(1, Some("\n"), id)), UNNAMED_PERSON);
    }

    #[test]
    fn a_drawn_text_has_each_id_where_it_stands() {
        let mut text = Naming::default();
        text.say("Read by ");
        text.name_and_id(&person(1, Some("Dave"), "@dave:example.org"));
        text.say(", ");
        text.name(&person(2, None, "@e\u{430}:example.org"));
        let drawn = text.drawn();
        assert!(drawn.text.starts_with("Read by Dave @dave:example.org, @e"));
        // The Cyrillic letter is escaped (D124).
        assert!(drawn.escaped());
        assert!(!drawn.text.contains('\u{430}'));
        assert_eq!(drawn.ids.len(), 2);
    }

    #[test]
    fn a_list_ends_with_and() {
        let of = |n: usize| {
            let parts: Vec<String> = ["a", "b", "c"].map(str::to_owned).into();
            listed(parts.get(..n).unwrap_or_default())
        };
        assert_eq!(of(0), "");
        assert_eq!(of(1), "a");
        assert_eq!(of(2), "a and b");
        assert_eq!(of(3), "a, b and c");
    }
}
