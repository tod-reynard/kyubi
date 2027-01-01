// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What can be done to several ticked messages at once (D1011;
//! [ui-and-keyboard.md, Selecting several](../../../../docs/ui-and-keyboard.md#selecting-several)).
//!
//! The acts are those on one message, by the same names and keys: each asks
//! [`Workspace::act_on_ticked`] first, which takes the ticked messages where
//! there are any. An act takes those it can be done to and says how many.
//! Which messages are ticked is `message_ticks.rs`'s.

use gpui::{Action, Context, Window};
use kyubi_core::moderation::Act as People;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::deleting::Which;
use kyubi_matrix::account::links::{LinkCommand, Permalink, Through, permalink_reply};
use kyubi_matrix::account::rows::{RoomKey, RowContent, RowKey, SendState, TimelineRow, UserKey};

use super::acting::{Target, Wanted};
use super::deleting;
use super::link_opener;
use super::message_ticks::Taken;
use super::row_actions::Act;
use super::status::StatusLine;
use super::tick::{act_beside_count, act_on_all};
use super::{Workspace, labels, members};
use crate::{accounts, clipboard};

/// What is said where whatever was ticked is there no more.
const GONE: &str = "Refused: the messages that were selected are gone. Choose again";

/// An act on messages that takes several.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum MessageAct {
    React,
    Copy,
    Links,
    Save,
    Forward,
    Pin,
    Unpin,
    Report,
    Remove,
    Ban,
    Delete,
}

impl MessageAct {
    /// Each, in the order a menu lists them.
    const ALL: [Self; 11] = [
        Self::React,
        Self::Forward,
        Self::Copy,
        Self::Links,
        Self::Save,
        Self::Pin,
        Self::Unpin,
        Self::Report,
        Self::Remove,
        Self::Ban,
        Self::Delete,
    ];

    /// Names its button and its entry in their accessibility IDs, as the
    /// entry of one message does.
    pub(super) const fn id(self) -> &'static str {
        match self {
            Self::React => "react",
            Self::Copy => "copy",
            Self::Links => "link",
            Self::Save => "save",
            Self::Report => "report",
            Self::Forward => "forward",
            Self::Pin => "pin",
            Self::Unpin => "unpin",
            Self::Remove => "remove_sender",
            Self::Ban => "ban_sender",
            Self::Delete => "delete",
        }
    }

    /// What does it; for a feature module's act, its action's name.
    pub(super) fn action(self) -> Result<Box<dyn Action>, &'static str> {
        Ok(match self {
            Self::React => Box::new(accounts::PickReaction),
            Self::Save => Box::new(super::media::actions::Save::default()),
            Self::Report => return Err(super::context_menu::REPORT_EVENT),
            Self::Copy => Box::new(accounts::CopyText),
            Self::Links => Box::new(link_opener::actions::CopyPermalink),
            Self::Forward => Box::new(super::forward::actions::Forward),
            Self::Pin => return Err(super::context_menu::PIN),
            Self::Unpin => return Err(super::context_menu::UNPIN),
            Self::Remove => Box::new(members::actions::RemoveSender),
            Self::Ban => Box::new(members::actions::BanSender),
            Self::Delete => Box::new(super::message_edit::actions::DeleteMessage),
        })
    }

    /// Whether the bar has a button for it. The menu has every act.
    pub(super) const fn is_in_bar(self) -> bool {
        matches!(
            self,
            Self::React | Self::Copy | Self::Save | Self::Forward | Self::Delete
        )
    }

    /// Whether a line stands above it in a menu.
    pub(super) const fn starts_group(self) -> bool {
        matches!(self, Self::Copy | Self::Pin | Self::Report | Self::Delete)
    }

    /// Whether it is about the senders of the messages.
    const fn is_of_senders(self) -> bool {
        matches!(self, Self::Remove | Self::Ban)
    }

    const fn label(self) -> &'static str {
        match self {
            Self::React => "React",
            Self::Copy => "Copy text",
            Self::Links => "Copy links",
            Self::Save => "Save files",
            Self::Report => "Report",
            Self::Forward => "Forward",
            Self::Pin => "Pin",
            Self::Unpin => "Unpin",
            Self::Remove => "Remove",
            Self::Ban => "Ban",
            Self::Delete => "Delete",
        }
    }
}

