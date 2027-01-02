// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What `kyubi-ctl` builds from the app's semantic snapshot without asking the
//! app anything more: the ARIA-style text of `snapshot --format aria`, the refs
//! `find` returns, and one panel's view model for `snapshot --panel`
//! ([testing-and-automation.md](../../../docs/testing-and-automation.md#the-semantic-snapshot)).
//!
//! The snapshot is already redacted by the app unless it was asked for
//! unredacted text in a fixture automation session; nothing here reveals
//! more than the JSON snapshot holds.

use std::fmt::Write as _;

use kyubi_automation_proto::{
    AttachmentReviewSnapshot, CommandSnapshot, CompletionSnapshot, ConfirmSnapshot,
    EmojiPickerSnapshot, IdentitySnapshot, LinkAskSnapshot, LongMessageSnapshot, NodeSnapshot,
    PanelModel, PanelSnapshot, RoomsSnapshot, RowSnapshot, Snapshot, UnsentSnapshot, VimSnapshot,
};
use kyubi_core::ctl::{FocusRef, NodeSeen, PanelSeen};
use serde_json::{Value, json};

/// One node of the semantic tree: a role, a name, attributes, an optional
/// text value and children, as Playwright's ARIA snapshot writes them.
pub(crate) struct Node {
    pub(crate) role: &'static str,
    pub(crate) name: String,
    /// The node's stable ref, such as `panel:timeline#2` or `room:3`.
    pub(crate) reference: Option<String>,
    /// `[key]` flags and `[key=value]` attributes, in order.
    attrs: Vec<(String, Option<String>)>,
    /// A message's or a setting's text, after the attributes.
    pub(crate) text: Option<String>,
    pub(crate) children: Vec<Node>,
}

impl Node {
    fn new(role: &'static str, name: impl Into<String>) -> Self {
        Self {
            role,
            name: name.into(),
            reference: None,
            attrs: Vec::new(),
            text: None,
            children: Vec::new(),
        }
    }

    fn with_ref(mut self, reference: impl Into<String>) -> Self {
        self.reference = Some(reference.into());
        self
    }

    fn flag(mut self, key: &str, on: bool) -> Self {
        if on {
            self.attrs.push((key.to_owned(), None));
        }
        self
    }

    fn attr(mut self, key: &str, value: impl Into<String>) -> Self {
        self.attrs.push((key.to_owned(), Some(value.into())));
        self
    }

    fn attr_opt(self, key: &str, value: Option<impl Into<String>>) -> Self {
        match value {
            Some(v) => self.attr(key, v),
            None => self,
        }
    }

    fn child(mut self, node: Node) -> Self {
        self.children.push(node);
        self
    }
}

/// The panel's ref: `panel:<view>#<id>`.
fn panel_ref(panel: &PanelSnapshot) -> String {
    format!("panel:{}#{}", panel.view, panel.id)
}

/// The whole window as a tree of nodes.
pub(crate) fn tree(snapshot: &Snapshot) -> Node {
    let focused = find_panel(snapshot, &snapshot.focus_panel.to_string()).map(panel_ref);
    let mut window = Node::new("window", "kyubi")
        .attr("appearance", snapshot.appearance.clone())
        .attr_opt("focused-panel", focused)
        .attr_opt(
            "zoomed",
            snapshot.zoomed.as_ref().map(|z| format!("group:{z}")),
        )
        .flag("redacted", !snapshot.unredacted);
    for region in &snapshot.regions {
        let (role, reference) = if region.region == "centre" {
            ("region", "region:centre".to_owned())
        } else {
            ("dock", format!("dock:{}", region.region))
        };
        let mut node = Node::new(role, region.region.clone()).with_ref(reference);
        if region.visibility != "shown" {
            node = node.flag(&region.visibility, true);
        }
        if let Some(root) = &region.tree {
            node = node.child(layout_node(root, snapshot));
        }
        window = window.child(node);
    }
    let mut accounts = Node::new("list", "accounts");
    for account in &snapshot.accounts {
        accounts = accounts.child(
            Node::new("listitem", account.label.clone())
                .with_ref(account.reference.clone())
                .attr("state", account.state.clone())
                .attr("rooms", account.rooms.to_string()),
        );
    }
    if let Some(viewer) = &snapshot.viewer {
        let place = viewer.nth.map(|nth| format!("{nth}/{}", viewer.count));
        let mut node = Node::new("dialog", "media viewer");
        if let Some(row) = &viewer.row {
            node = node.with_ref(row.clone());
        }
        window = window.child(
            node.attr("panel", viewer.panel.to_string())
                .attr("image", viewer.image.clone())
                .attr_opt("text", viewer.text.clone())
                .attr_opt("line", viewer.line.map(|line| line.to_string()))
                .attr_opt("scale", viewer.scale.map(|scale| scale.to_string()))
                .attr_opt("place", place),
        );
    }
    if let Some(question) = &snapshot.knock {
        window = window.child(
            Node::new("dialog", "ask to join")
                .attr("panel", question.panel.to_string())
                .attr("named", question.named.to_string())
                .attr("sending", question.sending.to_string())
                .attr("reason", format!("{} chars", question.reason_chars)),
        );
    }
    if let Some(question) = &snapshot.sharing_history {
        window = window.child(
            Node::new("dialog", "share older messages")
                .attr("panel", question.panel.to_string())
                .attr("room", question.room.clone())
                .attr("user", question.user.clone())
                .attr("known_as", question.known_as.clone())
                .attr("same_name", question.same_name.clone())
                .attr("not_signed", question.not_signed.to_string())
                .attr("blocked", question.blocked.to_string())
                .flag("sending", question.sending),
        );
    }
    for list in &snapshot.requests {
        let mut node = Node::new("list", "asking to join")
            .attr("account", list.account.clone())
            .attr("room", list.room.clone())
            .attr("total", list.total.to_string());
        for person in &list.people {
            node = node.child(Node::new("listitem", person.clone()));
        }
        window = window.child(node);
    }
    if let Some(question) = &snapshot.acting {
        let mut node = Node::new("alertdialog", question.act.clone())
            .attr("panel", question.panel.to_string())
            .attr("state", question.stage.clone())
            .attr("going", question.going.to_string())
            .attr("reason", format!("{} chars", question.reason_chars))
            .attr_opt("level", question.level.map(|level| level.to_string()))
            .attr_opt("space-rooms", question.space_rooms.map(|on| on.to_string()))
            .attr_opt("delete-past", question.delete_past.clone());
        for person in &question.people {
            node = node.child(
                Node::new("listitem", person.user.clone())
                    .attr("room", person.room.clone())
                    .attr_opt("answer", person.answer.clone()),
            );
        }
        if let Some(ahead) = &question.ahead {
            let mut sharing = Node::new("group", "older messages")
                .attr("after", ahead.after.clone())
                .attr("left-out", ahead.left_out.to_string())
                .attr("without-identity", ahead.without_identity.to_string())
                .attr_opt("selected", ahead.selected.map(|at| at.to_string()))
                .flag("listed", ahead.listed);
            for room in &ahead.rooms {
                sharing = sharing
                    .child(Node::new("checkbox", room.room.clone()).flag("checked", room.ticked));
            }
            node = node.child(sharing);
        }
        window = window.child(node);
    }
    if let Some(question) = &snapshot.deleting {
        let mut node = Node::new("alertdialog", "delete messages")
            .attr("panel", question.panel.to_string())
            .attr("state", question.stage.clone())
            .attr("messages", question.messages.to_string())
            .attr("edits", question.edits.to_string())
            .attr("going", question.going.to_string())
            .attr("reason", format!("{} chars", question.reason_chars));
        for person in &question.people {
            node = node.child(
                Node::new("listitem", person.user.clone())
                    .attr("room", person.room.clone())
                    .attr("messages", person.listed.to_string())
                    .attr("refused", person.refused.to_string())
                    .attr("done", person.done.to_string())
                    .attr("failed", person.failed.to_string()),
            );
        }
        window = window.child(node);
    }
    window.child(accounts)
}

fn layout_node(node: &NodeSnapshot, snapshot: &Snapshot) -> Node {
    match node {
        NodeSnapshot::Split {
            id,
            axis,
            weights,
            children,
        } => {
            let weights: Vec<String> = weights.iter().map(u32::to_string).collect();
            let mut split = Node::new("split", axis.clone())
                .with_ref(format!("node:{id}"))
                .attr("weights", weights.join(","));
            for child in children {
                split = split.child(layout_node(child, snapshot));
            }
            split
        }
        NodeSnapshot::TabGroup {
            id,
            panels,
            active,
            collapsed,
        } => {
            let mut group = Node::new("tablist", format!("group {id}"))
                .with_ref(format!("group:{id}"))
                .flag("focused", snapshot.focus_group == *id)
                .flag("collapsed", *collapsed);
            for (at, panel) in panels.iter().enumerate() {
                group = group.child(panel_node(panel, at == *active, snapshot));
            }
            group
        }
    }
}

fn panel_node(panel: &PanelSnapshot, active: bool, snapshot: &Snapshot) -> Node {
    let node = Node::new("panel", panel.label.clone())
        .with_ref(panel_ref(panel))
        .flag("focused", panel.id == snapshot.focus_panel)
        .flag("active", active)
        .flag("preview", panel.preview);
    match &panel.model {
        None => node,
        Some(model) => model_nodes(node, model),
    }
}

