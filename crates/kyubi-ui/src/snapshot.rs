// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The semantic snapshot of a workspace (D25): the regions, layout trees,
//! panels and focus, read from the core's layout. No field carries a Matrix
//! identifier; panels are named by `PanelId` and view kind.

/// A window's workspace.
#[derive(Debug)]
pub struct WorkspaceSnap {
    /// `light` or `dark`, or `high-contrast-light` or `high-contrast-dark`.
    pub appearance: &'static str,
    /// The elements that take identity colours, by their key under
    /// `appearance.identity_colours` (D116).
    pub identity_colours: Vec<&'static str>,
    /// `interface.panels.focus_mark`: `room`, `accent`, `neutral`, `dim`,
    /// `tab-only` or `off` (D117, D493, D1223).
    pub focus_mark: &'static str,
    /// Centre, left, right, bottom.
    pub regions: Vec<RegionSnap>,
    /// The focused group, `index.generation`.
    pub focus_group: String,
    /// The focused panel's `PanelId`.
    pub focus_panel: u64,
    /// The zoomed group, if any.
    pub zoomed: Option<String>,
    /// How many edits have succeeded.
    pub revision: u64,
    /// Bumped by every change to account data.
    pub data_revision: u64,
    /// Operations the UI waits on that are in flight.
    pub busy: usize,
    /// The accounts, in the order they were added.
    pub accounts: Vec<AccountSnap>,
    /// The labels hint mode shows, while it runs, and the key badges on
    /// screen while a modifier is held.
    pub hints: Vec<HintSnap>,
    /// What the live-region announcer says now, if anything.
    pub announcement: Option<String>,
    /// The process's desktop notifications.
    pub notifications: NotificationsSnap,
    /// The message being sent to several rooms (D132), or being prepared.
    pub broadcast: Option<crate::workspace::BroadcastSnap>,
    /// The media viewer, while it is open (D301).
    pub viewer: Option<ViewerSnap>,
    /// The question before people are acted on, while it is open (D470).
    pub acting: Option<crate::workspace::ActingSnap>,
    /// The question before several messages are deleted.
    pub deleting: Option<crate::workspace::DeletingSnap>,
    /// The question before a request to join, while it is open (D740).
    pub knock: Option<crate::workspace::KnockSnap>,
    /// The question before older messages are shared, while it is open
    /// (D1100).
    pub sharing: Option<crate::workspace::SharingSnap>,
    /// The requests to join that the accounts may answer (D742).
    pub requests: Vec<crate::workspace::RequestsSnap>,
    /// The question whether a theme's fonts may be used, while it is there
    /// (D1006).
    pub theme_fonts: Option<crate::workspace::ThemeFontsSnap>,
}

/// The open media viewer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewerSnap {
    /// The panel whose image it shows.
    pub panel: u64,
    /// The row the image is in, by its interned key; none for the picture of
    /// a person view.
    pub row: Option<u64>,
    /// `loading`, `shown`, `too_large`, `held`, `not_text` or `failed`; of a
    /// video `ready`, `playing`, `paused`, `waiting`, `done` or `cut_short`,
    /// where the rest of it didn't come, in place of `shown`.
    pub image: &'static str,
    /// `plays`, `holds`, `ended` or `still`.
    pub motion: &'static str,
    /// What a text file is shown as: `text`, or for a Markdown file
    /// `document` or `source`; none for an image, and until it is there.
    pub text: Option<&'static str>,
    /// The number of the line at the top of a text file; none while a
    /// document is shown.
    pub line: Option<u32>,
    /// Where a video is and how long it is, in milliseconds.
    pub time: Option<(u64, Option<u64>)>,
    /// How loud videos play, in hundredths, and whether they are muted.
    pub volume: Option<(u8, bool)>,
    /// The scale in thousandths of a device pixel for each image pixel; none
    /// while the image is fitted to the window.
    pub scale: Option<u32>,
    /// Its place among the panel's images and text files, from 1; none once its row has
    /// left the loaded ones.
    pub nth: Option<usize>,
    /// How many images and text files the panel has loaded.
    pub count: usize,
}

/// How the process delivers desktop notifications, and how many went
/// each way (`crate::notify`).
#[derive(Debug)]
pub struct NotificationsSnap {
    /// `system` or `withheld` (an automation session).
    pub delivery: &'static str,
    /// How many were posted to the operating system.
    pub posted: u64,
    /// How many the core said to show and were withheld.
    pub withheld: u64,
    /// Whether "do not disturb" is on.
    pub do_not_disturb: bool,
    /// The taskbar's icon, whose total is the window title's too.
    pub icon: crate::taskbar::IconSnap,
    /// The latest notification the notifier decided to show, posted or
    /// withheld: its title and body as the core's `posted_text` gave them.
    pub latest: Option<(String, String)>,
    /// The timed mutes that hold, and the dialog about them.
    pub quiet: QuietSnap,
}

/// Timed mutes and the dialog of mutes and of "Does this notify?" (D340,
/// D342).
#[derive(Debug, Default)]
pub struct QuietSnap {
    /// How many accounts are muted for a while.
    pub accounts: usize,
    /// How many rooms are, over all accounts.
    pub rooms: usize,
    /// The open dialog.
    pub dialog: Option<QuietDialogSnap>,
}

/// The dialog of mutes and of "Does this notify?".
#[derive(Debug, PartialEq, Eq)]
pub struct QuietDialogSnap {
    /// Its title, which may name a room or an account.
    pub title: String,
    /// What it says, a line for each paragraph.
    pub text: String,
    /// Its buttons, by ID, in order.
    pub choices: Vec<&'static str>,
    /// The button of the level that is set, in the dialog of the levels.
    pub current: Option<&'static str>,
    /// Its checkboxes that are ticked.
    pub ticked: Vec<&'static str>,
    /// Which button is selected.
    pub selected: usize,
}

/// One label of hint mode, or a key badge, and what it names.
#[derive(Clone, Debug)]
pub struct HintSnap {
    /// The label's letters, or what a key badge says (D861).
    pub label: String,
    /// The target, by its `accessibility_id`: `kyubi.group.<index.generation>`
    /// for a tab group, and for any other element that can be pressed the
    /// id it carries in the accessibility tree (D122).
    pub target: String,
}

/// One region.
#[derive(Debug)]
pub struct RegionSnap {
    /// `centre`, `left`, `right` or `bottom`.
    pub region: &'static str,
    /// `shown`, `hidden` or `auto_hide`.
    pub visibility: &'static str,
    /// Size in text units; 0 for the centre.
    pub size: u32,
    /// The tree, or none for an empty dock.
    pub tree: Option<NodeSnap>,
}

/// One node of a layout tree.
#[derive(Debug)]
pub enum NodeSnap {
    /// A split.
    Split {
        /// `index.generation`.
        id: String,
        /// `horizontal` or `vertical`.
        axis: &'static str,
        /// Basis points.
        weights: Vec<u32>,
        /// The children.
        children: Vec<NodeSnap>,
    },
    /// A tab group.
    TabGroup {
        /// `index.generation`.
        id: String,
        /// The panels in tab order.
        panels: Vec<PanelSnap>,
        /// The active tab's index.
        active: usize,
        /// Whether it is collapsed.
        collapsed: bool,
    },
}

/// One panel.
#[derive(Debug)]
pub struct PanelSnap {
    /// Its `PanelId`.
    pub id: u64,
    /// Its view kind.
    pub view: &'static str,
    /// Its accessible label: the view's title, with the names of the
    /// account, the room or the person it is about.
    pub label: String,
    /// Whether the label is the view kind's own title, which names nobody.
    /// Any other may hold a name, so only this one is no secret.
    pub plain_label: bool,
    /// Whether it is a preview, which the next preview replaces (D99).
    pub preview: bool,
    /// Whether its tab says that something is unread there, by a dot or a
    /// number (D505).
    pub unread: bool,
    /// The number on its tab: the unread mentions and keywords.
    pub mentions: u64,
    /// Its view model, for the views that have one.
    pub model: Option<ModelSnap>,
}

