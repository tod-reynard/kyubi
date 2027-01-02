// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The UI's mirror of each account: its state, its room-list entries, its
//! space tabs and the browsed tab's rooms, and the rows of its open
//! timelines, kept up to date from the actor's events
//! ([architecture.md](../../docs/architecture.md#runtimes-and-threads)).
//! Views reach an account only through its `AccountHandle`; nothing here
//! holds a client, a tokio handle or an SDK stream.
//!
//! Also the actions of the views that show accounts: the account manager's
//! password login, the navigator's rail, tabs, selection and open
//! (D38), the timeline's composer.

#![expect(
    clippy::unsafe_derive_deserialize,
    reason = "the unsafe is in the impls gpui's Action derive generates; these argument structs hold plain strings"
)]

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use eyeball_im::{Vector, VectorDiff};
use gpui::{Action, actions};
use kyubi_core::levels::everyone::{RoomMentions, own_mentions};
use kyubi_core::levels::{Level, RoomLevel};
use kyubi_core::room_tree::SpaceChildren;
use kyubi_core::timeline_list::{ListCall, ListDiff, list_call};
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, Tab, diff_kind};
use kyubi_matrix::account::avatars::{Face, Profile};
use kyubi_matrix::account::edits::RedactRights;
use kyubi_matrix::account::held::Held;
use kyubi_matrix::account::identities::IdentityNotice;
use kyubi_matrix::account::manager::Manager;
use kyubi_matrix::account::own_deleted::DeletedByOther;
use kyubi_matrix::account::put_out::OutOf;
use kyubi_matrix::account::rows::{
    Membership, Person, RoomEntry, RoomKey, RowKey, SpaceTab, TimelineRow,
};
use kyubi_matrix::storage::AcctId;
use schemars::JsonSchema;
use serde::Deserialize;

use crate::heard::HeardNotes;
use crate::workspace::plain_room_name;

/// The account manager `kyubi` hands the UI at startup, as a GPUI global.
pub struct AccountsGlobal(pub Arc<Manager>);

impl gpui::Global for AccountsGlobal {}

/// Log in to an account with a password, as the account manager's form
/// does (accounts-and-crypto.md, Adding an account). `kyubi-ctl fixture
/// login` dispatches it with a fixture user's credentials.
#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = account_manager)]
pub struct AddPassword {
    /// The homeserver URL.
    pub homeserver: String,
    /// The user name or user ID.
    pub user: String,
    /// The password.
    pub password: String,
}

impl std::fmt::Debug for AddPassword {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AddPassword").finish_non_exhaustive()
    }
}

/// Recover an account's device with the recovery key: the actor imports
/// the cross-signing and backup keys from the account's secret storage on
/// its own homeserver, signs the device and downloads the backup
/// (accounts-and-crypto.md, Recovery). `kyubi-ctl fixture login`
/// dispatches it with a seeded user's key; the masked field the account
/// manager will take it from is not built (TODO.md, masked inputs). The
/// snapshot's account `recovery` gives the outcome.
#[derive(Clone, PartialEq, Deserialize, JsonSchema, Action)]
#[action(namespace = account_manager)]
pub struct Recover {
    /// The account's position on the rail, from 1: the `acct:<n>` alias.
    pub account: usize,
    /// The recovery key.
    pub key: String,
}

impl std::fmt::Debug for Recover {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Recover")
            .field("account", &self.account)
            .finish_non_exhaustive()
    }
}

actions!(
    timeline,
    [
        /// Move focus into the timeline's composer.
        FocusComposer,
        /// Select the next row of the timeline.
        SelectNextRow,
        /// Select the previous row of the timeline.
        SelectPrevRow,
        /// Select the oldest loaded row of the timeline; older rows are
        /// asked for while it stands near the start.
        SelectOldestRow,
        /// Select the newest row of the timeline and follow its tail again.
        SelectNewestRow,
        /// Move the selection half a page down the timeline.
        HalfPageDown,
        /// Move the selection half a page up the timeline; older rows are
        /// asked for while it stands near the start.
        HalfPageUp,
        /// Move the selection a page down the timeline.
        PageDown,
        /// Move the selection a page up the timeline; older rows are asked
        /// for while it stands near the start.
        PageUp,
        /// Go to the first message the account had not read when the room
        /// opened. Where the timeline has not loaded it, open an event panel
        /// at the last message read.
        GoToUnread,
        /// Go back to the message that was selected before `escape` or a
        /// jump to an end of the messages chose another. Again, and the
        /// two change places.
        ReturnToRow,
        /// Mark the focused room read up to now, its threads too, without
        /// leaving the place it shows (D431, D521).
        MarkRead,
        /// Go to the next message that mentions the user and has not been on
        /// screen: the first one below, or else the first of all.
        GoToNextMention,
        /// Reply to the selected row: the composer's next message replies
        /// to it. A row decrypted with another account's keys asks first.
        Reply,
        /// Quote the selected row into the composer. A row decrypted with
        /// another account's keys asks first.
        Quote,
        /// Show or hide the selected row's source: its JSON as the server
        /// sent it, its latest edit's, and how it was encrypted. Nothing of
        /// it is written to a log.
        ViewSource,
        /// Show the selected row's source with stand-ins for names, IDs and
        /// words, to look over before it is copied for somebody else
        /// (D1120).
        ViewRedactedSource,
        /// Copy the shown source to the clipboard.
        CopySource,
        /// Copy the selected message's text to the clipboard, with its
        /// formatting beside it (D1330).
        CopyText,
        /// Open the selected message's text read-only, to select a part of
        /// it by key.
        SelectText,
        /// Say in the status line when the selected row was sent, to the
        /// second, and its notes: its shield, edited, pinned, the key pool's
        /// and its send state, as its icons show them.
        ShowRowNotes,
        /// Mention the sender of the selected message in the composer, and
        /// go there.
        MentionSender,
        /// Show who reacted to the selected row, and each reaction large,
        /// or close that again.
        ShowReactions,
        /// Show the emoji of the selected message large, each with its name
        /// and its short codes, or close that again.
        ShowEmoji,
        /// Show what each link of the selected message names: a person with
        /// their picture, a message with its sender and its room, or the
        /// address; or close that again.
        ShowLinks,
        /// Show who has read up to the selected row, and when, or close
        /// that again.
        ShowReaders,
        /// Pick a reaction to the selected row in the emoji picker.
        PickReaction,
    ]
);