/// An act, and how many of the ticked messages it takes.
#[derive(Clone, Copy, Debug)]
pub(super) struct Offer {
    pub(super) act: MessageAct,
    /// The messages it can be done to, or the senders.
    may: usize,
    of: usize,
}

impl Offer {
    /// The act's name, and how many it takes.
    pub(super) fn said(self) -> String {
        if self.act.is_of_senders() {
            return self.of_senders();
        }
        act_on_all(self.act.label(), self.may, self.of)
    }

    /// The same beside a text that says how many messages are ticked.
    pub(super) fn beside_count(self) -> String {
        if self.act.is_of_senders() {
            return self.of_senders();
        }
        act_beside_count(self.act.label(), self.may, self.of)
    }

    fn of_senders(self) -> String {
        let label = self.act.label();
        match self.may {
            1 => format!("{label} the sender from room"),
            many => format!("{label} {many} senders from room"),
        }
    }
}

/// Whether the homeserver has the message.
pub(super) fn is_there(row: &TimelineRow) -> bool {
    matches!(row.send_state, SendState::Remote | SendState::Sent)
}

/// The people other than the account who sent `rows`, each once, in the
/// order of their first message.
fn senders<'a>(rows: &[&'a TimelineRow]) -> Vec<(UserKey, &'a TimelineRow)> {
    let mut found: Vec<(UserKey, &TimelineRow)> = Vec::new();
    for row in rows.iter().filter(|row| !row.own) {
        if let Some(user) = row.sender
            && !found.iter().any(|(known, _)| *known == user)
        {
            found.push((user, row));
        }
    }
    found
}

/// Several messages' texts as one: each under its sender's name and its
/// time, with an empty line between two.
fn joined(texts: &[(String, Option<String>, String)]) -> String {
    let block = |(name, time, text): &(String, Option<String>, String)| match time {
        Some(time) => format!("{name}, {time}\n{text}"),
        None => format!("{name}\n{text}"),
    };
    texts.iter().map(block).collect::<Vec<_>>().join("\n\n")
}

/// "1 message", "3 messages".
pub(super) fn messages(n: usize) -> String {
    if n == 1 {
        "1 message".to_owned()
    } else {
        format!("{n} messages")
    }
}

impl Workspace {
    /// The messages among `rows` that `act` can be done to, for account
    /// `account` in `room`.
    fn takes(&self, act: MessageAct, (account, room): (usize, RoomKey), row: &TimelineRow) -> bool {
        let may = |act| {
            self.rights_of(account, room)
                .is_some_and(|rights| rights.refuses_anyone(room, act).is_none())
        };
        match act {
            MessageAct::Copy => matches!(row.content, RowContent::Message { .. }),
            MessageAct::React | MessageAct::Links => is_there(row),
            MessageAct::Report => is_there(row) && !row.own,
            MessageAct::Save => super::media::file_of(row).is_some(),
            // The files of several messages need a review of several.
            MessageAct::Forward => super::forward::is_text(row),
            MessageAct::Pin => is_there(row) && !row.pinned,
            MessageAct::Unpin => row.pinned,
            MessageAct::Remove => !row.own && row.sender.is_some() && may(People::Remove),
            MessageAct::Ban => !row.own && row.sender.is_some() && may(People::Ban),
            // One that was not sent is taken back by itself: nobody else is
            // told, and it needs no request.
            MessageAct::Delete => {
                row.sender.is_some() && is_there(row) && self.may_delete(account, room, row)
            }
        }
    }

    /// The acts that can be done to any of `rows`, ticked in `room` of
    /// account `account`, and to how many.
    pub(super) fn message_offers(
        &self,
        place: (usize, RoomKey),
        rows: &[&TimelineRow],
    ) -> Vec<Offer> {
        let offers = MessageAct::ALL.into_iter().map(|act| {
            let taken = rows
                .iter()
                .copied()
                .filter(|row| self.takes(act, place, row));
            let taken: Vec<&TimelineRow> = taken.collect();
            let may = if act.is_of_senders() {
                senders(&taken).len()
            } else {
                taken.len()
            };
            let of = rows.len();
            Offer { act, may, of }
        });
        offers.filter(|offer| offer.may > 0).collect()
    }