/// One account.
#[derive(Debug)]
pub struct AccountSnap {
    /// Its position, from 1: the `acct:<n>` alias.
    pub index: usize,
    /// Its `acct-id`.
    pub id: String,
    /// Its label.
    pub label: String,
    /// Its state, such as `syncing`.
    pub state: &'static str,
    /// How many rooms it lists.
    pub rooms: usize,
    /// How its last `account_manager::Recover` went: `recovering`,
    /// `recovered` or `failed`; none before one.
    pub recovery: Option<&'static str>,
    /// The encryption states its marker shows: `unverified_device`,
    /// `recovery_not_set_up`, `recovery_incomplete`.
    pub marks: Vec<&'static str>,
}

/// A panel's view model.
#[derive(Debug)]
pub enum ModelSnap {
    /// The navigator (D38): its account rail, the browsed account's space
    /// tabs and the chosen tab's rooms.
    Navigator {
        /// The browsed account's position, from 1; none before any account.
        account: Option<usize>,
        /// One marker per account of the window's profile, in rail order.
        rail: Vec<RailSnap>,
        /// The pinned tab, then the space tabs.
        tabs: Vec<TabSnap>,
        /// The text in the filter field.
        filter: String,
        /// The order the rooms are listed in: the value of `interface.navigator.sort`
        /// for the browsed account, or for the space shown (D450).
        sort: &'static str,
        /// Whether that order is the shown space's own.
        sort_own: bool,
        /// The value of `interface.navigator.rows` for the browsed account.
        rows: &'static str,
        /// The dialog that creates or joins, while it is open in place of
        /// the rows (D177).
        create: Option<crate::workspace::CreateJoinSnap>,
        /// The question before a room is left, while it waits (D280).
        leaving: Option<crate::workspace::LeavingSnap>,
        /// The question about several rooms (`room_commands.rs`).
        rooms: Option<crate::workspace::RoomsSnap>,
        /// The rows shown: the chosen tab's rooms and subspaces as a tree,
        /// or what the filter lists.
        entries: Vec<EntrySnap>,
        /// The report dialog, while it is open (`reporting::ReportRoom`).
        report: Option<ReportSnap>,
    },
    /// A timeline's rows and composer.
    Timeline {
        /// The account's position, from 1.
        account: usize,
        /// The account's label, as its marker shows it.
        account_label: String,
        /// The room's interned key.
        room: u64,
        /// The room's display name.
        room_name: String,
        /// The loaded rows, oldest first, without virtual rows.
        rows: Vec<RowSnap>,
        /// How many other people are typing in the room (D186).
        typing: usize,
        /// How many characters the draft holds.
        draft_chars: usize,
        /// The selected row's key.
        selected: Option<u64>,
        /// Whether the selected row is drawn as selected: only while the
        /// panel's list holds the keys, as of the last frame.
        selection_shown: bool,
        /// The key of the row the next message replies to.
        reply_to: Option<u64>,
        /// What the bell on the reply says, while one is shown (D695):
        /// `notifies` or `silent`.
        reply_bell: Option<&'static str>,
        /// The key of the row the composer edits.
        editing: Option<u64>,
        /// The question before a deletion, while it waits.
        deletion: Option<Box<DeletionSnap>>,
        /// What holds back the sends of the room, while something does.
        unsent: Option<UnsentSnap>,
        /// What the room says of its members' changed identities, until it
        /// is settled.
        identity: Option<IdentitySnap>,
        /// The composer's completion menu, while it is open.
        completion: Option<Box<CompletionSnap>>,
        /// The mode of the composer, with Vim's keys (`controls.keyboard.preset`).
        vim: Option<VimSnap>,
        /// The slash command the composer holds, while it holds one.
        command: Option<Box<crate::workspace::CommandSnap>>,
        /// The question before rooms are joined or left by a command.
        rooms: Option<Box<crate::workspace::RoomsSnap>>,
        /// The emoji picker, while it is open over this panel.
        emoji_picker: Option<Box<EmojiPickerSnap>>,
        /// The pinned-events list above the rows, while it is shown.
        pinned: Option<PinnedSnap>,
        /// The report dialog, while it is open.
        report: Option<ReportSnap>,
        /// The confirmation before acting on a pooled row, while it waits.
        confirm: Option<ConfirmSnap>,
        /// The confirmation `writing.composer.confirm_send` asks for, while a send
        /// waits for it.
        send_as: Option<SendAsSnap>,
        /// The question about a long message, while it waits (D670).
        long_message: Option<LongMessageSnap>,
        /// Whether the room is read-only for the account, so that a notice
        /// stands in place of the composer (D350).
        read_only: bool,
        /// The question before text copied as another account is pasted,
        /// while it waits (D351).
        paste: Option<String>,
        /// A link's question, while it waits (`link_opener.rs`).
        link: Option<LinkAskSnap>,
        /// The poll dialog, while it is open (polls module).
        poll: Option<crate::workspace::PollDraftSnap>,
        /// The attachment review dialog, while it is open.
        attachment: Option<Box<crate::workspace::ReviewSnap>>,
        /// The invite dialog, while it is open.
        invite: Option<Box<crate::workspace::InviteSnap>>,
        /// The room's failed invites through the panel's account, oldest
        /// first, each waiting for the user's choice (Q70).
        failed_invites: Vec<crate::workspace::FailedInviteSnap>,
        /// The older messages that others offer in the room (D1101).
        offered_history: Vec<crate::workspace::OfferedHistorySnap>,
        /// The people the account invited to the room's space who lack keys
        /// that Kyubi did not send them (D1105).
        lacking_keys: Option<crate::workspace::LackingKeysSnap>,
        /// The invitation the panel shows in the place of its rows, or the
        /// account's request to join (D280).
        invitation: Option<Box<crate::workspace::InvitationSnap>>,
        /// What stands in place of the message field where the account was
        /// put out of the room (D438).
        put_out: Option<crate::workspace::PutOutSnap>,
        /// The question before the room is left, while it waits.
        leaving: Option<Box<crate::workspace::LeavingSnap>>,
        /// The member sidebar, while it is shown: the `Members` model of
        /// the panel's room, without the report dialog, which is the
        /// panel's.
        members: Option<Box<Self>>,
        /// The room's threads, while they are drawn at the timeline's side.
        threads: Option<Box<Self>>,
    },
    /// A settings editor: its context, its edited scope and its rows.
    Settings {
        /// The account's position, from 1; none for a window's editor.
        account: Option<usize>,
        /// The interned key of the room or space it is for, if it is for one
        /// and a list or a panel has named it.
        room: Option<u64>,
        /// Whether it asks before it resets the room's own settings.
        resetting: bool,
        /// Each scope it can edit, by name, and whether it is the edited one.
        targets: Vec<(String, bool)>,
        /// The edited file's format: `jsonc`, `toml` or `yaml`.
        format: &'static str,
        /// The YAML style notice (D40), while the edited file is YAML.
        notice: Option<String>,
        /// Whether the value field is open.
        editing: bool,
        /// How many characters the value field holds.
        draft_chars: usize,
        /// The value selected in the open list of a setting's values.
        choosing: Option<String>,
        /// What is searched for.
        search: String,
        /// How many settings there are, listed or not.
        total: usize,
        /// The editor's last message, and whether it reports a failure.
        message: Option<(String, bool)>,
        /// What is said of the settings shown while they are open in a text
        /// editor.
        text_edit: Option<TextEditSnap>,
        /// The areas folded in the list of sections, by name.
        folded: Vec<&'static str>,
        /// The settings the search lists, in the editor's order.
        rows: Vec<SettingRowSnap>,
    },
    /// A space browser (features-and-mscs.md, Spaces): one space's
    /// children, browsed as one account.
    SpaceBrowser {
        /// The account's position, from 1: the panel's account.
        account: usize,
        /// That account's label.
        account_label: String,
        /// The space, as the window interns it; kept when the panel browses
        /// as another account.
        space: u64,
        /// The space's display name, once its first page loaded.
        space_name: String,
        /// `more`, `loading`, `end` or `failed`.
        paging: &'static str,
        /// How many more rooms the space names, of which nothing is known
        /// yet.
        waiting: usize,
        /// The children with a row, in the space's order.
        entries: Vec<SpaceEntrySnap>,
        /// The room key of the child the browser asks to join, while it
        /// waits.
        confirm: Option<u64>,
        /// A child's summary, while the browser shows it.
        preview: Option<SpacePreviewSnap>,
        /// The leave question, while it waits.
        leave: Option<SpaceLeaveSnap>,
        /// An edit of the space's children, while it waits.
        edit: Option<SpaceEditSnap>,
    },
    /// A thread panel (features-and-mscs.md, Threads): one thread's rows and
    /// composer, seen through one account.
    Thread {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// The room's interned key.
        room: u64,
        /// The room's display name.
        room_name: String,
        /// The thread's interned key.
        thread: u64,
        /// The root's sender and text, once the thread loaded.
        root: Option<(String, String)>,
        /// The loaded rows, oldest first, the root among them.
        rows: Vec<RowSnap>,
        /// How many characters the draft holds.
        draft_chars: usize,
        /// The selected row's key.
        selected: Option<u64>,
        /// The key of the message of the thread that the next one replies to.
        reply_to: Option<u64>,
        /// What the bell on the reply says, while one is shown (D695):
        /// `notifies` or `silent`.
        reply_bell: Option<&'static str>,
        /// The report dialog, while it is open.
        report: Option<ReportSnap>,
        /// The confirmation before acting on a pooled row, while it waits.
        confirm: Option<ConfirmSnap>,
        /// `unavailable`, `unknown`, `unsubscribed` or `subscribed`.
        subscription: &'static str,
        /// Whether subscribing is offered here (TH-11).
        subscription_offered: bool,
        /// The thread's mark: `none`, `quiet`, `unread` or `mention`.
        mark: &'static str,
        /// What the thread adds to its room's count.
        count: u64,
        /// Its unread mentions.
        mentions: u64,
        /// The key of the row the composer edits.
        editing: Option<u64>,
        /// The question before a deletion, while it waits.
        deletion: Option<Box<DeletionSnap>>,
        /// What holds back the sends of the room, while something does.
        unsent: Option<UnsentSnap>,
        /// What the room says of its members' changed identities, until it
        /// is settled.
        identity: Option<IdentitySnap>,
        /// The composer's completion menu, while it is open.
        completion: Option<Box<CompletionSnap>>,
        /// The mode of the composer, with Vim's keys (`controls.keyboard.preset`).
        vim: Option<VimSnap>,
        /// The slash command the composer holds, while it holds one.
        command: Option<Box<crate::workspace::CommandSnap>>,
        /// The question before rooms are joined or left by a command.
        rooms: Option<Box<crate::workspace::RoomsSnap>>,
        /// The emoji picker, while it is open over this panel.
        emoji_picker: Option<Box<EmojiPickerSnap>>,
        /// The confirmation `writing.composer.confirm_send` asks for, while a reply
        /// waits for it.
        send_as: Option<SendAsSnap>,
        /// The question about a long message, while it waits (D670).
        long_message: Option<LongMessageSnap>,
        /// Whether the room is read-only for the account, so that a notice
        /// stands in place of the composer (D350).
        read_only: bool,
        /// What stands there where the account was put out of the room
        /// (D438).
        put_out: Option<crate::workspace::PutOutSnap>,
        /// The question before text copied as another account is pasted,
        /// while it waits (D351).
        paste: Option<String>,
        /// The question a link asks before it opens, while it waits.
        link: Option<LinkAskSnap>,
        /// The attachment review dialog, while it is open.
        attachment: Option<Box<crate::workspace::ReviewSnap>>,
    },
    /// A members view of (account, room): the members of the membership
    /// shown that the filter keeps, by the actor's interned key, in the
    /// core's order, and the report dialog while it is open.
    Members {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// The room's interned key.
        room: u64,
        /// The room's display name.
        room_name: String,
        /// `loading`, `shown` or `failed`.
        state: &'static str,
        /// The membership shown: `joined`, `invited`, `left` or `banned`.
        membership: &'static str,
        /// The filter's text; empty for no filter.
        filter: String,
        /// The members shown, in the core's order (`member_order`).
        members: Vec<MemberSnap>,
        /// The selected member's key.
        selected: Option<u64>,
        /// The report dialog, while it is open (`reporting::ReportUser`).
        report: Option<ReportSnap>,
        /// The question before a new direct chat with a member, while it
        /// waits (`room::StartDm`).
        chat: Option<ChatAskSnap>,
    },
    /// A Manage view of (account, room): what the room is set to, line by
    /// line, and the changes that wait to be saved. No server's name and no
    /// text another person wrote is in it.
    Manage {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// The room's interned key.
        room: u64,
        /// The room's display name.
        room_name: String,
        /// `loading`, `shown` or `failed`.
        state: &'static str,
        /// Whether it is a space.
        space: bool,
        /// The lines, in order.
        lines: Vec<ManageLineSnap>,
        /// The selected line's place, from 0.
        selected: usize,
        /// How many changes wait to be saved.
        changes: usize,
        /// How far a save is: `checking`, `asked` or `saving`. Or how far an
        /// upgrade of the room is: `upgrade_looking`, `upgrade_asked` or
        /// `upgrade_running`.
        saving: Option<&'static str>,
        /// What the question before a save warns of, each by its name.
        questions: Vec<&'static str>,
        /// How many reasons are shown why something was not saved.
        problems: usize,
        /// What moderators did, while that is shown in place of the lines.
        history: Option<ManageHistorySnap>,
    },
    /// A page that sets several rooms together (D1020): its lines, or the
    /// list of changes that waits for an answer. No value somebody wrote is
    /// in it.
    SeveralRooms {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// `everyone` for what everyone in the rooms sees, `mine` for
        /// Kyubi's own settings.
        side: &'static str,
        /// The interned keys of the rooms it is about.
        rooms: Vec<u64>,
        /// Whether the rooms' values were read.
        read: bool,
        /// The lines, in order.
        lines: Vec<SeveralLineSnap>,
        /// The place of the selected line, or change, from 0.
        selected: usize,
        /// How many settings would be changed.
        settings: usize,
        /// How far the list of changes is: `asking`, `making` or `made`.
        review: Option<&'static str>,
        /// The list's changes, in order.
        changes: Vec<SeveralRowSnap>,
        /// How many of them are to be made.
        to_make: usize,
    },
    /// A search view (D360, D892): the messages of one room, of every room of
    /// the account or of every account that hold the query, newest first.
    Search {
        /// The position of the panel's account, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// How far it looks: `room`, `account` or `all`.
        scope: &'static str,
        /// How many accounts are not searched, as they are paused or stopped.
        left_out: usize,
        /// The room searched, by its interned key; none for every room.
        room: Option<u64>,
        /// That room's display name.
        room_name: Option<String>,
        /// What is typed; empty for nothing.
        query: String,
        /// `searching`, `shown` or `failed`.
        state: &'static str,
        /// How many messages were found, shown or not.
        found: usize,
        /// Whether there are exactly as many, or at most.
        exact: bool,
        /// How many messages were looked through; one that several accounts
        /// have counts for each.
        looked: usize,
        /// How many could not be decrypted.
        unreadable: usize,
        /// What the view says of the messages that are not on this computer.
        here: Option<String>,
        /// Where the view asks how far back to fetch old messages, what is
        /// picked, as the setting `messages.search.history` has it.
        asks_depth: Option<&'static str>,
        /// Whether older messages can be loaded: `never`, `can`,
        /// `loading`, `failed` or `start`, when the whole room is loaded.
        older: &'static str,
        /// The messages shown.
        results: Vec<FoundSnap>,
        /// The selected result's number.
        selected: Option<u64>,
    },
    /// A room info view (D362). The room's address and ID are not here
    /// (D92).
    RoomInfo {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// The room's interned key.
        room: u64,
        /// The room's display name.
        room_name: String,
        /// `loading`, `shown` or `unknown`.
        state: &'static str,
        /// The room's topic.
        topic: Option<String>,
        /// Whether it has an address to copy.
        has_address: bool,
        /// How many members have joined it.
        joined: u64,
        /// How many are invited.
        invited: u64,
        /// Whether it is encrypted, once the account knows.
        encrypted: Option<bool>,
        /// Who can join it, by the rule's name.
        join_rule: Option<&'static str>,
        /// Who can read it, by the rule's name.
        history: Option<&'static str>,
        /// The account's own role.
        role: Option<&'static str>,
        /// The room version.
        version: Option<String>,
    },
    /// A person view (D440): who somebody is, as one account knows them. The
    /// user ID, the device IDs and what is in the profile fields kyubi does
    /// not know are not here (D92).
    Person {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// The interned key of the room they were met in.
        room: u64,
        /// That room's display name.
        room_name: String,
        /// The person's interned key.
        user: u64,
        /// `loading`, `shown` or `unknown`.
        state: &'static str,
        /// Whether it is the account's own user.
        own: bool,
        /// Their display name.
        display_name: Option<String>,
        /// How far the large picture is, as a message's image; none where
        /// they have none.
        picture: Option<&'static str>,
        /// The same of the banner.
        banner: Option<&'static str>,
        /// `unknown`, `no`, `yes` or `changed`.
        verified: Option<&'static str>,
        /// Their membership of the room.
        membership: Option<&'static str>,
        /// How far asking for the profile got: `no`, `running`, `answered`,
        /// `missing` or `failed`.
        profile: Option<&'static str>,
        /// The profile's own display name.
        profile_name: Option<String>,
        /// Their status.
        status: Option<String>,
        /// Their pronouns.
        pronouns: Option<String>,
        /// What they wrote about themselves.
        bio: Option<String>,
        /// The time it is for them.
        time: Option<String>,
        /// How many profile fields kyubi does not know.
        other_fields: usize,
        /// Whether those are shown.
        fields_open: bool,
        /// Their devices.
        devices: Vec<PersonDeviceSnap>,
        /// Whether the account blocks them with all their devices, those they
        /// add later too; none where that is not known.
        blocked: Option<bool>,
        /// What the button for all devices does: `block` or `unblock`.
        block_button: Option<&'static str>,
        /// Whether the account keeps the list of devices up to date.
        devices_followed: bool,
        /// How far asking for the devices got.
        devices_asked: Option<&'static str>,
        /// The position of the account names of devices came through, where
        /// the view's own has none.
        names_through: Option<usize>,
        /// The rooms the person shares with accounts of the profile.
        rooms: Vec<PersonRoomSnap>,
        /// The spaces.
        spaces: Vec<PersonRoomSnap>,
        /// How far the view's account got asking for those.
        rooms_asked: Option<&'static str>,
        /// What the view says of asking for them, through all accounts.
        rooms_note: Option<String>,
        /// The selected room's or space's number.
        selected: Option<u64>,
        /// The selected device's number.
        device: Option<u64>,
        /// The question about a device.
        block: Option<BlockAskSnap>,
        /// The question before a new direct chat.
        chat: Option<ChatAskSnap>,
        /// The open report dialog.
        report: Option<ReportSnap>,
    },
    /// An event panel (D68): an event a timeline had not loaded, with its
    /// context, seen through one account.
    Event {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// The room's interned key.
        room: u64,
        /// The room's display name.
        room_name: String,
        /// What it was opened from: `pinned` (a pinned-events entry),
        /// `thread` (an "in thread" link, on the thread's root), `link`, or
        /// `preview` for a preview of a room, which has no event.
        opened_from: &'static str,
        /// How the preview of a room stands, where it is one (D730).
        preview: Option<RoomPreviewSnap>,
        /// `loading`, `shown` or `failed`.
        state: &'static str,
        /// The rows, oldest first.
        rows: Vec<RowSnap>,
        /// The focused event's row key, once loaded.
        target: Option<u64>,
        /// The selected row's key: the one `event::SelectRow` selected, or
        /// else the focused event's.
        selected: Option<u64>,
        /// The question a link asks before it opens, while it waits.
        link: Option<LinkAskSnap>,
    },
    /// A room's thread list, seen through one account.
    ThreadList {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// The room's interned key.
        room: u64,
        /// The room's display name.
        room_name: String,
        /// `all` or `mine`.
        filter: &'static str,
        /// `loading`, `more`, `end` or `failed`.
        paging: &'static str,
        /// The threads the filter shows, in the SDK's order.
        entries: Vec<ThreadEntrySnap>,
        /// The selected thread's key.
        selected: Option<u64>,
        /// Whether the room badge shows unread (TH-7).
        room_unread: bool,
        /// The room badge's count (TH-6).
        room_count: u64,
        /// The room badge's mentions (TH-6).
        room_mentions: u64,
    },
    /// The account manager: its selection, its dialogs and its form for a
    /// new account.
    AccountManager(crate::workspace::ManagerSnap),
    /// An account's verification panel: its verifications with their emoji
    /// and the actions the core offers, and its device, recovery and backup
    /// states. Nothing of the recovery key.
    Verification(crate::workspace::VerificationSnap),
    /// The Labs view: each account's modules, with their account-level
    /// resolution and their services' last statuses.
    Features {
        /// One row per (account, module), accounts in order, modules by ID.
        rows: Vec<FeatureRowSnap>,
    },
    /// A new-tab panel (D104, D112): its filter, what it lists for it in
    /// the core's order, and the selected entry.
    NewTab {
        /// The text in the filter field.
        filter: String,
        /// What it offers for the filter, in order.
        entries: Vec<NewTabEntrySnap>,
        /// The selected entry's position in `entries`; none when empty.
        selected: Option<usize>,
    },
    /// The inbox (D430).
    Inbox(crate::workspace::InboxSnap),
    /// The background tasks (D680).
    Tasks(crate::workspace::TasksSnap),
    /// The privacy dashboard (D590).
    Privacy(crate::workspace::PrivacySnap),
    /// The theme editor.
    ThemeEditor(crate::workspace::ThemeEditorSnap),
    /// The 2D profile network map (D1070).
    NetworkMap(crate::workspace::NetworkMapSnap),
    /// A source panel: which row of which room it shows and how the row
    /// was encrypted. Never the row's JSON, which holds Matrix
    /// identifiers.
    Source {
        /// The account's position, from 1.
        account: usize,
        /// The account's label.
        account_label: String,
        /// The room's interned key.
        room: u64,
        /// The room's display name.
        room_name: String,
        /// The row's interned key.
        row: u64,
        /// Whether the panel holds a source to show.
        held: bool,
        /// Whether the account's mirror of the room's timeline still
        /// holds the row; when not, the panel shows what it took when
        /// it opened.
        loaded: bool,
        /// Whether the row is a local echo the server has not sent back.
        local_echo: bool,
        /// Whether the row has a latest edit, whose JSON the panel shows
        /// too.
        edited: bool,
        /// Whether the event arrived encrypted.
        encrypted: bool,
        /// `none`, `grey` or `red`.
        shield: &'static str,
        /// The shield's code, as matrix-sdk-ui gives it.
        shield_code: Option<&'static str>,
        /// Whether the panel shows the source redacted (D1120), and with
        /// which of its two choices.
        redacted: bool,
        /// Whether the redacted source keeps the text people wrote.
        real_text: bool,
        /// Whether it says which other people in it are the user's own
        /// accounts.
        my_accounts: bool,
    },
    /// The log viewer (D108, D155): its query, its sort and the records it
    /// keeps by number, level and names. Never a value.
    Log {
        /// The query line's text.
        query: String,
        /// The terms the core ignored: (index from 0, why).
        malformed: Vec<(usize, &'static str)>,
        /// How many records the filter keeps.
        kept: usize,
        /// How many records this run dropped from the ring.
        dropped: u64,
        /// The kept records in the table's order, at most 200: those around
        /// the selected one.
        rows: Vec<LogRowSnap>,
        /// The number of the record the keys are on.
        selected: Option<u64>,
        /// The open range's first and last record in the table's order,
        /// while one is.
        range: Option<(u64, u64)>,
        /// How many records are selected.
        chosen: usize,
        /// Whether records were marked, so that the keys leave the selected
        /// ones as they are.
        marking: bool,
        /// Whether the panel follows the newest record.
        follow: bool,
        /// Whether the selected record's fields are listed.
        detail: bool,
        /// The field under the detail's cursor, by name.
        field: Option<String>,
        /// The column the table is sorted by, in lower case.
        sort_column: &'static str,
        /// Whether that column's first order is reversed.
        descending: bool,
        /// Whether `advanced.logs.filter` is set for this session.
        session_filter: bool,
        /// Whether the session filter's field is open.
        editing_session_filter: bool,
    },
}

/// One record a log panel keeps: names and its number, never a value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogRowSnap {
    /// Its sequence number.
    pub seq: u64,
    /// `error`, `warn`, `info`, `debug` or `trace`.
    pub level: &'static str,
    /// The tag of its account's `acct-id`, if it is in an account span.
    pub account: Option<String>,
    /// The module path that emitted it.
    pub target: String,
    /// Its event name.
    pub name: String,
    /// The names of its span fields, then of its fields.
    pub fields: Vec<String>,
    /// Whether it is selected, for a copy to take.
    pub chosen: bool,
}