/// Add or take back the selected row's `nth` reaction, in the order they
/// are drawn. A row decrypted with another account's keys asks first.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = timeline)]
pub struct ToggleNthReaction {
    /// The reaction's place, from 1.
    pub nth: usize,
}

/// Copy as `ctrl-c` does, without the formatting (D1330): the selected text,
/// the text selected in a field, or else the selected message's.
#[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
#[action(namespace = timeline)]
pub struct CopyPlain {
    /// Copy as `timeline::CopyText` does instead: the selected message's
    /// text, or what is selected of it.
    #[serde(default)]
    pub message: bool,
}

/// React to the selected row with `key`. A row decrypted with another
/// account's keys asks first. `timeline::PickReaction` lists the common
/// ones.
#[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = timeline)]
pub struct React {
    /// The reaction key, such as an emoji.
    #[serde(default = "thumbs_up")]
    pub key: String,
}

/// React to the selected row with the `nth` of your quick reactions, the
/// setting `messages.reactions.quick`, or take that reaction back. A row
/// decrypted with another account's keys asks first.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = timeline)]
pub struct QuickReact {
    /// Its place in the list, from 1.
    pub nth: usize,
}

/// Select the root of the thread the row replies in: the given row, or
/// else the selected one. The root must be loaded.
#[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
#[action(namespace = timeline)]
pub struct SelectThreadRoot {
    /// The row, by its interned key; the selected row when absent.
    #[serde(default)]
    pub row: Option<u64>,
}

/// Go to the message that a row replies to: the given row, or else the
/// selected one. One the panel has not loaded opens in an event panel.
#[derive(Clone, PartialEq, Eq, Debug, Default, Deserialize, JsonSchema, Action)]
#[action(namespace = timeline)]
pub struct GoToReplied {
    /// The row, by its interned key; the selected row when absent.
    #[serde(default)]
    pub row: Option<u64>,
}

/// Select a row of the focused timeline by its interned key, as in its
/// `.row.<k>` ID. What selecting a row through the accessibility tree does.
#[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
#[action(namespace = timeline)]
pub struct SelectRow {
    /// The row's interned key.
    pub row: u64,
}

fn thumbs_up() -> String {
    "\u{1f44d}".to_owned()
}

/// The confirmation before acting on a row the key pool decrypted (D46;
/// accounts-and-crypto.md, Acting on a pooled message).
pub mod pooled_row {
    gpui::actions!(
        pooled_row,
        [
            /// Go on with the reply, quote or reaction on the row decrypted
            /// with another account's keys, as this account.
            Continue,
            /// Open the room in the decrypting account's context instead,
            /// where acting on the row needs no confirmation.
            OpenInDecrypter,
            /// Do nothing.
            Cancel,
        ]
    );
}

/// The confirmation `writing.composer.confirm_send` asks for before a send
/// (accounts-and-crypto.md, Never sending from the wrong account).
pub mod send_as {
    gpui::actions!(
        send_as,
        [
            /// Send as the panel's account, which the dialog names.
            Confirm,
            /// Do not send; the draft stays in the composer.
            Cancel,
        ]
    );
}

/// The question about a long message (ui-and-keyboard.md, Long messages;
/// D670). `send_as::Cancel` goes back to the draft.
pub mod long_message {
    gpui::actions!(
        long_message,
        [
            /// Send the long message as a file.
            SendAsFile,
            /// Send it as a message all the same.
            SendAsMessage,
            /// Remember the answer that follows, in the settings the box
            /// names, or do not.
            ToggleRemember,
        ]
    );
}

/// The question before text copied as one account is pasted as another
/// (accounts-and-crypto.md, Never sending from the wrong account; D351).
pub mod paste {
    gpui::actions!(
        paste,
        [
            /// Paste as the panel's account, which the question names.
            Confirm,
            /// Do not paste.
            Cancel,
        ]
    );
}