    /// Does `act` to the ticked messages of the focused timeline. False
    /// where it is about the selected message alone, and the caller goes on
    /// with that.
    pub(super) fn act_on_ticked(
        &mut self,
        act: MessageAct,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some((panel, account, room)) = self.focused_timeline() else {
            return false;
        };
        let ticked = match self.messages_taken(panel) {
            Taken::Selected => return false,
            Taken::Ticked(rows) => rows,
            Taken::Nothing => {
                self.refuse(GONE, cx);
                return true;
            }
        };
        let of = ticked.len();
        let rows: Vec<TimelineRow> = ticked
            .into_iter()
            .filter(|row| self.takes(act, (account, room), row))
            .collect();
        if rows.is_empty() {
            self.refuse(none_taken(act), cx);
            return true;
        }
        let place = (account, room);
        match act {
            MessageAct::Copy => self.copy_texts(&rows, of, cx),
            MessageAct::Links => self.copy_permalinks(place, &rows, window, cx),
            MessageAct::Forward => {
                let keys: Vec<RowKey> = rows.iter().map(|row| row.key).collect();
                self.forward_several(panel, keys, window, cx);
            }
            // The picker asks which reaction, and `react_to_ticked` sends it.
            MessageAct::React => self.pick_reaction_to_ticked(window, cx),
            MessageAct::Save => self.save_files(place, &rows, window, cx),
            MessageAct::Pin | MessageAct::Unpin | MessageAct::Report => {
                let act = match act {
                    MessageAct::Pin => Act::Pin,
                    MessageAct::Unpin => Act::Unpin,
                    _ => Act::Report { sender: false },
                };
                self.act_on_several((panel, account, room), &act, &rows, window, cx);
            }
            MessageAct::Remove => self.act_on_senders(People::Remove, place, &rows, window, cx),
            MessageAct::Ban => self.act_on_senders(People::Ban, place, &rows, window, cx),
            MessageAct::Delete => self.delete_several(place, &rows, window, cx),
        }
        true
    }

    /// Reacts with `key` to the ticked messages of timeline panel `panel`.
    pub(super) fn react_to_ticked(
        &mut self,
        panel: u64,
        key: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(shown) = self.panel_numbered(panel)
            && self.refuse_read_only(shown, cx)
        {
            return;
        }
        let place = self.timeline_of(panel);
        let (Some((_, account, room)), Taken::Ticked(rows)) = (place, self.messages_taken(panel))
        else {
            return self.refuse(GONE, cx);
        };
        self.react_to_several((panel, account, room), key, &rows, window, cx);
    }

    /// Puts the texts of `rows` on the clipboard, in the room's order; `of`
    /// were ticked.
    fn copy_texts(&mut self, rows: &[TimelineRow], of: usize, cx: &mut Context<'_, Self>) {
        let texts = rows.iter().filter_map(|row| {
            let RowContent::Message { body, .. } = &row.content else {
                return None;
            };
            let time = row.time.and_then(labels::moment);
            Some((row.sender_name.clone(), time, self.masked_body(row, body)))
        });
        let mut texts: Vec<_> = texts.collect();
        let text = match texts.as_mut_slice() {
            // One message is copied as it is without a tick.
            [(_, _, text)] => std::mem::take(text),
            texts => joined(texts),
        };
        let from = self.focused_origin();
        let what = if texts.len() < of {
            format!("{} of {of} messages", texts.len())
        } else {
            messages(of)
        };
        self.status = Some(StatusLine::copied(
            &what,
            clipboard::copy(&text, from.as_ref(), cx),
        ));
        cx.notify();
    }