/// A row's rich text, as its panel draws it.
fn rich_attrs(article: Node, row: &RowSnapshot) -> Node {
    let Some(rich) = &row.rich else {
        return article;
    };
    article
        .flag("shortened", rich.shortened)
        .attr_opt("spoilers", rich.spoilers.clone())
        .attr_opt("image", rich.image.clone())
        .attr_opt("quote", rich.quote.clone())
        .attr_opt("file", rich.file.clone())
        .attr_opt("text_file", rich.text.clone())
}

/// The question about a long message.
fn long_message_node(long: &LongMessageSnapshot) -> Node {
    let text = match &long.note {
        Some(note) => format!("{} {note}", long.text),
        None => long.text.clone(),
    };
    Node::new("alertdialog", text)
        .attr("asks", "long-message")
        .flag("as-message", long.message)
        .attr_opt("remember-in", long.remember_in.clone())
        .flag("remember", long.remember)
}

/// A link's question, while it waits.
fn link_node(link: &LinkAskSnapshot) -> Node {
    let node = Node::new("alertdialog", link.text.clone()).attr("link", link.ask.clone());
    let Some(panel) = &link.browser else {
        return node;
    };
    let mut node = node
        .attr("leaves", panel.leaves.clone())
        .flag("doubtful", panel.doubtful)
        .flag("copied", panel.copied)
        .flag("remember", panel.remember == Some(true))
        .attr("scope", panel.scope.clone());
    for (at, name) in panel.offers.iter().enumerate() {
        let marked = panel.marked == Some(at + 1);
        node = node.child(Node::new("button", name.clone()).flag("marked", marked));
    }
    node
}

/// The question before a room is left or its invitation declined: which
/// room, what it warns of, and the reason's length.
fn leaving_node(question: &kyubi_automation_proto::LeavingSnapshot) -> Node {
    let title = if question.ask == "decline" {
        "decline the invitation"
    } else {
        "leave the room"
    };
    Node::new("alertdialog", title)
        .attr("room", question.room.clone())
        .attr("state", question.state.clone())
        .attr("warnings", question.warnings.join(","))
        .attr("reason", format!("{} chars", question.reason_chars))
}

/// The question before a panel acts on a row that another account's keys
/// decrypted.
fn confirm_node(confirm: &ConfirmSnapshot) -> Node {
    Node::new("alertdialog", confirm.text.clone())
        .attr("action", confirm.action.clone())
        .attr("row", confirm.row.clone())
        .attr_opt("by", confirm.by.clone())
}

/// An open report dialog: what it reports and the reason's length only.
fn report_node(report: &kyubi_automation_proto::ReportSnapshot) -> Node {
    Node::new("dialog", "report")
        .attr("subject", report.subject.clone())
        .attr_opt("row", report.row.clone())
        .attr("reason", format!("{} chars", report.reason_chars))
}