/// The composer's actions. A module of their own, beside `timeline`.
pub mod composer {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        composer,
        [
            /// Clear the reply, or leave the composer: what `escape` does
            /// there. The core answers the one step a press does
            /// (`kyubi_core::composer::escape_step`, SL-10): close the
            /// completion menu, cancel the edit, clear the reply target,
            /// or else leave the composer and focus the timeline.
            Leave,
            /// Close or cancel what is open in the composer, as `escape`
            /// does in the `standard` preset: the completion menu, the edit
            /// or the reply, one at a press. The keys stay in the composer.
            Cancel,
            /// Go up a line in the composer, and from its first line to the
            /// newest message, as if the composer were the last lines of the
            /// messages' document: `up` in the `standard` preset (D568).
            Up,
            /// Paste into the message field of the room or thread in view,
            /// from wherever the keyboard is.
            Paste,
            /// Paste the clipboard's plain text, without the formatting that
            /// a paste writes as Markdown (D1331): into the field that has
            /// the keyboard, or into the message field of the room or thread
            /// in view.
            PastePlain,
            /// Leave the composer for the messages above it, and select the
            /// next one, as `j` does there; from the messages it only
            /// selects. The draft, the reply and the edit stay (D860).
            LeaveDown,
            /// Leave the composer for the messages above it, and select the
            /// previous one, as `k` does there (D860).
            LeaveUp,
            /// Select the next entry of the composer's completion menu.
            NextCompletion,
            /// Select the previous entry of the composer's completion menu.
            PrevCompletion,
            /// Complete the word before the caret as a person's name to
            /// mention: what `tab` does in the composer. Without a menu it
            /// opens one, from which a second `tab` takes the selected
            /// entry (`composer::Accept`).
            Complete,
            /// Have the reply that is being written notify the person it
            /// answers, or not: the bell on the reply (D695).
            ToggleReplyBell,
            /// Go to the message that the reply being written answers
            /// (D1251). One the room has not loaded opens in an event panel.
            GoToReplied,
            /// Answer no message any more, and keep what was written.
            CancelReply,
            /// Pick an emoji for the composer from the emoji picker.
            PickEmoji,
            /// Pick a sticker to send from the stickers of the room's image
            /// packs.
            PickSticker,
            /// Open the dialog that drafts a new poll for the room, or
            /// close it and keep the draft (D1050).
            TogglePoll,
            /// Put a `/` in the empty composer, which lists the slash
            /// commands.
            StartCommand,
            /// Offer other words for the misspelled one at the caret, or for
            /// the last one before it (D1386).
            SuggestSpelling,
            /// Go to the next misspelled word of the draft.
            NextMisspelling,
            /// Go to the previous misspelled word of the draft.
            PreviousMisspelling,
            /// Add the misspelled word at the caret, or the last one before
            /// it, to the profile's dictionary (D1385).
            AddToDictionary,
            /// Open the words that you added to your dictionary.
            OpenDictionary,
        ]
    );

    /// Put a word that the composer's menu suggests in the place of the
    /// misspelled one that the menu is of (D1386). It names no word, which
    /// is a part of what somebody writes.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = composer)]
    pub struct UseSuggestion {
        /// The suggestion's place in the menu, from 1.
        pub place: usize,
    }

    /// Run a slash command as if it were typed in the focused composer, and
    /// leave the draft there alone (D462).
    #[derive(Clone, PartialEq, Eq, serde::Deserialize, schemars::JsonSchema, gpui::Action)]
    #[action(namespace = composer)]
    pub struct RunCommand {
        /// The command with its slash, such as `/me waves`.
        pub line: String,
    }

    impl std::fmt::Debug for RunCommand {
        /// What a person wrote is never printed.
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("RunCommand")
                .field("bytes", &self.line.len())
                .finish()
        }
    }

    /// Send the draft: what `enter` does in the composer, or
    /// `secondary-enter` with `secondary`. The core answers whether the
    /// press sends the draft through the panel's account or accepts a
    /// completion (`kyubi_core::composer::enter_step`,
    /// SL-12 and SL-13). With no arguments it is `enter`.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = composer)]
    pub struct Send {
        /// Whether the key is `secondary-enter`, which always sends.
        #[serde(default)]
        pub secondary: bool,
    }

    /// Put an entry of the composer's open completion menu in the draft:
    /// the selected one, or the one at place `entry`, from 1.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = composer)]
    pub struct Accept {
        /// The entry's place, from 1; none takes the selected entry.
        #[serde(default)]
        pub entry: Option<usize>,
    }

    /// Attach a file in a timeline panel: the platform's file dialog asks
    /// for it, or `path` names it (how `kyubi-ctl` attaches one). The file
    /// is processed and reviewed before anything is sent.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = composer)]
    pub struct Attach {
        /// The file to attach; none asks the platform's file dialog.
        #[serde(default)]
        pub path: Option<String>,
    }
}

/// The navigator's actions (D38;
/// [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#navigator)). Each
/// acts through the browsed account only.
pub mod navigator {
    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    gpui::actions!(
        navigator,
        [
            /// Select the next room of the room tree.
            SelectNext,
            /// Select the previous room of the room tree.
            SelectPrev,
            /// Move the space shown up the space rail by one place
            /// (D940).
            MoveSpaceUp,
            /// Move the space shown down the space rail by one place.
            MoveSpaceDown,
            /// Move the browsed account to the left on the account rail by
            /// one place (D941).
            MoveAccountLeft,
            /// Move the browsed account to the right on the account rail by
            /// one place.
            MoveAccountRight,
            /// Put the account rail at the bottom of the navigator, or back
            /// at its top. The choice is a setting, `interface.navigator.account_rail`
            /// (D941).
            ToggleAccountRail,
            /// Browse the next account on the account rail.
            NextAccount,
            /// Browse the previous account on the account rail.
            PrevAccount,
            /// Show the next space tab's rooms.
            NextTab,
            /// Show the previous space tab's rooms.
            PrevTab,
            /// Open the selected room's timeline, through the browsed
            /// account, as a preview in the navigator's target, and focus
            /// it. The next preview replaces it unless it is kept.
            Open,
            /// Open the selected room as a preview and go to its composer,
            /// ready to write. What a click on the room does.
            Write,
            /// Open the selected room, or the messages in the selected
            /// space, in a tab that is kept, in the navigator's target, or
            /// keep its preview. What a double click
            /// on the room does.
            OpenTab,
            /// Open the selected room, or the messages in the selected
            /// space, in a new group right of the target.
            OpenRight,
            /// Open the selected room, or the messages in the selected
            /// space, in a new group below the target.
            OpenBelow,
            /// Open the selected room as a preview, which the next one
            /// replaces, or only bring it forward if it is open. Focus stays
            /// on the navigator.
            Preview,
            /// Show the whole latest message of the selected room in a card
            /// under the list, which then follows the selection, or close
            /// that (D1404).
            ShowLatest,
            /// Unfold the selected space, or open the selected room.
            Expand,
            /// Fold the selected space, or select the space the selected
            /// entry is under.
            Collapse,
            /// Fold or unfold the selected space.
            ToggleFold,
            /// Show the focused panel's room in the navigator: browse its
            /// account and a tab that holds it, unfold the spaces above it
            /// and select it.
            RevealFocused,
            /// Put focus in the navigator's filter field.
            FocusFilter,
            /// Clear the filter and go back to the room tree.
            ClearFilter,
            /// Keep the filter and go back to the room tree.
            LeaveFilter,
            /// Find a room by name: show the navigator, opening it or its
            /// dock if needed, and put focus in its filter field.
            FindRoom,
            /// Show the tab of rooms outside any space, the first of the
            /// strip (D119).
            ShowOutside,
            /// List the navigator's rooms in the next order: by latest
            /// activity, by name, then as each space orders them. The
            /// choice is a setting, `interface.navigator.sort` (D175); on a space's
            /// tab it is that space's own (D450).
            NextSort,
            /// List the shown space's rooms in the account's usual order
            /// again: take away the order the space has of its own (D450).
            UseUsualOrder,
            /// Show each room's latest message under its name in the
            /// navigator, with a larger picture, or go back to one line for
            /// each room. The choice is a setting, `interface.navigator.rows` (D175).
            ToggleRows,
            /// Have the navigator show the open room by itself, whenever
            /// another one is opened or focused, or stop that. The choice
            /// is a setting, `interface.navigator.follow_open_room` (D453).
            ToggleFollow,
            /// Show the tab of direct messages, the second of the strip,
            /// whatever space holds them (D176).
            ShowDirect,
            /// Show the last space tab of the strip (D119).
            ShowLastSpace,
            /// Tick the selected room or space, or take the tick off: leaving
            /// and the acts of the bar take the ticked ones (D1010).
            Mark,
            /// Tick the selected row and the next one, and go there.
            MarkNext,
            /// Tick the selected row and the previous one, and go there.
            MarkPrev,
            /// Tick every room and space the navigator lists, or take their
            /// ticks off once all have one.
            MarkAll,
            /// Take every tick off, of what is not listed now too.
            ClearMarks,
            /// Tick the space whose tab is shown, itself and none of its
            /// rooms, or take its tick off.
            MarkSpace,
            /// Tick every room in the selected space and its subspaces, or
            /// take their ticks off once all have one.
            MarkRoomsUnder,
            /// Tick every room in the space whose tab is shown and in its
            /// subspaces, or take their ticks off once all have one.
            MarkSpaceRooms,
            /// Open every ticked room in a tab, or the selected one.
            OpenMarked,
            /// Mark every ticked room read, or the selected one.
            ReadMarked,
            /// Open the room below the one in view, among the rooms the
            /// room tree draws, as the navigator's preview, and focus it:
            /// the first where the tree does not list the one in view
            /// (D860).
            OpenNextRoom,
            /// Open the room above the one in view, or the last where the
            /// tree does not list it (D860).
            OpenPrevRoom,
        ]
    );