    /// Asks the account for the permalink of each of `rows` and puts them on
    /// the clipboard, one a line.
    fn copy_permalinks(
        &mut self,
        (account, room): (usize, RoomKey),
        rows: &[TimelineRow],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Asked first, as for one: the answers come when nothing tells any
        // more who asked.
        if self.copy_withheld("Links", cx) {
            return;
        }
        let panel = self.layout.focused_panel().raw();
        let Some(model) = self.accounts.get(account) else {
            return;
        };
        let mut answers = Vec::with_capacity(rows.len());
        for row in rows {
            let (done, answer) = permalink_reply();
            let command = LinkCommand::Permalink {
                room,
                row: row.key,
                done,
            };
            if model.handle.command(Command::Links(command)).is_err() {
                return self.refuse("Refused: the account is not connected", cx);
            }
            answers.push(answer);
        }
        cx.spawn_in(window, async move |this, cx| {
            let of = answers.len();
            let mut links = Vec::with_capacity(of);
            // They are links to one room, but the members can come between two
            // of them.
            let mut through = Through::Servers;
            for answer in answers {
                if let Ok(Ok(link)) = answer.await {
                    through = through.max(link.through);
                    links.push(link.link);
                }
            }
            let _updated = this.update(cx, |this, cx| {
                if links.is_empty() {
                    this.status =
                        Some("Refused: the account gave no link to these messages".into());
                } else {
                    let what = match links.len() {
                        some if some < of => format!("Links to {some} of {of} messages"),
                        1 => "Permalink".to_owned(),
                        all => format!("{all} links"),
                    };
                    let link = links.join("\n");
                    let links = Permalink { link, through };
                    this.copy_permalink_text(&what, panel, (account, room), links, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks before `rows` are deleted, all in one question.
    fn delete_several(
        &mut self,
        (account, room): (usize, RoomKey),
        rows: &[TimelineRow],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.refuse_read_only(self.layout.focused_panel(), cx) {
            return;
        }
        let listed = rows.iter().filter_map(|row| {
            let by = row.sender?;
            let keys_of = deleting::decrypted_for(row);
            Some(deleting::Message {
                which: Which::Row {
                    room,
                    row: row.key,
                    by,
                    own: row.own,
                    pooled: keys_of.is_some(),
                },
                by: Target::sender(room, by, row),
                at_ms: row.time.unwrap_or(0),
                edit: false,
                refused: None,
                keys_of,
            })
        });
        let wanted = deleting::Wanted {
            account,
            of: deleting::Of::Listed(listed.collect()),
            reason: String::new(),
            yes: false,
            dry: false,
            typed: None,
        };
        self.delete_messages(wanted, window, cx);
    }

    /// Asks about the senders of `rows` as one list, as the member list does
    /// about its ticked members.
    fn act_on_senders(
        &mut self,
        act: People,
        (account, room): (usize, RoomKey),
        rows: &[TimelineRow],
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let rows: Vec<&TimelineRow> = rows.iter().collect();
        let targets = senders(&rows)
            .into_iter()
            .map(|(user, row)| Target::sender(room, user, row))
            .collect();
        self.act_on_people(Wanted::chosen(account, act, targets), window, cx);
    }
}

/// Why `act` takes none of the ticked messages.
const fn none_taken(act: MessageAct) -> &'static str {
    match act {
        MessageAct::Copy => "Refused: none of the selected messages has text to copy",
        MessageAct::React | MessageAct::Links => {
            "Refused: none of the selected messages has been sent"
        }
        MessageAct::Save => "Refused: none of the selected messages has a file",
        MessageAct::Report => "Refused: the selected messages are your own, or not sent yet",
        MessageAct::Forward => {
            "Refused: none of the selected messages is a text this account can forward. Forward \
             a file by itself"
        }
        MessageAct::Pin => "Refused: the selected messages are pinned already",
        MessageAct::Unpin => "Refused: none of the selected messages is pinned",
        MessageAct::Remove => {
            "Refused: this account may not remove the senders of the selected messages"
        }
        MessageAct::Ban => "Refused: this account may not ban the senders of the selected messages",
        MessageAct::Delete => {
            "Refused: this account may delete none of the selected messages, or they were not sent"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::view_tests::message_row;
    use kyubi_matrix::account::rows::UserKey;

    use super::{joined, senders};

    #[test]
    fn copied_texts_stand_under_their_senders() {
        let text = |name: &str, time: Option<&str>, text: &str| {
            (name.to_owned(), time.map(str::to_owned), text.to_owned())
        };
        let texts = [
            text("Aiko", Some("2026-12-26 10:00"), "One\ntwo"),
            text("Ben", None, "Three"),
        ];
        assert_eq!(
            joined(&texts),
            "Aiko, 2026-12-26 10:00\nOne\ntwo\n\nBen\nThree"
        );
    }

    #[test]
    fn a_sender_counts_once_and_the_account_never() {
        let row = |key, user, own| {
            let mut row = message_row(key, false);
            row.sender = Some(UserKey(user));
            row.own = own;
            row
        };
        let rows = [
            row(1, 5, false),
            row(2, 9, true),
            row(3, 4, false),
            row(4, 5, false),
        ];
        let found = senders(&rows.iter().collect::<Vec<_>>());
        let users: Vec<u64> = found.iter().map(|(user, _)| user.0).collect();
        assert_eq!(users, [5, 4]);
    }
}
