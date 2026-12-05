// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window's notifier
//! ([D62](../../../../docs/architecture.md#decision-records);
//! [verification.md §10](../../../../docs/verification.md#10-notification-decision)).
//!
//! A window holds one profile's accounts, and their actors report the facts
//! of each event their push rules flag (`AccountEvent::Notification`). For
//! each, the notifier converts the facts into `kyubi_core::notify`'s
//! `EventFacts`, with the account as the layout interns it, and asks
//! `decide_notification` with the settings the actor resolved for the
//! event's (account, room) and the records of the notifications shown so
//! far. It posts a `Show`, replaces the earlier notification of the event
//! on a `Merge` (one tag an event), keeps the returned record, and posts
//! nothing otherwise. It builds nothing of the text itself: the sender,
//! the text and each named account's label are shown as returned.
//!
//! Activating a notification dispatches `notifications::Open` to this
//! window (`crate::notify`), which opens the room the notification names
//! through its account; `space o n` opens the latest the same way.
//!
//! Records are kept for the window's life: GPUI reports no dismissal or
//! expiry, so none is dropped (TODO.md, desktop notifications).
//!
//! What it posts goes out through `crate::notify::post`, which an
//! automation session withholds from the operating system and counts.

use std::collections::HashMap;

use gpui::{App, Context, SharedString, SystemNotification, Window};
use kyubi_core::layout::{AcctRef, OpenKind};
use kyubi_core::notify::{EventFacts, NotifyAnswer, Shown, decide_notification};
use kyubi_matrix::account::notify::NotifyFacts;
use kyubi_matrix::account::rows::RoomKey;

use super::Workspace;
use crate::notify;
use crate::settings::SettingsGlobal;

/// What the window's notifier keeps.
#[derive(Default)]
pub(super) struct Notifier {
    /// The records of the notifications shown, which the core reads as
    /// `already`.
    shown: Vec<Shown>,
    /// Each posted notification's context, by its number: the account, by
    /// its index, and the room.
    opens: HashMap<u64, (usize, RoomKey)>,
    /// The latest posted notification's number.
    latest: Option<u64>,
}

/// The account index of a layout account.
fn index_of(account: AcctRef) -> Option<usize> {
    usize::try_from(account.raw()).ok()?.checked_sub(1)
}

impl Notifier {
    /// Asks the core about an event account `account`'s push rules flagged
    /// and posts what it answers, under a tag that names `window` and the
    /// event's number; `label` gives an account's label by its index.
    /// Returns the tag and the number of what it posted.
    pub(super) fn post(
        &mut self,
        window: u64,
        account: usize,
        facts: &NotifyFacts,
        label: &dyn Fn(usize) -> Option<String>,
        cx: &mut App,
    ) -> Option<(SharedString, u64)> {
        let raw = u32::try_from(account.checked_add(1)?).ok()?;
        let event = EventFacts {
            account: AcctRef::new(raw),
            room: facts.room.0,
            event: facts.event,
            sender: facts.sender,
            encrypted: facts.encrypted,
            push_notify: facts.push_notify,
            push_highlight: facts.push_highlight,
            thread: facts.thread,
            sender_name: &facts.sender_name,
            body: &facts.body,
        };
        let notification =
            match decide_notification(&event, facts.settings, &facts.own, &self.shown) {
                NotifyAnswer::Silent(_) => return None,
                NotifyAnswer::Show(n) | NotifyAnswer::Merge(n) => n,
            };
        let opens = index_of(notification.opens.account)?;
        let labels: Vec<String> = notification
            .accounts
            .iter()
            .filter(|named| named.label)
            .filter_map(|named| label(index_of(named.account)?))
            .collect();
        let body = match notification.sender {
            Some(sender) => format!("{sender}: {}", notification.text),
            None => notification.text.to_owned(),
        };
        self.shown.push(notification.record);
        self.opens
            .insert(facts.event, (opens, RoomKey(notification.opens.room)));
        self.latest = Some(facts.event);
        let tag = notify::tag(window, facts.event);
        notify::post(
            SystemNotification {
                tag: tag.clone(),
                title: labels.join(", ").into(),
                body: body.into(),
                actions: Vec::new(),
            },
            cx,
        );
        Some((tag, facts.event))
    }