    /// Show the browsed account's space at place `space`, from 1, among
    /// the strip's space tabs, the pinned tabs of rooms outside any
    /// space and of direct messages not counted (D119). The focused panel's account does not change which.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct ShowNthSpace {
        /// The space's place among the strip's spaces, from 1.
        pub space: usize,
    }

    /// Tick a row of the room tree by its interned key, or take the tick
    /// off: what a click on its box does, and one on the row with `ctrl`
    /// (`cmd` on macOS).
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct MarkEntry {
        /// The entry's interned key.
        pub entry: u64,
        /// The interned key of the subspace the entry stands under.
        #[serde(default)]
        pub under: Option<u64>,
    }

    /// Tick everything from the selected row of the room tree to the one of
    /// this interned key: what a click with `shift` does.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct MarkTo {
        /// The entry's interned key.
        pub entry: u64,
        /// The interned key of the subspace the entry stands under.
        #[serde(default)]
        pub under: Option<u64>,
    }

    /// Tick the space of a tab of the rail, or take its tick off: what a
    /// click on the tab with `ctrl` (`cmd` on macOS) does.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct MarkTab {
        /// The space's interned key, as `ShowTab` takes it.
        pub tab: String,
    }

    /// List the navigator's rooms in the order named (D175): on a space's
    /// tab those of that space alone (D450).
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct SetSort {
        /// `recent`, `name` or `space-order`.
        pub sort: kyubi_settings::groups::RoomSort,
    }

    /// Draw the navigator's rows as named (D175).
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct SetRows {
        /// `compact` or `preview`.
        pub rows: kyubi_settings::groups::RoomRows,
    }

    /// Open the messages written in a space itself, as a click on a room
    /// opens the room (D454): of the space selected in the navigator.
    #[derive(Clone, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct OpenMessages {
        /// Open those of the space whose tab the navigator shows instead.
        #[serde(default)]
        pub space: bool,
    }

    /// Browse one account of the rail, by its number.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct BrowseAccount {
        /// The account's number (its `acct:<n>`), which stays when the rail
        /// is arranged.
        pub account: usize,
    }

    /// Browse the account at a place of the account rail (D941).
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct BrowseNthAccount {
        /// The place on the rail, from 1.
        pub place: usize,
    }

    /// Move an account to a place of the account rail (D941). What dropping
    /// it there does.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct MoveAccount {
        /// The account's number (its `acct:<n>`).
        pub account: usize,
        /// Its place afterwards, from 1.
        pub place: usize,
    }

    /// Move a space of the browsed account to a place of the space rail
    /// (D940). What dropping it there does.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct MoveSpace {
        /// The space's interned key, as in its `.tab.<key>` ID.
        pub space: u64,
        /// Its place afterwards, from 1, among the rail's spaces.
        pub place: usize,
    }

    /// Give a space of the browsed account a tab on the space rail (D940).
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct PinSpace {
        /// The space's interned key; the one selected in the navigator's
        /// list when absent.
        #[serde(default)]
        pub space: Option<u64>,
    }

    /// Take a space off the space rail (D940). A top-level one is listed
    /// among the rooms outside spaces from then on.
    #[derive(Clone, PartialEq, Debug, Default, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct UnpinSpace {
        /// The space's interned key; the one shown when absent.
        #[serde(default)]
        pub space: Option<u64>,
    }

    /// Show one of the browsed account's tabs, as in its `.tab.<key>` ID.
    /// What selecting a space tab through the accessibility tree does.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct ShowTab {
        /// `outside`, `direct`, or the space's interned key.
        pub tab: String,
    }

    /// Show the browsed account's space tab at place `tab`, from 1, as the
    /// strip draws them, the tab of rooms outside any space first and the
    /// tab of direct messages second (D104, D176, Q344). The focused panel's account does not change which.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct ShowNthTab {
        /// The tab's place on the strip, from 1.
        pub tab: usize,
    }

    /// Open the room at place `room`, from 1, among the rooms the room tree
    /// draws (subspace rows not counted), as the navigator's preview, and
    /// focus it (D99, D104, Q344). The focused panel's account does not
    /// change which; refused while the browsed tab's rooms are not here.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct OpenNthRoom {
        /// The room's place among the drawn rooms, from 1.
        pub room: usize,
    }

    /// Select a room of the room tree by its interned key, as in its
    /// `.entry.<k>` ID. What selecting an entry through the accessibility
    /// tree does.
    #[derive(Clone, PartialEq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = navigator)]
    pub struct Select {
        /// The entry's interned (account, room) key.
        pub entry: u64,
        /// The key of the subspace the entry stands under, where a room is
        /// listed under several; its first entry when absent.
        #[serde(default)]
        pub under: Option<u64>,
    }
}

/// What a label says for a row's sender who set no display name, whose
/// drawn name is their user ID: no label or snapshot carries a user ID
/// (D92, D25).
pub const UNNAMED_SENDER: &str = "A sender without a display name";