fn model_nodes(panel: Node, model: &PanelModel) -> Node {
    match model {
        PanelModel::Navigator {
            account,
            rail,
            tabs,
            filter,
            sort,
            sort_own,
            rows,
            create,
            leaving,
            rooms: several,
            entries,
            report,
        } => {
            let mut accounts = Node::new("toolbar", "accounts");
            for marker in rail {
                accounts = accounts.child(
                    Node::new("button", marker.label.clone())
                        .with_ref(marker.reference.clone())
                        .flag("selected", marker.selected)
                        .attr_opt("tag", marker.tag.clone()),
                );
            }
            let mut spaces = Node::new("tablist", "spaces");
            for tab in tabs {
                spaces = spaces.child(
                    Node::new("tab", tab.name.clone())
                        .with_ref(tab.reference.clone())
                        .flag("selected", tab.selected)
                        .flag("marked", tab.marked),
                );
            }
            let mut rooms = Node::new("listbox", "rooms");
            for entry in entries {
                rooms = rooms.child(
                    Node::new("option", entry.name.clone())
                        .with_ref(entry.reference.clone())
                        .flag("selected", entry.selected)
                        .flag("marked", entry.marked)
                        .attr("account", entry.account.clone())
                        .attr_opt("depth", (entry.depth > 0).then(|| entry.depth.to_string()))
                        .attr_opt(
                            "space",
                            entry
                                .space
                                .then(|| if entry.open { "open" } else { "folded" }.to_owned()),
                        )
                        .attr_opt("unread", entry.unread.then(|| entry.count.to_string()))
                        .attr_opt(
                            "mentions",
                            (entry.mentions > 0).then(|| entry.mentions.to_string()),
                        )
                        .attr_opt("membership", entry.membership.clone())
                        .attr_opt("latest", entry.latest.clone()),
                );
            }
            let mut panel = panel
                .attr_opt("account", account.clone())
                .attr_opt("filter", filter.clone())
                .attr_opt("sort", sort.clone())
                .flag("sort_own", *sort_own)
                .attr_opt("rows", rows.clone())
                .child(accounts)
                .child(spaces)
                .child(rooms);
            if let Some(create) = create {
                panel = panel.child(
                    Node::new("dialog", "create or join")
                        .attr("page", create.page.clone())
                        .attr("field", format!("{} chars", create.chars))
                        .flag("encrypted", create.encrypted)
                        .attr("submit", create.submit.clone())
                        .flag("sending", create.sending)
                        .attr_opt("problem", create.problem.clone()),
                );
            }
            if let Some(question) = several {
                panel = panel.child(rooms_node(question));
            }
            if let Some(question) = leaving {
                panel = panel.child(leaving_node(question));
            }
            if let Some(report) = report {
                panel = panel.child(report_node(report));
            }
            panel
        }
        PanelModel::Timeline {
            account,
            account_label: _,
            room,
            room_name: _,
            rows,
            typing,
            draft_chars,
            selected,
            selection_shown,
            pinned,
            report,
            reply_to,
            reply_bell,
            confirm,
            editing,
            deletion,
            unsent,
            identity,
            completion,
            vim,
            command,
            rooms,
            emoji_picker,
            send_as,
            long_message,
            read_only,
            put_out,
            paste,
            link,
            poll,
            attachment,
            invite,
            failed_invites,
            offered_history,
            invitation,
            leaving,
            members,
            threads,
            lacking_keys,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("room", room.clone())
                .attr("draft", format!("{draft_chars} chars"))
                .flag("read-only", *read_only)
                .attr_opt("put-out", put_out.as_ref().map(|out| out.how.clone()))
                .attr_opt("typing", (*typing > 0).then(|| typing.to_string()))
                .attr_opt("editing", editing.clone())
                .attr_opt("selected", selected.clone())
                .flag("selection-shown", *selection_shown)
                .attr_opt("reply-to", reply_to.clone())
                .attr_opt("reply-bell", reply_bell.clone());
            for row in rows {
                let mut article = Node::new("article", row.reference.clone())
                    .with_ref(row.reference.clone())
                    .attr_opt("from", row.from.clone())
                    .flag("own", row.own)
                    .attr("state", row.state.clone())
                    .attr_opt("failure", row.failure.clone())
                    .flag("undecryptable", row.undecryptable)
                    .flag("pinned", row.pinned)
                    .attr_opt(
                        "readers",
                        (row.readers > 0).then(|| row.readers.to_string()),
                    );
                article = rich_attrs(article, row);
                if let Some(pool) = &row.pool {
                    article = article
                        .attr("pool", pool.state.clone())
                        .attr_opt("pool-by", pool.by.clone());
                }
                if let Some(thread) = &row.thread {
                    article = article
                        .attr("thread", thread.thread.clone())
                        .attr("thread-role", thread.role.clone())
                        .attr_opt("replies", thread.replies.map(|n| n.to_string()))
                        .attr_opt("thread-mark", thread.mark.clone());
                }
                article.text.clone_from(&row.text);
                panel = panel.child(article);
            }
            if let Some(confirm) = confirm {
                panel = panel.child(confirm_node(confirm));
            }
            if let Some(deletion) = deletion {
                panel = panel.child(
                    Node::new("alertdialog", deletion.text.clone())
                        .attr("delete", deletion.row.clone())
                        .flag("unsent", deletion.unsent)
                        .attr_opt(
                            "reason",
                            deletion.reason_chars.map(|n| format!("{n} chars")),
                        ),
                );
            }
            if let Some(unsent) = unsent {
                panel = panel.child(unsent_node(unsent));
            }
            if let Some(identity) = identity {
                panel = panel.child(identity_node(identity));
            }
            if let Some(completion) = completion {
                panel = panel.child(completion_node(completion));
            }
            if let Some(vim) = vim {
                panel = panel.child(vim_node(vim));
            }
            if let Some(command) = command {
                panel = panel.child(command_node(command));
            }
            if let Some(rooms) = rooms {
                panel = panel.child(rooms_node(rooms));
            }
            if let Some(picker) = emoji_picker {
                panel = panel.child(emoji_picker_node(picker));
            }
            if let Some(send_as) = send_as {
                panel = panel.child(
                    Node::new("alertdialog", send_as.text.clone())
                        .attr("send", send_as.send.clone())
                        .attr("account", send_as.account.clone()),
                );
            }
            if let Some(long) = long_message {
                panel = panel.child(long_message_node(long));
            }
            if let Some(question) = paste {
                panel =
                    panel.child(Node::new("alertdialog", question.clone()).attr("asks", "paste"));
            }
            if let Some(link) = link {
                panel = panel.child(link_node(link));
            }
            if let Some(pinned) = pinned {
                let mut list = Node::new("list", "pinned events")
                    .attr_opt("selected", pinned.selected.clone());
                for entry in &pinned.entries {
                    let mut item = Node::new("listitem", entry.reference.clone())
                        .with_ref(entry.reference.clone())
                        .attr_opt("from", entry.from.clone());
                    item.text = Some(entry.text.clone());
                    list = list.child(item);
                }
                panel = panel.child(list);
            }
            if let Some(report) = report {
                panel = panel.child(report_node(report));
            }
            if let Some(poll) = poll {
                panel = panel.child(
                    Node::new("dialog", "poll")
                        .attr("question", format!("{} chars", poll.question_chars))
                        .attr("answers", poll.answers.to_string())
                        .flag("undisclosed", poll.undisclosed)
                        .attr("max-selections", poll.max_selections.to_string()),
                );
            }
            if let Some(review) = attachment {
                panel = panel.child(review_node(review));
            }
            if let Some(invite) = invite {
                panel = panel.child(
                    Node::new("dialog", "invite")
                        .attr("user", format!("{} chars", invite.user_chars))
                        .flag("sending", invite.sending),
                );
            }
            for failed in failed_invites {
                panel = panel.child(
                    Node::new("alert", "invite failed")
                        .with_ref(failed.reference.clone())
                        .flag("sending", failed.sending),
                );
            }
            for offer in offered_history {
                panel = panel.child(
                    Node::new("alert", "older messages offered")
                        .with_ref(offer.reference.clone())
                        .attr("from", offer.user.clone())
                        .attr_opt("known_as", offer.known_as.clone())
                        .attr("phase", offer.phase.clone()),
                );
            }
            if let Some(lacking) = lacking_keys {
                panel = panel.child(
                    Node::new("alert", "people lack older messages")
                        .attr("people", lacking.people.join(" "))
                        .flag("sharing", lacking.sharing),
                );
            }
            if let Some(page) = invitation {
                panel = panel.child(
                    Node::new("group", "invitation")
                        .attr("as", page.state.clone())
                        .flag("space", page.space)
                        .flag("inviter", page.inviter)
                        .attr("reason", format!("{} chars", page.reason_chars))
                        .attr_opt("sending", page.sending.clone()),
                );
            }
            if let Some(question) = leaving {
                panel = panel.child(leaving_node(question));
            }
            if let Some(members) = members {
                panel = panel.child(model_nodes(Node::new("complementary", "members"), members));
            }
            if let Some(threads) = threads {
                panel = panel.child(model_nodes(Node::new("complementary", "threads"), threads));
            }
            panel
        }
        PanelModel::Settings {
            account,
            room,
            resetting,
            targets,
            format,
            notice,
            editing,
            draft_chars,
            choosing,
            search,
            total,
            message,
            error,
            rows,
            text_edit,
            folded,
        } => {
            let mut scopes = Node::new("tablist", "scopes");
            for target in targets {
                scopes = scopes
                    .child(Node::new("tab", target.name.clone()).flag("selected", target.selected));
            }
            let mut panel = panel
                .attr_opt("account", account.clone())
                .attr_opt("room", room.clone())
                .flag("resetting", *resetting)
                .attr("format", format.clone())
                .flag("editing", *editing)
                .attr("draft", format!("{draft_chars} chars"))
                .attr_opt("choosing", choosing.clone())
                .child(
                    Node::new("searchbox", "search")
                        .attr("value", search.clone())
                        .attr("listed", format!("{} of {total}", rows.len())),
                )
                .child(scopes);
            if let Some(notice) = notice {
                panel = panel.child(Node::new("note", notice.clone()));
            }
            if let Some(message) = message {
                panel = panel.child(Node::new("status", message.clone()).flag("error", *error));
            }
            if let Some(edit) = text_edit {
                panel = panel.child(
                    Node::new("status", edit.text.clone())
                        .attr("of", "text-editor")
                        .flag("refused", edit.refused)
                        .attr("notes", edit.notes.to_string()),
                );
            }
            for area in folded {
                panel = panel.child(Node::new("folded", area.clone()));
            }
            let mut grid = Node::new("grid", "settings");
            for row in rows {
                let mut node = Node::new("row", row.key.clone())
                    .flag("selected", row.selected)
                    .flag("experimental", row.experimental)
                    .flag("next-start", row.next_start)
                    .flag("inactive-here", row.inactive_here)
                    .attr("title", row.title.clone())
                    .attr("widget", row.widget.clone())
                    .attr("origin", row.origin.clone())
                    .attr_opt("here", row.here.clone())
                    .attr_opt("set-in", row.set_in.clone())
                    .attr_opt("refusal", row.refusal.clone())
                    .attr_opt("managed-by", row.managed_by.clone());
                node.text = Some(row.value.clone());
                grid = grid.child(node);
            }
            panel.child(grid)
        }
        PanelModel::SpaceBrowser {
            account,
            account_label: _,
            space,
            space_name,
            paging,
            waiting,
            entries,
            confirm,
            preview,
            leave,
            edit,
        } => {
            let mut rooms = Node::new("listbox", space_name.clone());
            for entry in entries {
                rooms = rooms.child(
                    Node::new("option", entry.name.clone())
                        .with_ref(entry.reference.clone())
                        .flag("selected", entry.selected)
                        .attr("kind", entry.kind.clone())
                        .attr("membership", entry.membership.clone())
                        .attr("join-rule", entry.join_rule.clone())
                        .attr("members", entry.members.to_string())
                        .attr("joined-by", entry.joined_by.join(" ")),
                );
            }
            let mut panel = panel
                .attr("account", account.clone())
                .attr("space", space.clone())
                .attr("paging", paging.clone())
                .attr("waiting", waiting.to_string())
                .child(rooms);
            if let Some(room) = confirm {
                panel = panel.child(Node::new("alertdialog", "join").attr("room", room.clone()));
            }
            if let Some(change) = edit {
                panel = panel.child(
                    Node::new("alertdialog", change.kind.clone())
                        .flag("loading", change.loading)
                        .flag("picking", change.picking)
                        .attr_opt("home", change.home.map(|on| on.to_string()))
                        .attr_opt("account", change.account.clone())
                        .attr("offered", change.offered.join(" ")),
                );
            }
            if let Some(summary) = preview {
                let mut node = Node::new(
                    "group",
                    summary.name.clone().unwrap_or_else(|| "summary".to_owned()),
                )
                .with_ref(summary.reference.clone())
                .attr("state", summary.state.clone())
                .attr("kind", summary.kind.clone())
                .attr("membership", summary.membership.clone())
                .attr("join-rule", summary.join_rule.clone())
                .attr("members", summary.members.to_string());
                node.text.clone_from(&summary.topic);
                panel = panel.child(node);
            }
            if let Some(question) = leave {
                let mut node = Node::new("alertdialog", "leave").flag("loading", question.loading);
                for room in &question.rooms {
                    node = node.child(
                        Node::new("checkbox", room.name.clone())
                            .with_ref(room.reference.clone())
                            .flag("checked", room.chosen)
                            .flag("selected", room.selected)
                            .flag("target", room.target)
                            .flag("last-owner", room.last_owner)
                            .attr("kind", room.kind.clone()),
                    );
                }
                panel = panel.child(node);
            }
            panel
        }
        PanelModel::Thread {
            account,
            account_label: _,
            room,
            room_name: _,
            thread,
            root_sender: _,
            root_text: _,
            rows,
            draft_chars,
            selected,
            reply_to,
            reply_bell,
            report,
            confirm,
            subscription,
            subscription_offered,
            mark,
            count,
            mentions,
            editing,
            deletion,
            unsent,
            identity,
            completion,
            vim,
            command,
            rooms,
            emoji_picker,
            send_as,
            long_message,
            read_only,
            put_out,
            paste,
            link,
            attachment,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("room", room.clone())
                .attr("thread", thread.clone())
                .attr("draft", format!("{draft_chars} chars"))
                .attr_opt("editing", editing.clone())
                .flag("read-only", *read_only)
                .attr_opt("put-out", put_out.as_ref().map(|out| out.how.clone()))
                .attr_opt("selected", selected.clone())
                .attr_opt("reply-to", reply_to.clone())
                .attr_opt("reply-bell", reply_bell.clone())
                .attr("mark", mark.clone())
                .attr("count", count.to_string())
                .attr("mentions", mentions.to_string());
            if *subscription_offered {
                panel = panel.attr("subscription", subscription.clone());
            }
            for row in rows {
                let mut article = Node::new("article", row.reference.clone())
                    .with_ref(row.reference.clone())
                    .attr_opt("from", row.from.clone())
                    .flag("own", row.own)
                    .attr("state", row.state.clone());
                article.text.clone_from(&row.text);
                panel = panel.child(rich_attrs(article, row));
            }
            if let Some(confirm) = confirm {
                panel = panel.child(confirm_node(confirm));
            }
            if let Some(report) = report {
                panel = panel.child(report_node(report));
            }
            if let Some(link) = link {
                panel = panel.child(link_node(link));
            }
            if let Some(review) = attachment {
                panel = panel.child(review_node(review));
            }
            if let Some(deletion) = deletion {
                panel = panel.child(
                    Node::new("alertdialog", deletion.text.clone())
                        .attr("delete", deletion.row.clone())
                        .flag("unsent", deletion.unsent)
                        .attr_opt(
                            "reason",
                            deletion.reason_chars.map(|n| format!("{n} chars")),
                        ),
                );
            }
            if let Some(unsent) = unsent {
                panel = panel.child(unsent_node(unsent));
            }
            if let Some(identity) = identity {
                panel = panel.child(identity_node(identity));
            }
            if let Some(completion) = completion {
                panel = panel.child(completion_node(completion));
            }
            if let Some(vim) = vim {
                panel = panel.child(vim_node(vim));
            }
            if let Some(command) = command {
                panel = panel.child(command_node(command));
            }
            if let Some(rooms) = rooms {
                panel = panel.child(rooms_node(rooms));
            }
            if let Some(picker) = emoji_picker {
                panel = panel.child(emoji_picker_node(picker));
            }
            if let Some(send_as) = send_as {
                panel = panel.child(
                    Node::new("alertdialog", send_as.text.clone())
                        .attr("send", send_as.send.clone())
                        .attr("account", send_as.account.clone()),
                );
            }
            if let Some(long) = long_message {
                panel = panel.child(long_message_node(long));
            }
            if let Some(question) = paste {
                panel =
                    panel.child(Node::new("alertdialog", question.clone()).attr("asks", "paste"));
            }
            panel
        }
        PanelModel::Members {
            account,
            account_label: _,
            room,
            room_name: _,
            state,
            membership,
            filter,
            members,
            selected,
            report,
            chat,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("room", room.clone())
                .attr("state", state.clone())
                .attr("membership", membership.clone())
                .attr("filter", filter.clone())
                .attr_opt("selected", selected.clone());
            for member in members {
                let mut item = Node::new("listitem", member.reference.clone())
                    .with_ref(member.reference.clone())
                    .attr("membership", member.membership.clone())
                    .attr("role", member.role.clone())
                    .attr_opt("power", member.power.map(|p| p.to_string()))
                    .flag("own", member.own)
                    .flag("marked", member.marked)
                    .flag("selected", selected.as_ref() == Some(&member.reference));
                item.text.clone_from(&member.name);
                panel = panel.child(item);
            }
            if let Some(chat) = chat {
                panel = panel.child(
                    Node::new("alertdialog", chat.text.clone()).attr("chat", chat.member.clone()),
                );
            }
            if let Some(report) = report {
                panel = panel.child(report_node(report));
            }
            panel
        }
        PanelModel::Manage {
            account,
            account_label: _,
            room,
            room_name: _,
            state,
            space,
            lines,
            selected,
            changes,
            saving,
            questions,
            problems,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("room", room.clone())
                .attr("state", state.clone())
                .flag("space", *space)
                .attr("changes", changes.to_string())
                .attr("problems", problems.to_string())
                .attr_opt("saving", saving.clone());
            for (at, line) in lines.iter().enumerate() {
                panel = panel.child(
                    Node::new("listitem", line.line.clone())
                        .attr("value", line.value.clone())
                        .flag("changed", line.changed)
                        .flag("locked", line.locked)
                        .flag("selected", at == *selected),
                );
            }
            if !questions.is_empty() {
                panel = panel
                    .child(Node::new("alertdialog", "save").attr("warnings", questions.join(",")));
            }
            panel
        }
        PanelModel::SeveralRooms {
            account,
            account_label: _,
            side,
            rooms,
            read,
            lines,
            selected,
            settings,
            review,
            changes,
            to_make,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("side", side.clone())
                .attr("rooms", rooms.join(","))
                .flag("read", *read)
                .attr("settings", settings.to_string())
                .attr_opt("review", review.clone());
            // The list of changes stands in the place of the lines.
            if review.is_some() {
                panel = panel.attr("to_make", to_make.to_string());
                for (at, change) in changes.iter().enumerate() {
                    panel = panel.child(
                        Node::new("checkbox", change.line.clone())
                            .attr("room", change.room.clone())
                            .flag("checked", change.on)
                            .attr_opt("told", change.told.clone())
                            .flag("selected", at == *selected),
                    );
                }
                return panel;
            }
            for (at, line) in lines.iter().enumerate() {
                panel = panel.child(
                    Node::new("listitem", line.line.clone())
                        .attr("state", line.state.clone())
                        .attr_opt("chosen", line.chosen.map(|at| at.to_string()))
                        .attr("offers", line.offers.to_string())
                        .attr_opt(
                            "warnings",
                            (line.warnings > 0).then(|| line.warnings.to_string()),
                        )
                        .flag("edited", line.edited)
                        .flag("locked", line.locked)
                        .flag("selected", at == *selected),
                );
            }
            panel
        }
        PanelModel::Search {
            account,
            account_label: _,
            scope,
            left_out,
            room,
            room_name: _,
            query,
            state,
            found,
            exact,
            looked,
            unreadable,
            here,
            asks_depth,
            older,
            results,
            selected,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("scope", scope.clone())
                .attr("left_out", left_out.to_string())
                .attr_opt("room", room.clone())
                .attr("query", query.clone())
                .attr("state", state.clone())
                .attr("found", found.to_string())
                .flag("exact", *exact)
                .attr("looked", looked.to_string())
                .attr("unreadable", unreadable.to_string())
                .attr_opt("here", here.clone())
                .attr_opt("asks_depth", asks_depth.clone())
                .attr("older", older.clone())
                .attr_opt("selected", selected.clone());
            for result in results {
                let mut item = Node::new("listitem", result.reference.clone())
                    .with_ref(result.reference.clone())
                    .attr("room", result.room.clone())
                    .attr("accounts", result.accounts.join(","))
                    .attr("opens_as", result.opens_as.clone())
                    .attr_opt("sender", result.sender.clone())
                    .attr("time", result.time.to_string())
                    .attr_opt("has", result.has.clone())
                    .flag("selected", selected.as_ref() == Some(&result.reference));
                item.text = Some(result.text.clone());
                panel = panel.child(item);
            }
            panel
        }
        PanelModel::RoomInfo {
            account,
            account_label: _,
            room,
            room_name: _,
            state,
            topic,
            has_address,
            joined,
            invited,
            encrypted,
            join_rule,
            history,
            role,
            version,
            key_backup,
        } => panel
            .attr("account", account.clone())
            .attr("room", room.clone())
            .attr("state", state.clone())
            .attr_opt("topic", topic.clone())
            .flag("address", *has_address)
            .attr("joined", joined.to_string())
            .attr("invited", invited.to_string())
            .attr_opt("encrypted", encrypted.map(|e| e.to_string()))
            .attr_opt("join_rule", join_rule.clone())
            .attr_opt("history", history.clone())
            .attr_opt("key_backup", key_backup.clone())
            .attr_opt("role", role.clone())
            .attr_opt("version", version.clone()),
        PanelModel::Person {
            account,
            account_label: _,
            room,
            room_name: _,
            user,
            state,
            own,
            name,
            picture,
            banner,
            verified,
            membership,
            profile,
            profile_name,
            status,
            pronouns,
            bio,
            time,
            other_fields,
            fields_open,
            devices,
            blocked,
            block_button,
            devices_followed,
            devices_asked,
            names_through,
            rooms,
            spaces,
            rooms_asked,
            rooms_note,
            selected,
            device: selected_device,
            block,
            chat,
            report,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("room", room.clone())
                .attr("user", user.clone())
                .attr("state", state.clone())
                .flag("own", *own)
                .attr_opt("name", name.clone())
                .attr_opt("picture", picture.clone())
                .attr_opt("banner", banner.clone())
                .attr_opt("verified", verified.clone())
                .attr_opt("membership", membership.clone())
                .attr_opt("profile", profile.clone())
                .attr_opt("profile_name", profile_name.clone())
                .attr_opt("status", status.clone())
                .attr_opt("pronouns", pronouns.clone())
                .attr_opt("bio", bio.clone())
                .attr_opt("time", time.clone())
                .attr("other_fields", other_fields.to_string())
                .flag("fields_open", *fields_open)
                .attr_opt("blocked", blocked.map(|blocked| blocked.to_string()))
                .attr_opt("block_button", block_button.clone())
                .flag("devices_followed", *devices_followed)
                .attr_opt("devices_asked", devices_asked.clone())
                .attr_opt("names_through", names_through.clone())
                .attr_opt("rooms_asked", rooms_asked.clone())
                .attr_opt("rooms_note", rooms_note.clone())
                .attr_opt("selected", selected.clone());
            for (at, device) in devices.iter().enumerate() {
                let mut item = Node::new("listitem", format!("device {}", at + 1))
                    .with_ref(device.reference.clone())
                    .attr("trust", device.trust.clone())
                    .attr("reads", device.reads.clone())
                    .flag("this", device.this)
                    .attr_opt("button", device.button.clone())
                    .flag(
                        "selected",
                        selected_device.as_ref() == Some(&device.reference),
                    );
                for (what, accounts) in [
                    ("blocked_by", &device.blocked_by),
                    ("blocking", &device.blocking),
                ] {
                    let joined = (!accounts.is_empty()).then(|| accounts.join(" "));
                    item = item.attr_opt(what, joined);
                }
                for failed in &device.block_failed {
                    item = item.child(
                        Node::new("status", "not blocked")
                            .attr("account", failed.account.clone())
                            .attr("why", failed.why.clone()),
                    );
                }
                item.text.clone_from(&device.name);
                panel = panel.child(item);
            }
            let kinds = rooms
                .iter()
                .map(|room| (false, room))
                .chain(spaces.iter().map(|space| (true, space)));
            for (space, room) in kinds {
                let mut item = Node::new("button", room.reference.clone())
                    .with_ref(room.reference.clone())
                    .flag("space", space)
                    .attr("account", room.account.clone())
                    .attr("accounts", room.accounts.join(" "))
                    .attr_opt("nick", room.nick.clone())
                    .attr_opt("role", room.role.clone())
                    .attr_opt("power", room.power.map(|power| power.to_string()))
                    .flag("selected", selected.as_ref() == Some(&room.reference));
                item.text = Some(room.name.clone());
                panel = panel.child(item);
            }
            if let Some(ask) = block {
                panel = panel.child(
                    Node::new("alertdialog", ask.text.clone())
                        .attr_opt("device", ask.device.clone())
                        .attr("act", ask.act.clone())
                        .attr("all", ask.all.join(" "))
                        .attr("others", ask.others.join(" ")),
                );
            }
            if let Some(chat) = chat {
                panel = panel.child(
                    Node::new("alertdialog", chat.text.clone()).attr("chat", chat.member.clone()),
                );
            }
            if let Some(report) = report {
                panel = panel.child(report_node(report));
            }
            panel
        }
        PanelModel::Event {
            account,
            account_label: _,
            room,
            room_name: _,
            opened_from,
            state,
            rows,
            target,
            selected,
            link,
            preview,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("room", room.clone())
                .attr("from", opened_from.clone())
                .attr("state", state.clone())
                .attr_opt("target", target.clone())
                .attr_opt("selected", selected.clone());
            if let Some(preview) = preview {
                panel = panel.child(
                    Node::new("note", preview.says.clone())
                        .attr_opt("asking", preview.asking.clone())
                        .attr_opt("failed", preview.failed.clone())
                        .flag("older", preview.older)
                        .attr_opt("way-in", preview.way_in.clone())
                        .flag("joining", preview.joining)
                        .attr_opt("members", preview.members.map(|n| n.to_string())),
                );
            }
            for row in rows {
                let mut article = Node::new("article", row.reference.clone())
                    .with_ref(row.reference.clone())
                    .attr_opt("from", row.from.clone())
                    .flag("own", row.own)
                    .flag("selected", selected.as_ref() == Some(&row.reference))
                    .attr("state", row.state.clone());
                article.text.clone_from(&row.text);
                panel = panel.child(rich_attrs(article, row));
            }
            if let Some(link) = link {
                panel = panel.child(link_node(link));
            }
            panel
        }
        PanelModel::ThreadList {
            account,
            account_label: _,
            room,
            room_name,
            filter,
            paging,
            entries,
            selected: _,
            room_unread,
            room_count,
            room_mentions,
        } => {
            let mut threads = Node::new("list", room_name.clone());
            for entry in entries {
                let mut node = Node::new("listitem", entry.root_text.clone())
                    .with_ref(entry.reference.clone())
                    .flag("selected", entry.selected)
                    .attr("replies", entry.replies.to_string())
                    .attr("mark", entry.mark.clone())
                    .attr("count", entry.count.to_string())
                    .attr("subscription", entry.subscription.clone())
                    .flag("open", entry.open);
                node.text = Some(entry.root_sender.clone());
                threads = threads.child(node);
            }
            panel
                .attr("account", account.clone())
                .attr("room", room.clone())
                .attr("filter", filter.clone())
                .attr("paging", paging.clone())
                .flag("unread", *room_unread)
                .attr("count", room_count.to_string())
                .attr("mentions", room_mentions.to_string())
                .child(threads)
        }
        PanelModel::AccountManager {
            selected,
            rename,
            removal,
            add,
            connection,
            devices,
            deed,
            exits,
            exit,
            reconnecting,
            left_stopped,
            circuit,
        } => {
            let panel = panel
                .attr_opt("selected", selected.clone())
                .flag("vpn_exit", *exit)
                .flag("reconnecting", *reconnecting)
                .flag("left_stopped", *left_stopped);
            let panel = match circuit {
                None => panel,
                Some(circuit) => {
                    let mut list = Node::new("list", "tor circuits")
                        .attr("says", circuit.says.clone())
                        .flag("addresses", circuit.addresses);
                    for stops in &circuit.circuits {
                        list = list.child(Node::new("listitem", stops.join(" ")));
                    }
                    panel.child(list)
                }
            };
            let panel = match exits {
                None => panel,
                Some(exits) => {
                    let mut lists = Node::new("list", "vpn exits")
                        .attr_opt("busy", exits.busy.clone())
                        .attr_opt("problem", exits.problem.clone())
                        .flag("may_fetch", exits.may_fetch);
                    for list in exits.lists.iter().flatten() {
                        lists = lists.child(
                            Node::new("listitem", list.list.clone())
                                .attr("exits", list.exits.to_string())
                                .attr("up", list.up.to_string())
                                .attr("countries", list.countries.to_string()),
                        );
                    }
                    panel.child(lists)
                }
            };
            let panel = match connection {
                None => panel,
                Some(form) => panel.child(
                    Node::new("dialog", "change the connection")
                        .attr("account", form.account.clone())
                        .attr("now", form.now.clone())
                        .attr("chosen", form.connection.clone())
                        .attr_opt("address", form.endpoint_chars.map(|n| format!("{n} chars")))
                        .flag("vpn_exit", form.exit)
                        .flag("problem", form.problem),
                ),
            };
            let panel = match devices {
                None => panel,
                Some(list) => {
                    let mut grid = Node::new("grid", "devices")
                        .attr("account", list.account.clone())
                        .attr("state", list.state.clone())
                        .flag("by_page", list.by_page)
                        .flag("addresses", list.addresses)
                        .attr_opt("page", list.page.clone());
                    for device in &list.devices {
                        grid = grid.child(
                            Node::new("row", format!("device {}", device.device))
                                .flag("this", device.this)
                                .flag("verified", device.verified == Some(true))
                                .attr_opt("trust", device.trust.clone())
                                .flag("selected", device.selected),
                        );
                    }
                    panel.child(grid)
                }
            };
            let panel = match deed {
                None => panel,
                Some(deed) => panel.child(
                    Node::new("dialog", deed.kind.clone())
                        .attr("account", deed.account.clone())
                        .attr("devices", deed.devices.to_string())
                        .attr("stage", deed.stage.clone())
                        .flag("erase", deed.erase)
                        .attr_opt("page", deed.page.clone()),
                ),
            };
            let panel = match add {
                None => panel,
                Some(add) => panel.child(
                    Node::new("dialog", "add an account")
                        .attr("user", format!("{} chars", add.user_chars))
                        .attr_opt(
                            "homeserver",
                            add.homeserver_chars.map(|n| format!("{n} chars")),
                        )
                        .flag("password", add.password)
                        .flag("vpn_exit", add.exit)
                        .flag("sending", add.sending)
                        .attr_opt("problem", add.problem.clone()),
                ),
            };
            let panel = match rename {
                None => panel,
                Some(rename) => panel.child(
                    Node::new("dialog", "rename device")
                        .attr("account", rename.account.clone())
                        .attr("stage", rename.stage.clone())
                        .attr("name", format!("{} chars", rename.name_chars))
                        .attr_opt("flagged", rename.flagged.clone()),
                ),
            };
            match removal {
                None => panel,
                Some(removal) => panel.child(
                    Node::new("dialog", "remove account")
                        .attr("account", removal.account.clone())
                        .attr("kind", removal.kind.clone())
                        .attr("stage", removal.stage.clone())
                        .attr_opt("step", removal.step.clone()),
                ),
            }
        }
        PanelModel::Features { rows } => {
            let mut grid = Node::new("grid", "features");
            for row in rows {
                let mut node = Node::new("row", format!("{} {}", row.account, row.module))
                    .attr("account", row.account.clone())
                    .attr("module", row.module.clone())
                    .attr("reason", row.reason.clone());
                if let Some(active) = row.active {
                    node = node.flag("active", active);
                }
                for service in &row.services {
                    node = node.child(
                        Node::new("status", service.service.clone())
                            .attr("status", service.status.clone()),
                    );
                }
                grid = grid.child(node);
            }
            panel.child(grid)
        }
        PanelModel::NewTab {
            filter,
            entries,
            selected,
        } => {
            let mut list = Node::new("listbox", "new tab");
            for (i, entry) in entries.iter().enumerate() {
                list = list.child(
                    Node::new("option", entry.name.clone())
                        .flag("selected", *selected == Some(i))
                        .attr("view", entry.view.clone())
                        .attr_opt("account", entry.account.clone())
                        .attr_opt("room", entry.room.clone()),
                );
            }
            panel.attr_opt("filter", filter.clone()).child(list)
        }
        PanelModel::Source {
            account,
            account_label: _,
            room,
            room_name: _,
            row,
            held,
            loaded,
            local_echo,
            edited,
            encrypted,
            shield,
            shield_code,
            redacted,
            real_text,
            my_accounts,
        } => panel
            .attr("account", account.clone())
            .attr("room", room.clone())
            .attr("row", row.clone())
            .flag("held", *held)
            .flag("loaded", *loaded)
            .flag("local_echo", *local_echo)
            .flag("edited", *edited)
            .flag("encrypted", *encrypted)
            .attr("shield", shield.clone())
            .attr_opt("shield_code", shield_code.clone())
            .flag("redacted", *redacted)
            .flag("real_text", *real_text)
            .flag("my_accounts", *my_accounts),
        PanelModel::Inbox {
            tab,
            filter,
            show_read,
            waiting,
            invites,
            requests,
            removals,
            to_look,
            rows,
            selected,
            asking,
            leaving,
        } => {
            let mut list = Node::new("listbox", "inbox rows");
            for (at, row) in rows.iter().enumerate() {
                list = list.child(
                    Node::new("option", row.name.clone())
                        .flag("selected", *selected == Some(at))
                        .attr("kind", row.kind.clone())
                        .attr("account", row.account.clone())
                        .attr("room", row.room.clone())
                        .attr_opt("user", row.user.map(|n| n.to_string()))
                        .attr_opt("message", row.message.map(|n| n.to_string()))
                        .attr_opt("text", row.text.clone())
                        .attr_opt("unread", (row.unread > 0).then(|| row.unread.to_string()))
                        .flag("mention", row.mention)
                        .flag("thread", row.thread)
                        .flag("read", row.read),
                );
            }
            let mut panel = panel
                .attr("tab", tab.clone())
                .attr("filter", filter.clone())
                .flag("show_read", *show_read)
                .attr("waiting", waiting.to_string())
                .attr("invites", invites.to_string())
                .attr("requests", requests.to_string())
                .attr("removals", removals.to_string())
                .attr_opt("to_look", (*to_look > 0).then(|| to_look.to_string()))
                .child(list);
            if let Some(rooms) = asking {
                panel = panel
                    .child(Node::new("dialog", "mark all read").attr("rooms", rooms.to_string()));
            }
            if let Some(question) = leaving {
                panel = panel.child(leaving_node(question));
            }
            panel
        }
        PanelModel::Tasks {
            tasks,
            selected,
            active,
            missed,
        } => {
            let mut list = Node::new("listbox", "tasks");
            for task in tasks {
                list = list.child(
                    Node::new("option", format!("task {}", task.task))
                        .attr("kind", task.kind.clone())
                        .attr("state", task.state.clone())
                        .attr_opt("account", task.account.clone())
                        .flag("put_off", task.put_off)
                        .attr("done", format!("{} of {}", task.done, task.steps))
                        .attr_opt("not_done", some_of(task.not_done))
                        .attr_opt("unclear", some_of(task.unclear))
                        .attr_opt("not_sent", some_of(task.not_sent))
                        .flag("open", task.open)
                        .attr("offers", task.offers.join(" ")),
                );
            }
            panel
                .attr("active", active.to_string())
                .attr("missed", missed.to_string())
                .attr_opt("selected", selected.map(|row| row.to_string()))
                .child(list)
        }
        PanelModel::ThemeEditor {
            theme,
            own,
            tab,
            slider,
            open,
            pointing,
            unsaved,
            rows,
        } => {
            let mut list = Node::new("listbox", "the theme's values");
            for row in rows {
                list = list.child(
                    Node::new("option", row.title.clone())
                        .flag("selected", row.selected)
                        .attr("value", row.name.clone())
                        .attr("is", row.value.clone())
                        .flag("changed", row.changed)
                        .flag("hard_to_read", row.hard_to_read),
                );
            }
            panel
                .attr("theme", theme.clone())
                .flag("own", *own)
                .attr("tab", tab.clone())
                .attr("slider", slider.clone())
                .attr_opt("open", open.clone())
                .flag("pointing", *pointing)
                .attr("unsaved", unsaved.to_string())
                .child(list)
        }
        PanelModel::NetworkMap {
            spaces,
            rooms,
            people,
            accounts,
            canonical_edges,
            listed_edges,
            people_lines,
            chosen,
            connections,
            hidden,
            direct_chats,
            talk_lines,
            circles,
            type_colours,
            pictures,
            space_rooms,
            account_filter,
            size_mode,
            window,
            labels,
            show_hierarchy,
            show_hulls,
            show_people,
            live_signals,
            activity_partial,
            members_synced_rooms,
            members_total_rooms,
            syncing_members,
            zoom_pct,
            inspector_open,
            choosing_account,
            selected,
        } => {
            let mut panel = panel
                .attr("spaces", spaces.to_string())
                .attr("rooms", rooms.to_string())
                .attr("people", people.to_string())
                .attr("accounts", accounts.to_string())
                .attr("canonical_edges", canonical_edges.to_string())
                .attr("listed_edges", listed_edges.to_string())
                .attr("people_lines", people_lines.to_string())
                .attr("chosen", chosen.to_string())
                .attr("connections", connections.to_string())
                .attr("hidden", hidden.to_string())
                .attr("direct_chats", direct_chats.clone())
                .flag("talk_lines", *talk_lines)
                .flag("circles", *circles)
                .flag("type_colours", *type_colours)
                .flag("pictures", *pictures)
                .flag("space_rooms", *space_rooms)
                .attr_opt("account_filter", account_filter.clone())
                .attr("size_mode", size_mode.clone())
                .attr("window", window.clone())
                .attr("labels", labels.clone())
                .flag("show_hierarchy", *show_hierarchy)
                .flag("show_hulls", *show_hulls)
                .flag("show_people", *show_people)
                .flag("live_signals", *live_signals)
                .flag("activity_partial", *activity_partial)
                .attr("members_synced_rooms", members_synced_rooms.to_string())
                .attr("members_total_rooms", members_total_rooms.to_string())
                .flag("syncing_members", *syncing_members)
                .attr("zoom_pct", zoom_pct.to_string())
                .flag("inspector_open", *inspector_open);
            if !choosing_account.is_empty() {
                panel = panel.attr("choosing_account", choosing_account.join(","));
            }
            if let Some(sel) = selected {
                let mut node = Node::new("region", format!("selected {}: {}", sel.kind, sel.label))
                    .attr("kind", sel.kind.clone())
                    .attr("id", sel.id.to_string())
                    .attr("members", sel.members.to_string())
                    .attr("msgs_per_day_tenths", sel.msgs_per_day_tenths.to_string())
                    .attr("member_score", sel.member_score.to_string())
                    .attr("activity_score", sel.activity_score.to_string())
                    .flag("pinned", sel.pinned)
                    .attr("canonical_parents", sel.canonical_parents.to_string())
                    .attr("listed_parents", sel.listed_parents.to_string());
                if !sel.seen_by.is_empty() {
                    node = node.attr("seen_by", sel.seen_by.join(","));
                }
                panel = panel.child(node);
            }
            panel
        }
        PanelModel::Privacy {
            severity,
            account,
            shows_addresses,
            shows_dismissed,
            dismissed,
            high,
            accounts,
            findings,
            selected,
        } => {
            let mut list = Node::new("listbox", "what the accounts give away");
            for account in accounts {
                list = list.child(
                    Node::new("option", account.route.clone())
                        .flag("selected", account.selected)
                        .attr("account", account.account.clone())
                        .attr("checked", account.checked.clone()),
                );
            }
            for finding in findings {
                list = list.child(
                    Node::new("option", finding.title.clone())
                        .flag("selected", *selected == Some(finding.number))
                        .attr("finding", finding.number.to_string())
                        .attr("kind", finding.kind.clone())
                        .attr("severity", finding.severity.clone())
                        .attr("accounts", finding.accounts.join(" "))
                        .flag("dismissed", finding.dismissed)
                        .attr("ways", finding.ways.join(" | ")),
                );
            }
            panel
                .attr("severity", severity.clone())
                .attr_opt("account", account.clone())
                .flag("shows_addresses", *shows_addresses)
                .flag("shows_dismissed", *shows_dismissed)
                .attr("dismissed", dismissed.to_string())
                .attr("high", high.to_string())
                .child(list)
        }
        PanelModel::Log {
            query,
            malformed,
            kept,
            dropped,
            rows,
            selected,
            range_start,
            range_end,
            chosen,
            marking,
            follow,
            detail,
            field,
            sort_column,
            descending,
            session_filter,
            editing_session_filter,
        } => {
            let mut panel = panel
                .attr("query", query.clone())
                .attr("kept", kept.to_string())
                .attr("dropped", dropped.to_string())
                .attr_opt("selected", selected.map(|s| s.to_string()))
                .attr_opt("range_start", range_start.map(|s| s.to_string()))
                .attr_opt("range_end", range_end.map(|s| s.to_string()))
                .attr("chosen", chosen.to_string())
                .flag("marking", *marking)
                .flag("follow", *follow)
                .flag("detail", *detail)
                .attr_opt("field", field.clone())
                .attr("sort", sort_column.clone())
                .flag("descending", *descending)
                .flag("session_filter", *session_filter)
                .flag("editing_session_filter", *editing_session_filter);
            for term in malformed {
                panel = panel.child(Node::new("ignored", term.clone()));
            }
            let mut list = Node::new("list", "log records");
            for row in rows {
                list = list.child(
                    Node::new("record", format!("{} {}", row.seq, row.name))
                        .attr("level", row.level.clone())
                        .attr_opt("account", row.account.clone())
                        .attr("target", row.target.clone())
                        .attr("fields", row.fields.join(" "))
                        .flag("chosen", row.chosen),
                );
            }
            panel.child(list)
        }
        PanelModel::Verification {
            account,
            account_label: _,
            device,
            recovery,
            backup,
            flows,
            selected,
            recovery_key_shown,
            recovery_entry_open,
            key_file,
            replaced,
            recovery_task,
            clipboard,
            reset,
        } => {
            let mut panel = panel
                .attr("account", account.clone())
                .attr("device", device.clone())
                .attr("recovery", recovery.clone())
                .attr("backup", backup.clone())
                .attr_opt("selected", selected.clone())
                .attr_opt("recovery_task", recovery_task.clone())
                .attr_opt("clipboard", clipboard.clone());
            if let Some(reset) = reset {
                panel = panel.child(
                    Node::new("reset", reset.stage.clone())
                        .attr_opt("question", reset.question.clone())
                        .attr_opt("said", reset.said.clone())
                        .attr("safer", reset.safer.join(" "))
                        .attr("offers", reset.offers.join(" "))
                        .flag("approval", reset.approval),
                );
            }
            for flow in flows {
                let mut item = Node::new("listitem", flow.reference.clone())
                    .with_ref(flow.reference.clone())
                    .attr("step", flow.step.clone())
                    .attr("actions", flow.actions.join(" "))
                    .flag("outgoing", flow.outgoing)
                    .flag("selected", selected.as_ref() == Some(&flow.reference));
                if let Some(own) = flow.own_user {
                    item = item.flag("own_user", own);
                }
                for (i, emoji) in flow.emoji.iter().enumerate() {
                    let mut e = Node::new("listitem", format!("emoji {}", i + 1));
                    e.text = Some(format!("{} {}", emoji.symbol, emoji.description));
                    item = item.child(e);
                }
                panel = panel.child(item);
            }
            // Never the key, nor what the field holds.
            if *recovery_key_shown {
                panel = panel.child(Node::new("dialog", "recovery key, shown once"));
            }
            if *replaced {
                panel =
                    panel.child(Node::new("alert", String::new()).flag("replaced_identity", true));
            }
            if *recovery_entry_open {
                panel = panel.child(Node::new("dialog", "enter the recovery key"));
            }
            if let Some(act) = key_file {
                panel = panel.child(
                    Node::new("dialog", "passphrase of a key file").attr("act", act.clone()),
                );
            }
            panel
        }
    }
}

