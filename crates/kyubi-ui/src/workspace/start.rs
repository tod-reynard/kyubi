// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The start panel ([ui-and-keyboard.md](../../../../docs/ui-and-keyboard.md#empty-loading-and-error-states)):
//! what the centre shows while nothing is open. Its next steps are buttons
//! that say what they do in plain words, each with the key of the same
//! action beside it (D200, D205).

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, FontWeight, InteractiveElement as _, IntoElement as _, ParentElement as _,
    Role, SharedString, StatefulInteractiveElement as _, Styled as _, div,
};

use super::{Workspace, add_account, create_join};
use crate::a11y::{self, Pressable as _};
use crate::actions;
use crate::assets::{Icon, icon};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, shape::Depth as _, spaced};

/// One thing to do next.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum StartStep {
    /// The account manager's form for an account.
    AddAccount,
    /// The quick switcher (D370).
    FindRoom,
    /// The dialog that creates or joins a room.
    CreateOrJoin,
    /// The settings.
    Settings,
    /// The account manager.
    Accounts,
    /// The command palette.
    Commands,
}

/// What a window with an account offers.
const STEPS: [StartStep; 5] = [
    StartStep::FindRoom,
    StartStep::CreateOrJoin,
    StartStep::Settings,
    StartStep::Accounts,
    StartStep::Commands,
];

/// What a window without one offers: nothing that needs an account.
const FIRST_STEPS: [StartStep; 4] = [
    StartStep::AddAccount,
    StartStep::Settings,
    StartStep::Accounts,
    StartStep::Commands,
];

impl StartStep {
    /// Every step.
    pub(super) const ALL: [StartStep; 6] = [
        StartStep::AddAccount,
        StartStep::FindRoom,
        StartStep::CreateOrJoin,
        StartStep::Settings,
        StartStep::Accounts,
        StartStep::Commands,
    ];

    /// Its name in accessibility IDs.
    pub(super) fn name(self) -> &'static str {
        match self {
            StartStep::AddAccount => "add_account",
            StartStep::FindRoom => "find_room",
            StartStep::CreateOrJoin => "create_join",
            StartStep::Settings => "settings",
            StartStep::Accounts => "accounts",
            StartStep::Commands => "commands",
        }
    }

    /// What its button says.
    pub(super) fn label(self) -> &'static str {
        match self {
            StartStep::AddAccount => "Add an account",
            StartStep::FindRoom => "Find a room",
            StartStep::CreateOrJoin => "Create or join a room",
            StartStep::Settings => "Open settings",
            StartStep::Accounts => "Open accounts",
            StartStep::Commands => "Show all commands",
        }
    }

    fn icon(self) -> Icon {
        match self {
            StartStep::AddAccount | StartStep::CreateOrJoin => Icon::Plus,
            StartStep::FindRoom => Icon::Search,
            StartStep::Settings => Icon::Settings,
            StartStep::Accounts => Icon::Members,
            StartStep::Commands => Icon::ChevronRight,
        }
    }

    /// The named action its button dispatches (D25).
    pub(super) fn action(self) -> Box<dyn Action> {
        match self {
            StartStep::AddAccount => Box::new(add_account::actions::Add),
            StartStep::FindRoom => Box::new(actions::switcher::Open),
            StartStep::CreateOrJoin => Box::new(create_join::actions::OpenCreateJoin),
            StartStep::Settings => Box::new(actions::OpenSettings),
            StartStep::Accounts => Box::new(actions::OpenAccountManager),
            StartStep::Commands => Box::new(actions::palette::Open),
        }
    }
}

impl Workspace {
    /// Whether the window has no account and none is being listed or signed
    /// in.
    pub(super) fn no_account(&self) -> bool {
        self.live_accounts().is_empty() && self.pending_logins == 0
    }

    /// What the start panel offers now, in the order it draws it.
    pub(super) fn start_steps(&self) -> &'static [StartStep] {
        if self.no_account() {
            &FIRST_STEPS
        } else {
            &STEPS
        }
    }

    /// The start panel's heading and the sentence under it: a welcome and the
    /// first step where there is no account, and else that no room is open,
    /// the one line of `lines`, and how to open one.
    pub(super) fn start_words(
        &self,
        lines: &[&'static str],
    ) -> (Option<&'static str>, &'static str) {
        if self.no_account() {
            return (Some("Welcome to Kyubi"), "Add a Matrix account to start.");
        }
        (
            lines.first().copied(),
            "Click a room in the list to open it.",
        )
    }

    /// What the start panel shows: the mark, its words
    /// ([`Self::start_words`]), and the buttons that go where they say. The
    /// one that adds the first account has the accent. It scrolls where the panel is too low for it, as in a small
    /// window at a large zoom.
    pub(super) fn render_start(&self, p: u64, lines: &[&'static str]) -> AnyElement {
        let t = &self.tokens;
        let (heading, hint) = self.start_words(lines);
        let content = div()
            .w_full()
            .min_h_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(scaled(18.))
            .child(
                div()
                    .flex_none()
                    .debug_selector(|| "start-mark".to_owned())
                    .child(icon(Icon::Kamon, 72.).text_color(t.divider)),
            )
            .children(heading.map(|line| {
                div()
                    .id(SharedString::from(format!("empty-{p}-0")))
                    .role(Role::Heading)
                    .aria_label(line)
                    .text_size(scaled(17.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(line)
            }))
            .child(
                div()
                    .id(SharedString::from(format!("empty-{p}-1")))
                    .role(Role::Paragraph)
                    .aria_label(hint)
                    .text_size(scaled(12.5))
                    .text_color(t.text_muted)
                    .child(hint),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(scaled(6.))
                    .w(scaled(300.))
                    .max_w_full()
                    .children(
                        self.start_steps()
                            .iter()
                            .map(|step| self.start_button(p, *step)),
                    ),
            );
        div()
            .id(SharedString::from(format!("start-{p}")))
            .size_full()
            .overflow_y_scroll()
            .child(content)
            .into_any_element()
    }

    /// The button of `step` on start panel `p`. It is invocable in
    /// AccessKit's sense (clickable, with no selected, toggled or expanded
    /// state), so UIA gives it `InvokePattern`; it registers no
    /// accessibility Click handler of its own, so Invoke takes GPUI's
    /// fallback, a mouse click synthesized at the node's centre, which
    /// reaches `on_click` (Q88).
    fn start_button(&self, p: u64, step: StartStep) -> AnyElement {
        let t = &self.tokens;
        let keys = self.frame_keys.start_step(p, step.name());
        let id = format!("kyubi.panel.start.{p}.{}", step.name());
        let first = step == StartStep::AddAccount;
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::Button)
            .aria_label(step.label())
            .when_some(
                keys.clone(),
                gpui::StatefulInteractiveElement::aria_keyshortcuts,
            )
            .debug_selector(|| id.clone())
            .pressable(id, a11y::click_handler(None, step.action()))
            .cursor_pointer()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(9.))
            .px(scaled(12.))
            .py(spaced(7.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .stands_out(false)
            .border_color(if first { t.accent } else { t.divider })
            .when(first, |d| d.font_weight(FontWeight::SEMIBOLD))
            .bg(t.surface_raised)
            .hover(|d| {
                d.border_color(if first { t.accent } else { t.border })
                    .bg(t.hover)
            })
            .child(icon(step.icon(), 14.).text_color(t.text_muted))
            .child(div().flex_1().min_w_0().truncate().child(step.label()))
            .children(keys.map(|keys| self.key_cap(&keys)))
            .into_any_element()
    }
}