/// What labels call a person whose drawn name is their user ID.
pub const UNNAMED_PERSON: &str = "A person without a display name";

/// A row's sender as labels, announcements and snapshots name them: their
/// display name, or [`UNNAMED_SENDER`] where the drawn name is a user ID.
pub fn sender_label(row: &TimelineRow) -> &str {
    row.display_name().unwrap_or(UNNAMED_SENDER)
}

/// Who reads a text that names an account: it decides which of the
/// account's two names the text takes (D96).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reader {
    /// Someone looking at the window, who reads the account's user ID.
    Eye,
    /// The accessibility tree or a snapshot, which carries no Matrix
    /// identifier (D25, D92) and reads the account's label.
    Tree,
}

/// One text in both the forms [`Reader`] tells apart.
#[derive(Clone)]
pub struct Text {
    /// The text to draw.
    pub drawn: String,
    /// The text of the element's accessible label.
    pub label: String,
}

impl Text {
    /// The text `write` gives each reader.
    pub fn new(write: impl Fn(Reader) -> String) -> Self {
        Self {
            drawn: write(Reader::Eye),
            label: write(Reader::Tree),
        }
    }
}

impl From<String> for Text {
    /// A text that names no account.
    fn from(text: String) -> Self {
        Self {
            drawn: text.clone(),
            label: text,
        }
    }
}

/// One account as the UI mirrors it.
pub struct AccountModel {
    /// Whether the account was removed in this session. Its slot stays,
    /// emptied, so no other account's index, `acct:<n>` or panel moves;
    /// lists, the rail and selections skip it.
    pub removed: bool,
    /// The account's `acct-id`.
    pub acct: AcctId,
    /// The network policy it was started under, which the link opener
    /// gives the core's `link_action_for` (D6; LA-11).
    pub policy: kyubi_core::egress::NetworkPolicy,
    /// The route to the actor.
    pub handle: Arc<dyn AccountHandle>,
    /// The neutral name the registry gave it ("Account N"): what accessible
    /// labels and snapshots call it, where no Matrix identifier may stand
    /// (D92, D96). Text to draw takes [`Self::drawn_name`].
    pub label: String,
    /// Its user ID, from its stored session: what the window draws as its
    /// name (D96). Unknown while the session cannot be read: an account
    /// that is paused or locked. Never in an accessible label, a snapshot
    /// or a log line.
    pub user_id: Option<String>,
    /// The profile it belongs to (D37), whose layers its settings resolve
    /// with.
    pub profile: String,
    /// Its marker's tag, from its settings.
    pub marker: Marker,
    /// The order and the rows its navigator lists its rooms in, as the
    /// settings gave them last (D175).
    pub navigator: kyubi_settings::groups::Navigator,
    /// The order each of the account's spaces has of its own, as the account
    /// reports it and as it is being changed (D450). One is kept for a space
    /// that is gone, since a change to it may still be answered.
    pub space_orders: HashMap<RoomKey, kyubi_core::space_order::SpaceOrder>,
    /// How much each joined room notifies (D500), as the account reported it
    /// last.
    pub levels: HashMap<RoomKey, RoomLevel>,
    /// The rooms where a message to everyone counts as an ordinary one
    /// (D506), as the account reported them last.
    pub ordinary_everyone: HashSet<RoomKey>,
    /// Whether the account is muted by its own level (D504).
    pub muted_by_level: bool,
    /// The rooms that its push rules mute, which stands in for a room's level
    /// until the account has reported it (D500).
    pub silenced: HashSet<RoomKey>,
    /// What it has heard that notifies, for its rooms' numbers (D1240).
    pub heard: HeardNotes,
    /// The homeserver it was added on, for the automation endpoint's
    /// fixture-session check.
    pub homeserver: String,
    /// The latest state.
    pub state: AccountState,
    /// The room-list entries, in the actor's order.
    pub rooms: Vector<RoomEntry>,
    /// The rooms somebody removed the account from or banned it from (D438),
    /// the latest first, as the account's list has them. They are in no
    /// other list here.
    pub out: Vec<OutOf>,
    /// The account's messages that somebody else deleted (D1081), the latest
    /// first, as the account's list has them.
    pub deleted: Vec<DeletedByOther>,
    /// The name and the face of the last rooms that left the list while
    /// the account was invited or asked to join: what a panel still open
    /// on one is called.
    pub gone: Vec<(RoomKey, String, Face)>,
    /// The rows of each open timeline.
    pub timelines: HashMap<RoomKey, Vector<TimelineRow>>,
    /// The other people typing in each room whose timeline is open (D186),
    /// while the account syncs.
    pub typing: HashMap<RoomKey, Vec<Person>>,
    /// The reactions it sent most from this computer, the most used first
    /// (D516).
    pub most_used: Vec<Arc<str>>,
    /// What the account may redact in each room whose timeline is open
    /// (D250), as the actor last said it.
    pub redact_rights: HashMap<RoomKey, RedactRights>,
    /// What holds back a room's sends (D251), for each room where something
    /// does.
    pub held: HashMap<RoomKey, Held>,
    /// What a room says of its members' changed identities (D870), for each
    /// opened room that says something.
    pub identities: HashMap<RoomKey, IdentityNotice>,
    /// Its top-level joined spaces, as the actor's batches leave them:
    /// what the core's `kept_tab_after` reads. The pinned subspaces are
    /// among them, and those taken off the space rail are not (D940).
    pub spaces: Vector<SpaceTab>,
    /// The spaces the navigator's tab strip shows for it (RL-20): the
    /// mirror [`Self::spaces`] once a batch is applied, except while the
    /// list is being replaced, when it keeps what it showed, and while a
    /// move of the user's is on its way, which it shows already.
    pub strip: Vector<SpaceTab>,
    /// Its place among the accounts of its profile: the registry's number
    /// (D941).
    pub order: u32,
    /// How many moves of its spaces the actor has yet to answer.
    pub space_moves: usize,
    /// Its top-level spaces that are not on the rail (D940): the tab of
    /// rooms outside spaces lists them.
    pub outside_spaces: Vec<RoomKey>,
    /// The rooms of the tab the actor last sent changes for.
    pub tab_rooms: Vector<RoomEntry>,
    /// Which tab [`Self::tab_rooms`] belongs to; none before the first.
    pub tab_rooms_for: Option<Tab>,
    /// The direct children of each joined space, which the room tree nests
    /// by.
    pub space_children: Vec<SpaceChildren>,
    /// The account's own Matrix profile, once read: its display name, its
    /// user ID and its avatar.
    pub own_profile: Option<Profile>,
    /// What the account has told of its spaces.
    pub told: Told,
}