/// Quotes `text` for the ARIA format: `"` and `\` escaped, newlines as `\n`.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

/// The tree in Playwright's ARIA snapshot form, `- role "name" [attr]`, one
/// node per line, two spaces of indent per level.
pub(crate) fn aria(node: &Node) -> String {
    let mut out = String::new();
    write_aria(node, 0, &mut out);
    out
}

fn write_aria(node: &Node, depth: usize, out: &mut String) {
    // Writing to a String cannot fail.
    let _infallible = write!(
        out,
        "{:indent$}- {} {}",
        "",
        node.role,
        quoted(&node.name),
        indent = depth * 2
    );
    if let Some(reference) = &node.reference {
        let _infallible = write!(out, " [ref={reference}]");
    }
    for (key, value) in &node.attrs {
        let _infallible = match value {
            Some(v) => write!(out, " [{key}={v}]"),
            None => write!(out, " [{key}]"),
        };
    }
    if let Some(text) = &node.text {
        let _infallible = write!(out, " text={}", quoted(text));
    }
    out.push('\n');
    for child in &node.children {
        write_aria(child, depth + 1, out);
    }
}

/// Every node with a ref whose name or text contains `text` (ignoring case),
/// and whose role is `role` when one is given, in document order.
pub(crate) fn find(node: &Node, text: &str, role: Option<&str>) -> Vec<Value> {
    let wanted = text.to_lowercase();
    let mut found = Vec::new();
    walk_find(node, &wanted, role, &mut found);
    found
}