/// One (account, module) row of the Labs view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FeatureRowSnap {
    /// The account's position, from 1.
    pub account: usize,
    /// The module's ID.
    pub module: &'static str,
    /// Whether the module is active for the account; `None` before the
    /// account's server facts arrived.
    pub active: Option<bool>,
    /// Why, as `features::diagnostics::reason_code` names it.
    pub reason: &'static str,
    /// Each service that reported a status, with its last status word.
    pub services: Vec<(&'static str, &'static str)>,
}

/// One entry of a new-tab panel. No room ID or alias: a room is named by
/// its account's position and its interned key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTabEntrySnap {
    /// The view it opens: `timeline` for a room, else the view's name.
    pub view: &'static str,
    /// For a room, its account's position, from 1.
    pub account: Option<usize>,
    /// For a room, its interned key.
    pub room: Option<u64>,
    /// The room's display name, or the view's title.
    pub name: String,
}

/// One line of a Manage view, `ModelSnap::Manage`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ManageLineSnap {
    /// What it sets, such as `join`, `level.ban` or `entry.31`.
    pub line: String,
    /// Its value as edited, in words; the length alone for a text field.
    pub value: String,
    /// Whether it holds a change that waits to be saved.
    pub changed: bool,
    /// Whether the account may not change it.
    pub locked: bool,
}