/// Whether an account has told what places its rooms in the navigator:
/// until it has, nothing says which tab a room is in.
#[derive(Clone, Copy, Debug, Default)]
pub struct Told {
    /// Its top-level spaces.
    pub spaces: bool,
    /// What its spaces hold.
    pub children: bool,
}

/// What a room without a known name is called where its ID can't stand
/// (D92).
const UNNAMED_ROOM: &str = "A room without a name";

/// What a label, a snapshot or a title calls the room.
pub fn room_label(out: &OutOf) -> String {
    match (out.quiet, out.named) {
        (true, false) => UNNAMED_ROOM.to_owned(),
        // Whoever bans strangers chose the name for them to read.
        (true, true) => plain_room_name(&out.room.name),
        (false, _) => out.room.name.clone(),
    }
}

/// How many rooms [`AccountModel::gone`] keeps.
const MOST_GONE: usize = 32;

impl AccountModel {
    /// Applies a batch of the room list, and notes the rooms it takes out
    /// that the account had yet to join.
    fn apply_rooms(&mut self, diffs: Vec<VectorDiff<RoomEntry>>) {
        let waiting =
            |e: &&RoomEntry| matches!(e.membership, Membership::Invited | Membership::Knocked);
        let before: Vec<_> = self
            .rooms
            .iter()
            .filter(waiting)
            .map(|e| (e.room, e.name.clone(), e.face))
            .collect();
        for diff in diffs {
            diff.apply(&mut self.rooms);
        }
        let listed = |room: RoomKey| self.rooms.iter().any(|e| e.room == room);
        let left: Vec<_> = before.into_iter().filter(|(r, ..)| !listed(*r)).collect();
        if left.is_empty() {
            return;
        }
        self.gone
            .retain(|(room, ..)| left.iter().all(|(r, ..)| r != room));
        self.gone.extend(left);
        let over = self.gone.len().saturating_sub(MOST_GONE);
        self.gone.drain(..over);
    }

    /// The face of a room the account lists, or listed until just now.
    pub fn room_face(&self, room: RoomKey) -> Option<Face> {
        let listed = self.rooms.iter().chain(&self.tab_rooms);
        listed
            .filter(|e| e.room == room)
            .map(|e| e.face)
            .chain(self.gone.iter().filter(|(r, ..)| *r == room).map(|g| g.2))
            .next()
    }

    /// The account's name where the window draws it (D96): its user ID,
    /// which no other account shares as it may a display name, or its label
    /// while the ID is not known. Text to draw only (D92).
    pub fn drawn_name(&self) -> &str {
        self.user_id
            .as_deref()
            .or_else(|| self.own_profile.as_ref().map(|p| p.user_id.as_str()))
            .unwrap_or(&self.label)
    }

    /// [`Self::drawn_name`] where it is the account's user ID, which is
    /// drawn in the monospace face (D123); `None` while it is the label.
    pub fn drawn_id(&self) -> Option<&str> {
        (self.user_id.is_some() || self.own_profile.is_some()).then(|| self.drawn_name())
    }

    /// How much a room notifies, or none until the account has reported it: by
    /// then a room that the push rules mute is known to (D500).
    pub fn level(&self, room: RoomKey) -> Option<Level> {
        let told = self.levels.get(&room).map(|known| known.level);
        told.or_else(|| self.silenced.contains(&room).then_some(Level::Mute))
    }

    /// What a message to everyone in a room counts as (D506): a mention until
    /// the account has said otherwise.
    pub fn room_mentions(&self, room: RoomKey) -> RoomMentions {
        if self.ordinary_everyone.contains(&room) {
            RoomMentions::Ordinary
        } else {
            RoomMentions::Mention
        }
    }

    /// How many unread messages of an entry of its list count as mentions
    /// (NL-11).
    pub fn mentions_in(&self, entry: &RoomEntry) -> u64 {
        own_mentions(
            self.room_mentions(entry.room),
            entry.highlights,
            entry.everyone,
        )
    }

    /// Whether a row of `room` counts as a mention of the account there: one
    /// to everyone alone does only where such messages do.
    pub fn mentioned_in(&self, room: RoomKey, row: &TimelineRow) -> bool {
        let (mentions, everyone) = (u64::from(row.mention), u64::from(row.everyone));
        own_mentions(self.room_mentions(room), mentions, everyone) > 0
    }

    /// The account's name for `reader`.
    pub fn name(&self, reader: Reader) -> &str {
        match reader {
            Reader::Eye => self.drawn_name(),
            Reader::Tree => &self.label,
        }
    }

    /// What the account is called where its avatar stands beside it: its
    /// own display name once it is known, else its drawn name.
    pub fn shown_name(&self) -> &str {
        self.own_profile
            .as_ref()
            .and_then(|p| p.display_name.as_deref())
            .unwrap_or_else(|| self.drawn_name())
    }