fn walk_find(node: &Node, wanted: &str, role: Option<&str>, found: &mut Vec<Value>) {
    let matches = |s: &str| s.to_lowercase().contains(wanted);
    if let Some(reference) = &node.reference
        && role.is_none_or(|r| r == node.role)
        && (matches(&node.name) || node.text.as_deref().is_some_and(matches))
    {
        found.push(json!({
            "ref": reference,
            "role": node.role,
            "name": node.name,
            "text": node.text,
        }));
    }
    for child in &node.children {
        walk_find(child, wanted, role, found);
    }
}

/// The panel `wanted` names: its full ref (`panel:timeline#2`), `panel:#2`,
/// or its bare `PanelId` (`2`). Which panel that is, if any, is the core's
/// `find_panel` (CT-12): this parses the ref (EX-5), lists the layout's
/// panels in the order [`panel_by_id`] walks them, each with its number and
/// view, and takes the panel at the place the core answers.
pub(crate) fn find_panel<'a>(snapshot: &'a Snapshot, wanted: &str) -> Option<&'a PanelSnapshot> {
    let (id, view) = panel_ref_parts(wanted)?;
    let panels = layout_panels(snapshot);
    let seen: Vec<PanelSeen<'_>> = panels
        .iter()
        .map(|panel| PanelSeen {
            id: panel.id,
            view: panel.view.as_bytes(),
        })
        .collect();
    let at = kyubi_core::ctl::find_panel(&seen, id, view.map(str::as_bytes))?;
    panels.get(at).copied()
}