/// What a Manage view shows of what moderators did, `ModelSnap::Manage`.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct ManageHistorySnap {
    /// What is shown: `everything`, `people`, `messages` or `room`.
    pub kind: &'static str,
    /// The entries, the newest first: the type of a change, or `deleted` with
    /// the number of messages.
    pub entries: Vec<String>,
    /// The selected entry's place, from 0.
    pub selected: usize,
    /// Whether the account is reading.
    pub reading: bool,
    /// Whether there is more to read.
    pub more: bool,
    /// Whether the last read failed.
    pub failed: bool,
}

/// One line of a page for several rooms, `ModelSnap::SeveralRooms`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeveralLineSnap {
    /// What it sets.
    pub line: String,
    /// What the rooms have: `same`, `different`, `unread` where some could
    /// not be read, or `nowhere`.
    pub state: &'static str,
    /// The place of the chosen value among those it offers, from 0.
    pub chosen: Option<usize>,
    /// How many values it offers.
    pub offers: usize,
    /// Whether a value was chosen for all the rooms.
    pub edited: bool,
    /// Whether it cannot be changed.
    pub locked: bool,
    /// How many warnings stand under it.
    pub warnings: usize,
}

/// One change in the list of a page for several rooms.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SeveralRowSnap {
    /// The room's interned key.
    pub room: u64,
    /// What it sets, as the page's line names it.
    pub line: String,
    /// Whether it is to be made.
    pub on: bool,
    /// What became of it: `done` or `not`.
    pub told: Option<&'static str>,
}