    /// Applies one event from the actor.
    pub fn apply(&mut self, event: AccountEvent) {
        match event {
            AccountEvent::State(state) => {
                self.state = state;
                // Without a sync nobody says when somebody stops typing.
                if state != AccountState::Syncing {
                    self.typing.clear();
                }
            }
            AccountEvent::Rooms(diffs) => {
                self.apply_rooms(diffs);
            }
            AccountEvent::Spaces(diffs) => {
                let kinds: Vec<_> = diffs.iter().map(diff_kind).collect();
                for diff in diffs {
                    diff.apply(&mut self.spaces);
                }
                // Every account's strip steps on every batch of its spaces,
                // browsed or not, so it is right when the account is
                // browsed. The core says whether it shows the mirror.
                match kyubi_core::room_list::strip_after(&kinds) {
                    kyubi_core::room_list::StripStep::Show => {
                        // A move that has no answer yet keeps the tabs as
                        // the user put them.
                        if self.space_moves == 0 {
                            self.strip = self.spaces.clone();
                        }
                        self.told.spaces = true;
                    }
                    kyubi_core::room_list::StripStep::Hold => {}
                }
            }
            AccountEvent::OutsideSpaces(spaces) => self.outside_spaces = spaces,
            AccountEvent::SpaceChildren(children) => {
                self.told.children = true;
                self.space_children = children
                    .into_iter()
                    .map(|(space, children)| SpaceChildren {
                        space: space.0,
                        children: children.into_iter().map(|room| room.0).collect(),
                    })
                    .collect();
            }
            AccountEvent::Levels(levels) => self.levels = levels.into_iter().collect(),
            AccountEvent::RoomMentions(rooms) => {
                self.ordinary_everyone = rooms.into_iter().collect();
            }
            AccountEvent::AccountMuted(muted) => self.muted_by_level = muted,
            AccountEvent::Profile(profile) => self.own_profile = Some(profile),
            AccountEvent::ReactionUses(uses) => self.most_used = uses,
            AccountEvent::TabRooms { tab, diffs } => {
                // Every batch applies, so the mirror stays in step with the
                // actor's list; which tab it belongs to is noted beside it.
                for diff in diffs {
                    diff.apply(&mut self.tab_rooms);
                }
                self.tab_rooms_for = Some(tab);
            }
            AccountEvent::Timeline {
                room,
                diffs,
                carried,
            } => {
                let _batch = self.apply_timeline(room, diffs, &carried);
            }
            AccountEvent::Typing { room, people } => {
                // A list on its way when the sync stopped would stand until
                // it is back: nobody says then when somebody stops.
                if people.is_empty() || self.state != AccountState::Syncing {
                    self.typing.remove(&room);
                } else {
                    self.typing.insert(room, people);
                }
            }
            AccountEvent::RedactRights { room, rights } => {
                self.redact_rights.insert(room, rights);
            }
            AccountEvent::Held { room, held } => {
                self.held.remove(&room);
                self.held.extend(held.map(|held| (room, held)));
            }
            AccountEvent::IdentityNotice { room, notice } => {
                self.identities.remove(&room);
                self.identities.extend(notice.map(|notice| (room, notice)));
            }
            // The workspace hands the verifications and the device, recovery
            // and backup states to the account's verification panel before
            // the model sees them (`workspace/verification.rs`), and a
            // failed invite to its room's timelines (`workspace/invites.rs`).
            AccountEvent::Verification { .. }
            | AccountEvent::Recovery(_)
            | AccountEvent::Backup(_)
            | AccountEvent::Device(_)
            // And reads the invitations it shows again (`membership.rs`).
            | AccountEvent::Identities
            | AccountEvent::IdentityReset(_)
            | AccountEvent::OwnIdentity { .. }
            | AccountEvent::NewRecoveryKey(_)
            | AccountEvent::InviteFailed { .. }
            // And the older messages others offer (`workspace/share_history.rs`).
            | AccountEvent::OfferedHistory { .. }
            // And what is shared ahead with invitations to a space
            // (`workspace/share_history/lacking.rs`, `workspace/share_ahead.rs`).
            | AccountEvent::LackingKeys { .. }
            | AccountEvent::SharingAhead(_)
            | AccountEvent::AheadNotNoted { .. }
            // The feature-module gate takes these before the model applies
            // the event (`crate::features`); a service's status is not drawn
            // yet.
            | AccountEvent::ServerFacts(_)
            | AccountEvent::RoomFacts { .. }
            | AccountEvent::RoomSettings { .. }
            // And the workspace the settings of the spaces
            // (`workspace/nav_style.rs`) and live network map pulses
            // (`workspace/network_map.rs`).
            | AccountEvent::SpaceSettings { .. }
            | AccountEvent::NetworkPulse(_)
            | AccountEvent::NetworkChanged
            // The workspace hands a space browser's hierarchy to the browser
            // before the model sees the event.
            | AccountEvent::Hierarchy { .. }
            // And a thread event to its thread panel or thread list.
            | AccountEvent::Threads(_)
            // And a pinned-events list to the panels that show it.
            | AccountEvent::Pins(_)
            // And what became of a message a draft answers to the drafts.
            | AccountEvent::Quotes { .. }
            // And a member list to the members views that show it.
            | AccountEvent::Members(_)
            // And what a room is set to to the Manage views that show it.
            | AccountEvent::Moderation(_)
            // And who asks to join a room, and what became of the account's
            // own requests (`workspace/requests.rs`, `workspace/knocking.rs`).
            | AccountEvent::Requests(_)
            | AccountEvent::Answered(_)
            // And a search's results and what a room is to their views.
            | AccountEvent::Search(_)
            // And where the fetching of old messages stands to its task.
            | AccountEvent::History(_)
            | AccountEvent::RoomInfo(_)
            | AccountEvent::Person(_)
            // And an event-focused timeline to its event panel.
            | AccountEvent::Focused(_)
            // And how a preview of a room stands to its panel.
            | AccountEvent::RoomPreview(_)
            // And an avatar to the window's images (`workspace/avatars.rs`).
            | AccountEvent::Avatar { .. }
            | AccountEvent::AvatarsPutOff { .. }
            | AccountEvent::Preview { .. }
            // And a text file's first lines to its card (`workspace/texts.rs`).
            | AccountEvent::TextPreview { .. }
            // What a file holds too (`workspace/file_facts.rs`).
            | AccountEvent::FileFacts { .. }
            | AccountEvent::OlderPhotos(_)
            // How far an upload is, to the tasks (`workspace/tasks/uploads.rs`).
            | AccountEvent::Upload(_)
            // What the user waits for, to them too (`workspace/tasks/waits.rs`).
            | AccountEvent::Waits(_)
            // And how many keys the setting up of recovery saved.
            | AccountEvent::KeysSaved { .. }
            // And a room's image packs too (`workspace/custom_emoji.rs`).
            | AccountEvent::ImagePacks { .. }
            // And the commands of a room's bots (`workspace/bot_commands.rs`).
            | AccountEvent::BotCommands { .. }
            // And why an account was not started to the status line.
            | AccountEvent::TorRequired
            | AccountEvent::SpaceOrderNotShared
            | AccountEvent::DatabaseShut
            // And a notification's facts to the window's notifier, and what
            // was read, deleted or active to its inbox (`workspace/inbox.rs`).
            | AccountEvent::Notification(_)
            | AccountEvent::ReadUpTo { .. }
            | AccountEvent::ReadThere(_)
            | AccountEvent::Deleted(_)
            | AccountEvent::Activity(_)
            // And what waited there before the start.
            | AccountEvent::Unread(_)
            | AccountEvent::Looks(_)
            // And when messages came in to `workspace/arrived.rs`.
            | AccountEvent::Arrived(_)
            // And the account's timed mutes too (`workspace/quiet.rs`).
            | AccountEvent::Mutes(_)
            // And its removals from rooms (`workspace/put_out.rs`).
            | AccountEvent::PutOut(_)
            | AccountEvent::PutOutNotifies(_)
            | AccountEvent::Invited(_)
            // And its deleted messages (`workspace/own_deleted.rs`).
            | AccountEvent::DeletedByOthers(_)
            | AccountEvent::ServiceStatus { .. } => {}
        }
    }