/// The layout's panels, region by region and each tree depth first: the
/// order [`panel_by_id`] walks them in.
fn layout_panels(snapshot: &Snapshot) -> Vec<&PanelSnapshot> {
    fn walk<'a>(node: &'a NodeSnapshot, out: &mut Vec<&'a PanelSnapshot>) {
        match node {
            NodeSnapshot::Split { children, .. } => {
                for child in children {
                    walk(child, out);
                }
            }
            NodeSnapshot::TabGroup { panels, .. } => out.extend(panels),
        }
    }
    let mut out = Vec::new();
    for root in snapshot.regions.iter().filter_map(|r| r.tree.as_ref()) {
        walk(root, &mut out);
    }
    out
}

/// The parts of a panel's ref (EX-5): the number after its last `#` (or
/// the whole text, for a bare `PanelId`), and the view a full ref
/// (`panel:<view>#<id>`) names; `panel:#<id>` names none. `None` for text
/// that ends in no number.
fn panel_ref_parts(wanted: &str) -> Option<(u64, Option<&str>)> {
    let id = wanted
        .rsplit_once('#')
        .map_or(wanted, |(_, id)| id)
        .parse::<u64>()
        .ok()?;
    let view = wanted
        .strip_prefix("panel:")
        .and_then(|rest| rest.split_once('#'))
        .map(|(view, _)| view)
        .filter(|view| !view.is_empty());
    Some((id, view))
}