/// One member of a members view. No user ID: the member is named by the
/// actor's interned key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MemberSnap {
    /// The member's interned key.
    pub user: u64,
    /// The display name they set in the room, if any.
    pub display_name: Option<String>,
    /// Whether the member is the panel's account.
    pub own: bool,
    /// `joined`, `invited`, `asking`, `left` or `banned`.
    pub membership: &'static str,
    /// The member's power level; `None` for a creator, whose power is
    /// above every number.
    pub power: Option<i64>,
    /// `creator`, `administrator`, `moderator` or `user`: the SDK's reading
    /// of the power level.
    pub role: &'static str,
    /// Whether the member is marked for an act on several (D473).
    pub marked: bool,
}

/// One message a search found. No user ID and no event ID: the message is
/// named by the actor's number for the result.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundSnap {
    /// The result's number.
    pub result: u64,
    /// The positions of the accounts that found it, from 1.
    pub accounts: Vec<usize>,
    /// The position of the one it opens as.
    pub opens_as: usize,
    /// The room's interned key.
    pub room: u64,
    /// The sender's display name, if they set one.
    pub sender: Option<String>,
    /// When it was sent, in milliseconds since the epoch.
    pub time: u64,
    /// What it has besides text.
    pub has: Option<&'static str>,
    /// The part of its text shown.
    pub text: String,
}

/// One thread of a thread list.
#[derive(Debug)]
pub struct ThreadEntrySnap {
    /// The thread's interned key, which its accessibility ID carries.
    pub thread: u64,
    /// The root's sender.
    pub root_sender: String,
    /// The root's text.
    pub root_text: String,
    /// How many replies it has.
    pub replies: u32,
    /// Its mark: `none`, `quiet`, `unread` or `mention`.
    pub mark: &'static str,
    /// What it adds to its room's count.
    pub count: u64,
    /// Its unread mentions.
    pub mentions: u64,
    /// `unavailable`, `unknown`, `unsubscribed` or `subscribed`.
    pub subscription: &'static str,
    /// Whether the user started it or replied in it.
    pub participated: bool,
    /// Whether someone mentioned the user in it.
    pub mentioned: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether the thread is open in a thread panel.
    pub open: bool,
}