    /// Applies one batch of a timeline's diffs to its mirror, asking the
    /// core's `list_call` before each diff, with the mirror's length or the
    /// length the last answer gave (TL-1 to TL-3). A diff the core answers
    /// `Unfit` for, and every diff after it in the batch, is applied to
    /// nothing: the mirror is then out of step with the actor's list, which
    /// the caller reports and mends by opening the timeline again. The
    /// answer carries the calls for the lists of the panels that show the
    /// timeline (`workspace/timeline_list.rs`), and the pairs of keys the
    /// actor sent with the batch: (an earlier row's key, the key of the row
    /// that now stands for its event).
    pub fn apply_timeline(
        &mut self,
        room: RoomKey,
        diffs: Vec<VectorDiff<TimelineRow>>,
        carried: &[(RowKey, RowKey)],
    ) -> TimelineBatch {
        let rows = self.timelines.entry(room).or_default();
        let before = rows.iter().map(|r| r.key.0).collect();
        let mut len = rows.len();
        let mut calls = Vec::with_capacity(diffs.len());
        let mut kinds = Vec::with_capacity(diffs.len());
        let mut unfit = false;
        for diff in diffs {
            let step = list_call(len, list_diff(&diff));
            if step.call == ListCall::Unfit {
                unfit = true;
                break;
            }
            kinds.push(diff_kind(&diff));
            diff.apply(rows);
            len = step.len;
            calls.push(step.call);
        }
        TimelineBatch {
            before,
            calls,
            unfit,
            // Whether the applied diffs replaced the list is the core's
            // (EF-10).
            replaced: kyubi_core::timeline::refills_first_screen(&kinds),
            carried: carried.iter().map(|(from, to)| (from.0, to.0)).collect(),
        }
    }

    /// The display name of a room the account lists, was put out of, or
    /// listed until just now.
    pub fn room_name(&self, room: RoomKey) -> String {
        if let Some(listed) = self.rooms.iter().find(|e| e.room == room) {
            return listed.name.clone();
        }
        if let Some(out) = self.out.iter().find(|out| out.room.room == room) {
            return room_label(out);
        }
        let mut gone = self.gone.iter();
        gone.find(|(r, ..)| *r == room)
            .map_or_else(String::new, |(_, name, _)| name.clone())
    }
}

/// What one batch of a timeline's diffs did to the account's mirror
/// ([`AccountModel::apply_timeline`]).
pub struct TimelineBatch {
    /// The keys of the mirror's rows before the batch, oldest first.
    pub before: Vec<u64>,
    /// The core's call on a list of the timeline for each diff applied, in
    /// order.
    pub calls: Vec<ListCall>,
    /// Whether a diff did not fit the mirror (TL-3): it and the rest of the
    /// batch were applied to nothing.
    pub unfit: bool,
    /// Whether the applied diffs replaced the whole list
    /// (`refills_first_screen`, EF-10).
    pub replaced: bool,
    /// The keys the batch's rows took over, by the keys the rows that stood
    /// for the same events had before: a timeline built again gives its
    /// rows new keys.
    pub carried: HashMap<u64, u64>,
}

/// A diff of a timeline's rows as the core reads it: its variant, with the
/// place or the count it carries.
pub fn list_diff<T: Clone>(diff: &VectorDiff<T>) -> ListDiff {
    match diff {
        VectorDiff::Append { values } => ListDiff::Append {
            count: values.len(),
        },
        VectorDiff::Clear => ListDiff::Clear,
        VectorDiff::PushFront { .. } => ListDiff::PushFront,
        VectorDiff::PushBack { .. } => ListDiff::PushBack,
        VectorDiff::PopFront => ListDiff::PopFront,
        VectorDiff::PopBack => ListDiff::PopBack,
        VectorDiff::Insert { index, .. } => ListDiff::Insert { index: *index },
        VectorDiff::Set { index, .. } => ListDiff::Set { index: *index },
        VectorDiff::Remove { index } => ListDiff::Remove { index: *index },
        VectorDiff::Truncate { length } => ListDiff::Truncate { length: *length },
        VectorDiff::Reset { values } => ListDiff::Reset {
            count: values.len(),
        },
    }
}

/// An account marker's look (accounts-and-crypto.md, Account markers):
/// its tag, if one is set. Its colour is the account's identity colour or
/// neutral, never its place in the list (D140), so the marker holds none.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marker {
    /// Its tag (`accounts.names.tag`), when not empty.
    pub tag: Option<String>,
}

impl Marker {
    /// The marker an account's `accounts.names.tag` gives.
    pub fn new(names: &kyubi_settings::groups::AccountNames) -> Self {
        let tag = (!names.tag.0.is_empty()).then(|| names.tag.0.clone());
        Self { tag }
    }
}

/// The state as snapshots and the account manager name it.
pub fn state_name(state: AccountState) -> &'static str {
    kyubi_matrix::account::actor::state_name(state)
}

#[cfg(test)]
mod tests {
    use kyubi_settings::groups::{AccountNames, MarkerTag};

    use super::Marker;

    /// A marker is its tag; an empty tag is none.
    #[test]
    fn marker_tag() {
        assert_eq!(Marker::new(&AccountNames::default()).tag, None);
        let tagged = AccountNames {
            tag: MarkerTag("W".to_owned()),
            ..AccountNames::default()
        };
        assert_eq!(
            Marker::new(&tagged),
            Marker {
                tag: Some("W".to_owned())
            }
        );
    }
}