    /// The context notification `id` opens, or the latest's.
    fn opens(&self, id: Option<u64>) -> Option<(usize, RoomKey)> {
        id.or(self.latest)
            .and_then(|id| self.opens.get(&id).copied())
    }
}

impl Workspace {
    /// Asks the core about an event account `account`'s push rules flagged,
    /// and posts what it answers.
    pub(super) fn notified(
        &mut self,
        account: usize,
        facts: &NotifyFacts,
        cx: &mut Context<'_, Self>,
    ) {
        let accounts = &self.accounts;
        let label = |index: usize| accounts.get(index).map(|a| a.label.clone());
        if let Some((tag, id)) =
            self.notifier
                .post(self.window.as_u64(), account, facts, &label, cx)
        {
            notify::route(tag, self.window, id, cx);
        }
    }

    /// `notifications::Open`: opens the room notification `id` names, or
    /// the latest's, through the account it names first.
    pub(super) fn open_notified(
        &mut self,
        id: Option<u64>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((account, room)) = self.notifier.opens(id) else {
            self.status = Some("Refused: no notification to open".into());
            cx.notify();
            return;
        };
        self.open_room(account, room, OpenKind::Target, window, cx);
        self.data_revision += 1;
        cx.notify();
    }

    /// After a settings write: where `notifications.enabled` reads off for
    /// the profile of an account here, kyubi's toast history is cleared
    /// (D62).
    pub(super) fn notifications_settings_changed(&self, cx: &Context<'_, Self>) {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return;
        };
        let off = self.accounts.iter().any(|account| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: &account.profile,
                })
                .and_then(|stack| stack.group::<kyubi_settings::groups::Notifications>())
                .is_ok_and(|group| !group.enabled)
        });
        if off {
            notify::clear_history_if_delivered(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    //! The notifier against GPUI's recording platform: what the core
    //! answers is what is posted, and nothing else (NT-1 to NT-9).

    use gpui::TestAppContext;
    use kyubi_core::notify::{ContentLevel, NotifySettings, ThreadReply};
    use kyubi_core::thread_rules::{Subscription, ThreadNotify};
    use kyubi_matrix::account::notify::NotifyFacts;
    use kyubi_matrix::account::rows::RoomKey;

    use super::Notifier;

    const SENDER_NAME: &str = "a sender's name";
    const BODY: &str = "the message text";
    /// The users of the profile's local accounts.
    const OWN: [u64; 2] = [900, 901];

    fn settings(content: ContentLevel) -> NotifySettings {
        NotifySettings {
            enabled: true,
            content,
            images: false,
            show_account: true,
            from_own_accounts: false,
            muted: false,
            do_not_disturb: false,
        }
    }

    /// Event `event` from user 500 in room 10, which the push rules notify
    /// for.
    fn facts(event: u64, content: ContentLevel) -> NotifyFacts {
        NotifyFacts {
            room: RoomKey(10),
            event,
            sender: 500,
            encrypted: false,
            push_notify: true,
            push_highlight: false,
            thread: None,
            sender_name: SENDER_NAME.to_owned(),
            body: BODY.to_owned(),
            settings: settings(content),
            own: OWN.to_vec(),
        }
    }

    /// The labels of two accounts.
    fn label(index: usize) -> Option<String> {
        (index < 2).then(|| format!("Account {}", index + 1))
    }

    fn post(cx: &mut TestAppContext, notifier: &mut Notifier, account: usize, facts: &NotifyFacts) {
        cx.update(|cx| {
            let _posted = notifier.post(1, account, facts, &label, cx);
        });
    }

    /// The delivery of a session a person starts, as `notify::init` sets
    /// it, against GPUI's recording platform.
    fn identity(cx: &mut TestAppContext) {
        cx.update(|cx| {
            crate::notify::set_delivery(crate::notify::Delivery::System, cx);
            cx.set_app_identity(crate::notify::APP_ID, crate::notify::APP_NAME);
        });
    }

    /// An automation session's notifier decides and keeps its records, but
    /// posts nothing and sets no identity; the snapshot's counts say what
    /// was withheld. A process that never chose a delivery posts nothing
    /// either.
    #[gpui::test]
    fn an_automation_session_posts_nothing(cx: &mut TestAppContext) {
        let mut notifier = Notifier::default();
        post(cx, &mut notifier, 0, &facts(21, ContentLevel::Full));
        assert_eq!(cx.shown_system_notifications().len(), 0);
        cx.update(|cx| crate::notify::init(cx, crate::notify::Delivery::Withheld));
        post(cx, &mut notifier, 0, &facts(22, ContentLevel::Full));
        post(cx, &mut notifier, 1, &facts(22, ContentLevel::Full));
        assert_eq!(cx.shown_system_notifications().len(), 0);
        assert_eq!(cx.delivered_system_notifications().len(), 0);
        let counts = cx.update(|cx| crate::notify::counts(cx));
        assert_eq!(counts, (crate::notify::Delivery::Withheld, 0, 2));
        // The records are kept: the latest still opens its room.
        assert_eq!(notifier.opens(None), Some((0, RoomKey(10))));
        assert_eq!(notifier.opens(Some(21)), Some((0, RoomKey(10))));
    }

    /// A muted account, an own-account sender, a thread reply the room's
    /// `threads.notify` does not let through, and notifications turned off
    /// post nothing; an ordinary message posts once.
    #[gpui::test]
    fn nothing_is_posted_without_a_show(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        let mut muted = facts(1, ContentLevel::Full);
        muted.settings.muted = true;
        let mut own = facts(2, ContentLevel::Full);
        own.sender = OWN[1];
        let mut reply = facts(3, ContentLevel::Full);
        reply.thread = Some(ThreadReply {
            mode: ThreadNotify::Subscribed,
            subscription: Subscription::Unsubscribed,
        });
        let mut off = facts(4, ContentLevel::Full);
        off.settings.enabled = false;
        let mut quiet = facts(5, ContentLevel::Full);
        quiet.push_notify = false;
        for silent in [&muted, &own, &reply, &off, &quiet] {
            post(cx, &mut notifier, 0, silent);
        }
        assert_eq!(cx.shown_system_notifications().len(), 0);
        post(cx, &mut notifier, 0, &facts(6, ContentLevel::Generic));
        assert_eq!(cx.shown_system_notifications().len(), 1);
    }

    /// One event two accounts receive posts once, then replaces that
    /// notification with one that names both accounts, cut to what both
    /// contexts allow.
    #[gpui::test]
    fn an_event_two_accounts_receive_shows_once_and_names_both(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        post(cx, &mut notifier, 0, &facts(7, ContentLevel::Full));
        post(cx, &mut notifier, 1, &facts(7, ContentLevel::Sender));
        // The same account again adds nothing.
        post(cx, &mut notifier, 1, &facts(7, ContentLevel::Sender));
        let shown = cx.shown_system_notifications();
        assert_eq!(shown.len(), 2, "a show, then the merge");
        let delivered = cx.delivered_system_notifications();
        assert_eq!(delivered.len(), 1, "one notification for the event");
        let merged = &delivered[0];
        assert_eq!(merged.title.as_ref(), "Account 1, Account 2");
        assert_eq!(
            merged.body.as_ref(),
            format!("{SENDER_NAME}: New message"),
            "the merge shows no more than the sender level allows"
        );
        assert_eq!(notifier.opens(None), Some((0, RoomKey(10))));
    }

    /// An encrypted room's notification carries no message text at any
    /// level, and `generic` names no sender.
    #[gpui::test]
    fn an_encrypted_room_never_carries_the_text(cx: &mut TestAppContext) {
        identity(cx);
        let mut notifier = Notifier::default();
        for (event, level) in [
            (11, ContentLevel::Generic),
            (12, ContentLevel::Sender),
            (13, ContentLevel::Full),
        ] {
            let mut encrypted = facts(event, level);
            encrypted.encrypted = true;
            post(cx, &mut notifier, 0, &encrypted);
        }
        let bodies: Vec<String> = cx
            .shown_system_notifications()
            .iter()
            .map(|n| n.body.to_string())
            .collect();
        assert_eq!(
            bodies,
            [
                "New message".to_owned(),
                format!("{SENDER_NAME}: New message"),
                format!("{SENDER_NAME}: New message"),
            ]
        );
        assert!(bodies.iter().all(|b| !b.contains(BODY)));
        // Outside an encrypted room, `full` shows the text.
        post(cx, &mut notifier, 0, &facts(14, ContentLevel::Full));
        let last = cx.shown_system_notifications().pop().expect("posted");
        assert_eq!(last.body.as_ref(), format!("{SENDER_NAME}: {BODY}"));
    }
}