/// One child of a space browser.
#[derive(Debug)]
pub struct SpaceEntrySnap {
    /// The per-process interned (account, room) context, which its
    /// accessibility ID carries.
    pub entry: u64,
    /// The child's key in the account's interner.
    pub room: u64,
    /// Its display name.
    pub name: String,
    /// Its topic.
    pub topic: Option<String>,
    /// Whether it is a space.
    pub is_space: bool,
    /// How many members have joined it.
    pub members: u64,
    /// Its join rule: `public`, `invite`, `knock`, `restricted`,
    /// `knock_restricted`, `private` or `other`.
    pub join_rule: &'static str,
    /// The account's membership: `joined`, `invited`, `knocked`, `left`,
    /// `banned` or `none`.
    pub membership: &'static str,
    /// Whether the space suggests it.
    pub suggested: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// 0 for a child of the browser's space, one more for each subspace
    /// above it that is shown in place.
    pub depth: usize,
    /// Whether it is a subspace shown in place.
    pub expanded: bool,
    /// The local accounts that have joined it, by position from 1: the
    /// core's `joined_by` (SH-7).
    pub joined_by: Vec<usize>,
}

/// How a preview of a room the account is not in stands (D730).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RoomPreviewSnap {
    /// What the panel says: `joined`, `loading`, `no_such_room`,
    /// `summary_failed`, `members_only`, `not_given`, `messages_failed`,
    /// `empty`, `none_yet` or `shown`.
    pub says: &'static str,
    /// The request under way: `summary`, `newest` or `older`.
    pub asking: Option<&'static str>,
    /// The request that failed last, while what came before it stays.
    pub failed: Option<&'static str>,
    /// Whether older messages may be asked for.
    pub older: bool,
    /// What `preview::Join` does: `go`, `accept` or `join`.
    pub way_in: Option<&'static str>,
    /// Whether a join is under way.
    pub joining: bool,
    /// How many are in the room, once the homeserver said so.
    pub members: Option<u64>,
    /// How long its topic is, in characters.
    pub topic_chars: Option<usize>,
}

/// A child's summary in a space browser (`spaces::Preview`).
#[derive(Debug)]
pub struct SpacePreviewSnap {
    /// The child's key in the account's interner.
    pub room: u64,
    /// `loading`, `shown` or `failed`.
    pub state: &'static str,
    /// Its name, once shown.
    pub name: Option<String>,
    /// Its topic, once shown.
    pub topic: Option<String>,
    /// How many members have joined it.
    pub members: u64,
    /// Its join rule, as [`SpaceEntrySnap::join_rule`] names it.
    pub join_rule: &'static str,
    /// Whether it is a space.
    pub is_space: bool,
    /// Whether anyone may read its history, when the server says.
    pub world_readable: Option<bool>,
    /// The account's membership, as [`SpaceEntrySnap::membership`] names it.
    pub membership: &'static str,
}

/// An edit of a space's children (`spaces::AddChild`,
/// `spaces::RemoveChild`).
#[derive(Debug)]
pub struct SpaceEditSnap {
    /// `add` or `remove`.
    pub kind: &'static str,
    /// Whether the accounts are still being asked.
    pub loading: bool,
    /// The account offered, by its position from 1.
    pub account: Option<usize>,
    /// Every account the core offers, by position from 1.
    pub offered: Vec<usize>,
    /// Whether the room picker is open for it.
    pub picking: bool,
    /// Whether the box that makes the space the home space of the room to
    /// add is ticked; none while it is not shown.
    pub home: Option<bool>,
}

/// A space browser's leave question (`spaces::Leave`).
#[derive(Debug)]
pub struct SpaceLeaveSnap {
    /// Whether the account has not listed the rooms yet.
    pub loading: bool,
    /// The space and the rooms under it the account has joined.
    pub rooms: Vec<LeaveRoomSnap>,
    /// How many characters the reason has.
    pub reason_chars: usize,
}

/// One room of a leave question.
#[derive(Debug)]
pub struct LeaveRoomSnap {
    /// The per-process interned (account, room) context, which its
    /// accessibility ID carries.
    pub entry: u64,
    /// Its key in the account's interner.
    pub room: u64,
    /// Its name.
    pub name: String,
    /// Whether it is a space.
    pub is_space: bool,
    /// Whether it is the browser's own space, which is always left.
    pub target: bool,
    /// Whether the account is its last owner.
    pub last_owner: bool,
    /// Whether it is chosen to leave.
    pub chosen: bool,
    /// Whether it is selected.
    pub selected: bool,
}

/// The bar over settings that are open in a text editor (D622).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextEditSnap {
    /// Whether the last save was not taken.
    pub refused: bool,
    /// What the bar says.
    pub text: String,
    /// How many notes on the text's lines it has. They quote what the user
    /// typed, so they are counted only.
    pub notes: usize,
}

/// One row of a settings editor.
#[derive(Debug)]
pub struct SettingRowSnap {
    /// The setting's key.
    pub key: &'static str,
    /// Its title.
    pub title: &'static str,
    /// The name of the section it is listed under.
    pub section: &'static str,
    /// Its widget: `toggle`, `choice`, `number`, `text`, `words`,
    /// `json` or `set`.
    pub widget: &'static str,
    /// Its effective value in the editor's context, as JSON.
    pub value: String,
    /// Where the value came from: a layer origin's name, or `default`.
    pub origin: String,
    /// The value a reset would remove, as JSON: the edited scope's own, or
    /// that of the scope in `set_in`.
    pub here: Option<String>,
    /// The scope a change is written to: the edited one, or the nearest
    /// that may hold the setting.
    pub set_in: Option<String>,
    /// Why no scope of the editor may hold it, as the core's reason code.
    pub refusal: Option<&'static str>,
    /// Later layers that win over the edited scope's value.
    pub overridden_by: Vec<String>,
    /// Layers that made the value safer or clamped it.
    pub limited_by: Vec<String>,
    /// The policy layer that pins it.
    pub managed_by: Option<String>,
    /// Other file sections that set it.
    pub also_set_in: Vec<String>,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether it is listed under "Labs": its module's maturity is
    /// `Experimental`.
    pub experimental: bool,
    /// Whether a change takes effect at the account's next start, or at
    /// kyubi's.
    pub next_start: bool,
    /// Whether its module's gate is closed for the edited account.
    pub inactive_here: bool,
}

/// One marker of the navigator's account rail.
#[derive(Debug)]
pub struct RailSnap {
    /// The account's position, from 1.
    pub account: usize,
    /// Its label.
    pub label: String,
    /// Its marker tag, when one is set.
    pub tag: Option<String>,
    /// Whether it is the browsed account.
    pub selected: bool,
    /// The number on its avatar: its unread messages that notify.
    pub count: u64,
    /// Whether anything in its rooms is unread: a dot where there is no number
    /// (D1241).
    pub unread: bool,
}

/// One space tab of the navigator.
#[derive(Debug)]
pub struct TabSnap {
    /// `outside` or `direct` for the pinned tabs, or the space's interned
    /// key.
    pub key: String,
    /// Whether it is a space's.
    pub space: bool,
    /// The space's display name, or the pinned tab's title.
    pub name: String,
    /// Whether it is the chosen tab.
    pub selected: bool,
    /// Whether its space is ticked, for an act on several (D1010).
    pub marked: bool,
    /// Whether anything unread in its rooms shows a mark (NL-5, D501).
    pub unread: bool,
    /// The number it shows: the mentions and keywords in its rooms.
    pub mentions: u64,
}