/// The ref `wait focus` was given, parsed (EX-5): `group:<id>`, a panel's
/// ref as [`find_panel`] reads it, or other text.
pub(crate) fn focus_ref(wanted: &str) -> FocusRef<'_> {
    if let Some(group) = wanted.strip_prefix("group:") {
        FocusRef::Group(group.as_bytes())
    } else if let Some((id, view)) = panel_ref_parts(wanted) {
        FocusRef::Panel {
            id,
            view: view.map(str::as_bytes),
        }
    } else {
        FocusRef::Other
    }
}

/// The panel with the number `id` in the snapshot's layout.
pub(crate) fn panel_by_id(snapshot: &Snapshot, id: u64) -> Option<&PanelSnapshot> {
    snapshot
        .regions
        .iter()
        .filter_map(|r| r.tree.as_ref())
        .find_map(|root| panel_in(root, id))
}

fn panel_in(node: &NodeSnapshot, id: u64) -> Option<&PanelSnapshot> {
    match node {
        NodeSnapshot::Split { children, .. } => children.iter().find_map(|c| panel_in(c, id)),
        NodeSnapshot::TabGroup { panels, .. } => panels.iter().find(|p| p.id == id),
    }
}

/// The app's snapshot, redacted unless `unredacted` is asked for and the
/// session is a fixture automation session.
pub(crate) fn fetch_snapshot(
    root: &std::path::Path,
    unredacted: bool,
) -> Result<Snapshot, crate::Failure> {
    match crate::call(
        root,
        &kyubi_automation_proto::Request::Snapshot { unredacted },
    )? {
        kyubi_automation_proto::Response::Snapshot(snapshot) => Ok(*snapshot),
        other => Err(crate::unexpected(&other)),
    }
}

/// How `snapshot` narrows what it prints: a subtree, a depth, one part.
pub(crate) struct Narrow<'a> {
    /// The ref of the subtree's root.
    pub(crate) root: Option<&'a str>,
    /// How many levels below that root to keep.
    pub(crate) depth: Option<usize>,
    /// `tree`, `layout` or `focus`.
    pub(crate) only: Option<&'a str>,
}

impl Narrow<'_> {
    fn narrows_tree(&self) -> bool {
        self.root.is_some() || self.depth.is_some() || self.only == Some("tree")
    }
}

/// The layout part of the tree: the regions, splits, groups and panels,
/// without the panels' view models and without the account list.
pub(crate) fn layout_tree(snapshot: &Snapshot) -> Node {
    fn strip_models(node: &mut Node) {
        if node.role == "panel" {
            node.children.clear();
        } else {
            node.children.iter_mut().for_each(strip_models);
        }
    }
    let mut window = tree(snapshot);
    window.children.retain(|c| c.role != "list");
    strip_models(&mut window);
    window
}

/// The node with the ref `wanted`, with its subtree.
fn subtree(node: Node, wanted: &str) -> Option<Node> {
    if node.reference.as_deref() == Some(wanted) {
        return Some(node);
    }
    node.children.into_iter().find_map(|c| subtree(c, wanted))
}