/// One room entry of the navigator's tree.
#[derive(Debug)]
pub struct EntrySnap {
    /// The account's position, from 1.
    pub account: usize,
    /// The room's interned key.
    pub room: u64,
    /// The room's display name.
    pub name: String,
    /// How many subspaces it stands under.
    pub depth: usize,
    /// Whether it is a space.
    pub space: bool,
    /// Whether it is an unfolded space.
    pub open: bool,
    /// Whether it is selected.
    pub selected: bool,
    /// Whether it is ticked, for an act on several (D1010).
    pub marked: bool,
    /// Whether it shows a mark: something in the room is unread that its
    /// level does not hide, or in the rooms a folded subspace hides (NL-4,
    /// NL-5, D501).
    pub unread: bool,
    /// The number it shows, which is that of its mentions.
    pub count: u64,
    /// The unread mentions and keywords.
    pub mentions: u64,
    /// Whether the room is muted for a while (D340).
    pub muted: bool,
    /// How much the room notifies, as `notifications.messages.level` names it
    /// (D500); none for a space, and before the account has said.
    pub level: Option<&'static str>,
    /// The icon it shows for that (D507): `all`, `mentions` or `quiet` where
    /// the level is set for the room, `silent` where nothing notifies.
    pub sign: Option<&'static str>,
    /// The account's membership of it: `joined`, `invited` or `asked`, for
    /// a request to join.
    pub membership: &'static str,
    /// The line under the name, where the rows show the latest message
    /// (D175) and who sent it (D452).
    pub latest: Option<String>,
}

/// One timeline row.
#[derive(Debug)]
pub struct RowSnap {
    /// The row's interned key.
    pub key: u64,
    /// Whether it is ticked, in a room's timeline (D1011).
    pub ticked: bool,
    /// The sender's interned key.
    pub sender: Option<u64>,
    /// When it was sent, in milliseconds since the Unix epoch, as the
    /// event says; none for a row without an event.
    pub time: Option<u64>,
    /// Whether the panel's account sent it.
    pub own: bool,
    /// `remote`, `sending`, `sent` or `failed`.
    pub state: &'static str,
    /// Why a `failed` row was not sent (`SendFailure::name`).
    pub failure: Option<&'static str>,
    /// The message text, for message rows; for a row a feature module's
    /// renderer draws, its label; for a row the generic fallback draws,
    /// what it shows; none for any other row.
    pub text: Option<String>,
    /// Whether the account could not decrypt it and nothing shows it.
    pub undecryptable: bool,
    /// Whether the room's pinned events hold it (pins module).
    pub pinned: bool,
    /// How the key pool stands for it (D46).
    pub pool: Option<PoolSnap>,
    /// Its place in a thread, in a room's main timeline.
    pub thread: Option<RowThreadSnap>,
    /// What its panel draws of its rich text: a timeline, a thread or an
    /// event panel.
    pub rich: Option<RichSnap>,
    /// How many people have read up to it as its panel draws them (D185);
    /// 0 in an event panel, which draws none.
    pub readers: usize,
}

/// What a timeline row draws of its HTML body (ui-and-keyboard.md, Rich
/// text), once the body is parsed.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct RichSnap {
    /// Whether the sanitizer cut the body short, so the row ends with the
    /// "Message shortened" control.
    pub shortened: bool,
    /// `masked` or `revealed` for a body with a spoiler; none without one.
    pub spoilers: Option<&'static str>,
    /// `open` or `closed` for each of the body's `details` blocks, in
    /// document order (D139).
    pub details: Vec<&'static str>,
    /// How each drawing in the body's text is shown, in document order
    /// (D932): `loading`, `shown`, `code` where the reader asked for it,
    /// `held`, `failed`, or `masked` in a masked spoiler. One in a closed
    /// `details` is left out.
    pub drawings: Vec<&'static str>,
    /// What stands for an image message's image, or for the drawing that the
    /// message's file is (D1376): `loading`, `shown`, `held`, `too_large` or
    /// `failed`; none for any other row (D190).
    pub image: Option<&'static str>,
    /// What an image that may move does: `plays`, `holds`, `ended` or
    /// `still`; none for any other row (D750).
    pub motion: Option<&'static str>,
    /// What the quote over a reply shows of the message it answers (D691):
    /// `loading`, `own`, `pooled`, `undecryptable`, `deleted`, `ignored`,
    /// `refused` or `failed`; none for a row that is no reply.
    pub quote: Option<&'static str>,
    /// Where the save of the message's file is: `here` while there is none,
    /// `fetching`, `asking` while the save dialog is open, or `writing`; none
    /// for a row without a file (D300).
    pub file: Option<&'static str>,
    /// What the card of a file that claims to be text shows of it: `loading`,
    /// `shown`, `not_loaded`, `held`, `too_large`, `not_text` or `failed`;
    /// none for any other row, and for a file whose drawing stands in place of
    /// its text (D570, D1376).
    pub text: Option<&'static str>,
    /// What the message's file gives away, by kind (D580); none for a row
    /// without a file that was sent.
    pub metadata: Option<MetadataSnap>,
}

/// What the window shows of what a message's file gives away
/// (ui-and-keyboard.md, Metadata of files): kinds, never what they say.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct MetadataSnap {
    /// `closed` while nothing of it is shown; or else `looking`,
    /// `not_looked`, `waits` for one of the account's own that is to be
    /// downloaded, `not_here`, `not_read` for a type kyubi does not read,
    /// `nothing` or `found`.
    pub state: &'static str,
    /// Whether the details are open in this panel.
    pub open: bool,
    /// Whether the core says to warn of it: it is the account's own, and
    /// the warning is not hidden (D581).
    pub warned: bool,
    /// Whether the head has a moderator's note about it (D582).
    pub marked: bool,
    /// Whether the details ask to start a direct chat with the sender.
    pub asks_chat: bool,
    /// The kinds the window names.
    pub kinds: Vec<&'static str>,
}

/// A main-timeline row's place in a thread (features-and-mscs.md, Threads).
#[derive(Debug)]
pub struct RowThreadSnap {
    /// The thread's interned key.
    pub thread: u64,
    /// `root` for the row that roots the thread, `reply` for a thread reply
    /// shown inline.
    pub role: &'static str,
    /// A root's reply count.
    pub replies: Option<u32>,
    /// A root's latest reply, sender and text, once known.
    pub latest: Option<(String, String)>,
    /// A root's mark, `none`, `quiet`, `unread` or `mention`, once its
    /// facts are read (where the threads module is active).
    pub mark: Option<&'static str>,
    /// What the root's thread adds to its room's count, with the mark.
    pub count: Option<u64>,
    /// The root's thread's unread mentions, with the mark.
    pub mentions: Option<u64>,
}

/// A row's place in the key pool.
#[derive(Debug)]
pub struct PoolSnap {
    /// `shown`, with the shared-key badge, or `hidden` by the account's
    /// trust setting.
    pub state: &'static str,
    /// The decrypting account's position on the rail, from 1, if it is in
    /// this window.
    pub by: Option<usize>,
    /// The decrypting account's label.
    pub by_label: String,
    /// The badge's or the notice's text, which names that account.
    pub text: String,
}

/// The question before a message is deleted (`message_edit.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeletionSnap {
    /// The row's key; `None` where the message that was not sent is asked
    /// about, which may be in no row.
    pub row: Option<u64>,
    /// Whether the message was not sent yet, and is only taken back.
    pub unsent: bool,
    /// The dialog's text, which names the panel's account.
    pub text: String,
    /// How long the reason typed so far is, where one can be given. The
    /// reason itself is the user's text.
    pub reason_chars: Option<usize>,
}

/// The open emoji picker (`emoji_picker.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EmojiPickerSnap {
    /// What it picks for: `composer` or `reaction`.
    pub of: &'static str,
    /// What it lists: `emoji` or `stickers`.
    pub shows: &'static str,
    /// How many characters the filter holds.
    pub query_chars: usize,
    /// How many emoji or stickers it lists.
    pub listed: usize,
    /// The selected emoji's category, or the pack of the selected picture.
    /// A category stands here while the filter is empty.
    pub category: Option<String>,
    /// The selected emoji, or `:name:` of the selected picture.
    pub selected: Option<String>,
    /// Whether the selected one is a pack's picture, whose name and whose
    /// pack's name are somebody's text.
    pub picture: bool,
}