/// Keeps `depth` levels of children below `node`.
fn prune(node: &mut Node, depth: usize) {
    if depth == 0 {
        node.children.clear();
    } else {
        for child in &mut node.children {
            prune(child, depth - 1);
        }
    }
}

/// A node as JSON: its role, name, ref, attributes (a flag as `true`),
/// text and children.
fn node_json(node: &Node) -> Value {
    let attrs: serde_json::Map<String, Value> = node
        .attrs
        .iter()
        .map(|(k, v)| {
            (
                k.clone(),
                v.clone().map_or(Value::Bool(true), Value::String),
            )
        })
        .collect();
    let children: Vec<Value> = node.children.iter().map(node_json).collect();
    json!({
        "role": node.role,
        "name": node.name,
        "ref": node.reference,
        "attrs": attrs,
        "text": node.text,
        "children": children,
    })
}

/// The focus part: the focused panel and group, the zoomed group, whether
/// hint mode runs, and the dialogs the panels hold open, each with its
/// panel. `blocking` says that a dialog waits for an answer. Which dialogs
/// those are, and whether one blocks, is the core's `open_dialogs`
/// (CT-10): this lists the tree's nodes in document order, each with
/// whether it stands under a panel's node.
fn focus_part(snapshot: &Snapshot) -> Value {
    /// A node, whether a panel's node stands above it, and the ref of the
    /// nearest such panel.
    type Placed<'a> = (&'a Node, bool, Option<&'a str>);
    fn walk<'a>(node: &'a Node, in_panel: bool, panel: Option<&'a str>, out: &mut Vec<Placed<'a>>) {
        out.push((node, in_panel, panel));
        let is_panel = node.role == "panel";
        let panel = if is_panel {
            node.reference.as_deref()
        } else {
            panel
        };
        for child in &node.children {
            walk(child, in_panel || is_panel, panel, out);
        }
    }
    let tree = tree(snapshot);
    let mut nodes = Vec::new();
    walk(&tree, false, None, &mut nodes);
    let seen: Vec<NodeSeen<'_>> = nodes
        .iter()
        .map(|&(node, in_panel, _)| NodeSeen {
            role: node.role.as_bytes(),
            in_panel,
        })
        .collect();
    let dialogs = kyubi_core::ctl::open_dialogs(&seen);
    let open: Vec<Value> = dialogs
        .open
        .iter()
        .filter_map(|&at| nodes.get(at))
        .map(|&(node, _, panel)| json!({ "panel": panel, "role": node.role, "name": node.name }))
        .collect();
    let focused = find_panel(snapshot, &snapshot.focus_panel.to_string()).map(panel_ref);
    json!({
        "focused_panel": focused,
        "focus_group": format!("group:{}", snapshot.focus_group),
        "zoomed": snapshot.zoomed.as_ref().map(|z| format!("group:{z}")),
        "hint_mode": !snapshot.hints.is_empty(),
        "dialogs": open,
        "blocking": dialogs.blocking,
        "unredacted": snapshot.unredacted,
    })
}

/// Removes every `model` field, at any depth.
fn without_models(value: &mut Value) {
    match value {
        Value::Object(map) => {
            map.remove("model");
            map.values_mut().for_each(without_models);
        }
        Value::Array(items) => items.iter_mut().for_each(without_models),
        _ => {}
    }
}

/// `snapshot`: the JSON snapshot; with `--format aria`, the tree as ARIA
/// text in the `aria` field; with `--panel`, that panel alone; with
/// `--root`, `--depth` or `--only tree`, that part of the semantic tree (as
/// JSON in `tree`, or as ARIA text); `--only layout` without the panels'
/// view models; `--only focus`, the focus part.
pub(crate) fn snapshot(
    root: &std::path::Path,
    unredacted: bool,
    format: &str,
    panel: Option<&str>,
    narrow: &Narrow<'_>,
) -> Result<Value, crate::Failure> {
    let snap = fetch_snapshot(root, unredacted)?;
    let failed = |e: serde_json::Error| {
        crate::Failure::new(1, "Failed", format!("could not encode the snapshot: {e}"))
    };
    if let Some(wanted) = panel {
        let found = find_panel(&snap, wanted).ok_or_else(|| {
            crate::Failure::new(1, "NotFound", "no panel with that ref in the layout")
        })?;
        return Ok(json!({
            "ref": panel_ref(found),
            "panel": serde_json::to_value(found).map_err(failed)?,
            "unredacted": snap.unredacted,
        }));
    }
    if narrow.only == Some("focus") {
        return Ok(focus_part(&snap));
    }
    let layout = narrow.only == Some("layout");
    if format == "json" && layout && !narrow.narrows_tree() {
        let mut regions = serde_json::to_value(&snap.regions).map_err(failed)?;
        without_models(&mut regions);
        return Ok(json!({
            "regions": regions,
            "focus_group": snap.focus_group,
            "focus_panel": snap.focus_panel,
            "zoomed": snap.zoomed,
            "revision": snap.revision,
            "unredacted": snap.unredacted,
        }));
    }
    if format == "aria" || layout || narrow.narrows_tree() {
        let mut node = if layout {
            layout_tree(&snap)
        } else {
            tree(&snap)
        };
        if let Some(wanted) = narrow.root {
            node = subtree(node, wanted).ok_or_else(|| {
                crate::Failure::new(1, "NotFound", "no node with that ref in the tree")
            })?;
        }
        if let Some(depth) = narrow.depth {
            prune(&mut node, depth);
        }
        let mut out = json!({
            "revision": snap.revision,
            "data_revision": snap.data_revision,
            "unredacted": snap.unredacted,
        });
        if format == "aria" {
            out["aria"] = aria(&node).into();
        } else {
            out["tree"] = node_json(&node);
        }
        return Ok(out);
    }
    serde_json::to_value(&snap).map_err(failed)
}

/// The open emoji picker.
fn emoji_picker_node(picker: &EmojiPickerSnapshot) -> Node {
    Node::new("dialog", "emoji".to_owned())
        .attr("for", picker.of.clone())
        .attr("shows", picker.shows.clone())
        .attr("query", format!("{} chars", picker.query_chars))
        .attr("listed", picker.listed.to_string())
        .attr_opt("category", picker.category.clone())
        .attr_opt("selected", picker.selected.clone())
}

/// The composer's open completion menu.
fn completion_node(menu: &CompletionSnapshot) -> Node {
    let mut list = Node::new("listbox", menu.kind.clone());
    for (n, entry) in menu.entries.iter().enumerate() {
        list =
            list.child(Node::new("option", entry.clone()).flag("selected", n + 1 == menu.selected));
    }
    list
}

/// The mode of a composer with Vim's keys, and the keys that wait.
fn vim_node(vim: &VimSnapshot) -> Node {
    let mut node = Node::new("status", format!("{} mode", vim.mode));
    if !vim.pending.is_empty() {
        node = node.attr("pending", vim.pending.clone());
    }
    node
}

/// The slash command a composer holds.
fn command_node(command: &CommandSnapshot) -> Node {
    Node::new("command", command.usage.clone())
        .attr_opt("here", command.here.clone())
        .attr_opt("problem", command.problem.clone())
}

/// A count worth saying.
fn some_of(count: usize) -> Option<String> {
    (count > 0).then(|| count.to_string())
}

/// A panel's attachment review dialog.
fn review_node(review: &AttachmentReviewSnapshot) -> Node {
    Node::new("dialog", "attachment")
        .attr("stage", review.stage.clone())
        .attr_opt("done", review.done.clone())
        .attr_opt("name", review.name.clone())
        .attr("findings", review.findings.join(","))
        .flag("confirmed", review.confirmed)
        .attr("naming", review.naming.clone())
        .flag("original-quality", review.original_quality)
        .flag("replies", review.replies)
        .attr("caption", format!("{} chars", review.caption_chars))
}

/// The question before rooms are joined or left by a command.
fn rooms_node(question: &RoomsSnapshot) -> Node {
    Node::new("alertdialog", format!("{} rooms", question.act))
        .attr("stage", question.stage.clone())
        .attr("rooms", question.rooms.join(" "))
        .attr_opt("left_out", {
            let places: Vec<String> = question.left_out.iter().map(ToString::to_string).collect();
            (!places.is_empty()).then(|| places.join(" "))
        })
        .attr_opt("selected", question.selected.map(|at| at.to_string()))
        .attr_opt(
            "reason",
            question.reason_chars.map(|n| format!("{n} chars")),
        )
        .flag("dry_run", question.dry_run)
}

/// What a panel's room says of changed identities.
fn identity_node(identity: &IdentitySnapshot) -> Node {
    let node = Node::new("status", String::new())
        .attr("identity_changed", identity.change.clone())
        .attr("people", identity.people.to_string())
        .flag("holds", identity.holds)
        .attr("blockable", identity.blockable.to_string());
    match &identity.asks {
        Some(asks) => node.child(Node::new("alertdialog", asks.clone())),
        None => node,
    }
}

/// What holds back the sends of a panel's room.
fn unsent_node(unsent: &UnsentSnapshot) -> Node {
    Node::new("status", String::new())
        .attr("not_sent", unsent.what.clone())
        .attr("failure", unsent.failure.clone())
        .flag("retried", unsent.retried)
}