/// The mode of a composer (`vim.rs`). It holds nothing of the draft.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VimSnap {
    /// `insert`, `normal`, `visual`, `visual_line` or `replace`.
    pub mode: &'static str,
    /// The keys pressed of a command that is not complete.
    pub pending: String,
}

impl From<(&'static str, String)> for VimSnap {
    fn from((mode, pending): (&'static str, String)) -> Self {
        Self { mode, pending }
    }
}

/// The composer's open completion menu (`completion.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionSnap {
    /// `people`, `rooms`, `emoji`, `commands`, `flags`, `values` or
    /// `answers`.
    pub kind: &'static str,
    /// The entries' labels, which hold no user ID.
    pub entries: Vec<String>,
    /// The selected entry's place, from 1; 0 while none is.
    pub selected: usize,
}

/// What holds back the sends of a panel's room (`unsent.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UnsentSnap {
    /// `message`, `edit`, `deletion`, `reaction`, `vote` or `unknown`.
    pub what: &'static str,
    /// Why it was not sent, as a row names it, or `none` where it has not
    /// failed and takes long (D794).
    pub failure: &'static str,
    /// Whether the account sends it again by itself.
    pub retried: bool,
}

/// What a panel's room says of its members' changed identities
/// (`identity_notice.rs`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IdentitySnap {
    /// `reset`, `broken` or `lapsed`.
    pub change: &'static str,
    /// How many people it is about.
    pub people: usize,
    /// Whether nothing encrypted is sent into the room meanwhile.
    pub holds: bool,
    /// How many of them the answer that blocks covers.
    pub blockable: usize,
    /// The question before they are blocked, while it waits.
    pub asks: Option<String>,
}

/// The confirmation `writing.composer.confirm_send` asks for before a send.
#[derive(Debug)]
pub struct SendAsSnap {
    /// `message`, `reply`, `react` or `thread_reply`.
    pub send: &'static str,
    /// The dialog's text, which names the panel's account.
    pub text: String,
}

/// The question about a long message, which was not sent (D670).
#[derive(Debug, PartialEq, Eq)]
pub struct LongMessageSnap {
    /// What it asks.
    pub text: String,
    /// What the message would lose as a file.
    pub note: Option<&'static str>,
    /// Whether it can go as a message too.
    pub message: bool,
    /// Whose settings can remember the answer: `profile`, `account` or
    /// `room`; none where no place would do.
    pub remember_in: Option<&'static str>,
    /// Whether they will.
    pub remember: bool,
}

/// A device of a person view. Its ID is not here (D92).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonDeviceSnap {
    /// The window's number for it, which `person::BlockDevice` takes.
    pub device: u64,
    /// The name its owner gave it.
    pub name: Option<String>,
    /// Who vouches for it, by the answer's name (D1300).
    pub trust: &'static str,
    /// Whether it can read what the account sends, by the reason's name.
    pub reads: &'static str,
    /// Whether it is the device kyubi runs as.
    pub this: bool,
    /// What its button does: `block` or `unblock`.
    pub button: Option<&'static str>,
    /// The positions of the accounts that block it.
    pub blocked_by: Vec<usize>,
    /// Those that are blocking it or lifting its block.
    pub blocking: Vec<usize>,
    /// Those that could not.
    pub block_failed: Vec<BlockFailedSnap>,
}

/// An account that could not block a device, or not lift its block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BlockFailedSnap {
    /// Its position.
    pub account: usize,
    /// Why, by the reason's name.
    pub why: &'static str,
}

/// A person view's question about a device (D444), or about all of them
/// (D1301).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BlockAskSnap {
    /// The device's number; none where it is about all of them.
    pub device: Option<u64>,
    /// `block` or `unblock`.
    pub act: &'static str,
    /// The positions of the accounts it could be done for.
    pub all: Vec<usize>,
    /// Of the others for which the reverse could be done.
    pub others: Vec<usize>,
    /// The question's text.
    pub text: String,
}

/// A room or a space of a person view, which the person and accounts of the
/// profile are in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PersonRoomSnap {
    /// The window's number for it, which is no account's key.
    pub room: u64,
    /// Its display name.
    pub name: String,
    /// The position of the account it opens as, from 1.
    pub account: usize,
    /// The positions of the accounts in it, from 1.
    pub accounts: Vec<usize>,
    /// The person's name in it, where that is another than the view's.
    pub nick: Option<String>,
    /// The person's role in it.
    pub role: Option<&'static str>,
    /// Their power level; none for a creator, or where it is not known.
    pub power: Option<i64>,
}

/// A members view's question before a new direct chat. It names the
/// member by the actor's interned key, never by user ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatAskSnap {
    /// The member's interned key.
    pub member: u64,
    /// The question's text.
    pub text: String,
}

/// A link's question in a timeline panel. It names what is asked, never
/// the link, which may hold a Matrix identifier.
#[derive(Debug)]
pub struct LinkAskSnap {
    /// `browser` (which one opens it), `program` (whether the system's
    /// program for mail or files does), `copy` (no program gets it), `join`
    /// (a room the account has not joined) or `chat` (a user it has no
    /// direct room with).
    pub ask: &'static str,
    /// The question's text, without the link.
    pub text: String,
    /// What the panel at a link shows, for `browser` and `program`.
    pub browser: Option<Box<LinkBrowserSnap>>,
}

/// The panel at a link (D900).
#[derive(Debug)]
pub struct LinkBrowserSnap {
    /// What the link leaves behind: `nothing`, `proxy` or `tor`.
    pub leaves: &'static str,
    /// Whether the address passes for another site's.
    pub doubtful: bool,
    /// What it offers, in order.
    pub offers: Vec<OfferSnap>,
    /// Whether "Don't ask again" is ticked; none where it is not offered.
    pub remember: Option<bool>,
    /// Where that holds: `this room`, `this account` or `this profile`.
    pub scope: &'static str,
    /// Whether it says that the link was copied, since Tor Browser runs and
    /// may not take it.
    pub copied: bool,
}

/// One browser the panel at a link offers.
#[derive(Debug)]
pub struct OfferSnap {
    /// Its name, as the panel shows it.
    pub name: String,
    /// Whether `link::Confirm` opens it.
    pub marked: bool,
}

/// The confirmation before acting on a pooled row.
#[derive(Debug)]
pub struct ConfirmSnap {
    /// `reply`, `quote` or `react`.
    pub action: &'static str,
    /// The row's key.
    pub row: u64,
    /// The decrypting account's position on the rail, from 1.
    pub by: Option<usize>,
    /// The dialog's text, naming both accounts.
    pub text: String,
}

/// A timeline panel's shown pinned-events list (features-and-mscs.md,
/// Pinned events).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedSnap {
    /// The pinned events, in the SDK's order.
    pub entries: Vec<PinnedEntrySnap>,
    /// The selected entry's key.
    pub selected: Option<u64>,
}

/// One pinned event.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PinnedEntrySnap {
    /// Its row key, in the list's own key space.
    pub key: u64,
    /// Its sender's interned key.
    pub sender: Option<u64>,
    /// The line it shows.
    pub text: String,
}

/// A timeline panel's open report dialog (features-and-mscs.md,
/// Reporting). The reason is the user's text: only its length is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReportSnap {
    /// `room`, `event` or `user`.
    pub subject: &'static str,
    /// The reported row's key, for an event or its sender.
    pub row: Option<u64>,
    /// How many characters the reason holds.
    pub reason_chars: usize,
}
