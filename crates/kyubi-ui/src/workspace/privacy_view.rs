// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How the privacy dashboard is drawn (`privacy.rs`, D590;
//! [ui-and-keyboard.md, The privacy dashboard](../../../../docs/ui-and-keyboard.md#the-privacy-dashboard)),
//! and its button in the window bar.
//!
//! Addresses and device names are drawn and in no label (D591): what a
//! screen reader hears of a finding is made with [`Reader::Tree`].

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, Div, FontWeight, Hsla, InteractiveElement as _, IntoElement,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, div,
    transparent_black,
};
use kyubi_core::layout::PanelId;
use kyubi_core::privacy_audit::{Finding, Section, Severity, section};
use kyubi_matrix::account::actor::AccountState;

use super::badges::Badged as _;
use super::identity::Element;
use super::key_tip::Words;
use super::privacy::actions::{
    Check, CheckAll, Dismiss, Fix, OpenDashboard, Select, SetFilter, SeverityArg, ShowAccount,
    ToggleAddresses, ToggleDismissed, WayArg,
};
use super::privacy::{Asking, FILTERS, Line, Row, route_name};
use super::privacy_words::{counted, severity_name};
use super::{PanelKind, Workspace, labels};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::assets::{Icon, MONO, icon};
use crate::scroll::scrolled;
use crate::theme::{RADIUS_CONTROL, scaled};
use crate::views::ViewKind;

/// The widest the dashboard's lines are drawn, in design pixels.
const WIDTH: f32 = 880.;
/// What stands for an address that is hidden: the same for every address,
/// so that its length says nothing.
const HIDDEN: &str = "••••••••••";

/// The sections, in order, and their headings.
const SECTIONS: [(Section, &str); 4] = [
    (Section::Between, "Between your accounts"),
    (Section::Devices, "Devices"),
    (Section::Profile, "Profile and chats"),
    (
        Section::Settings,
        "Settings less safe than Kyubi's defaults",
    ),
];

impl Workspace {
    /// The dashboard panel.
    pub(super) fn render_privacy(&self, panel: PanelId) -> AnyElement {
        let p = panel.raw();
        let privacy = &self.privacy;
        let selected = privacy.selected();
        let mut lines: Vec<AnyElement> = Vec::new();
        let mut at = None;
        lines.push(self.privacy_heading(p, "accounts", "What homeservers see"));
        for index in privacy.accounts() {
            if selected == Some(Line::Account(index)) {
                at = Some(lines.len());
            }
            lines.extend(self.render_privacy_account(p, index));
        }
        let mut empty = true;
        for (of, title) in SECTIONS {
            let mut rows = privacy
                .shown()
                .filter(|row| section(&row.finding) == of)
                .peekable();
            if rows.peek().is_none() {
                continue;
            }
            empty = false;
            lines.push(self.privacy_heading(p, section_name(of), title));
            for row in rows {
                if selected == Some(Line::Finding(row.number)) {
                    at = Some(lines.len());
                }
                lines.push(self.render_finding(p, row));
            }
        }
        if empty {
            lines.push(self.render_privacy_empty(p));
        }
        lines.push(self.render_privacy_foot(p));
        let list = div()
            .id(SharedString::from(format!("privacy-{p}-lines")))
            .role(Role::ListBox)
            .aria_label("What your accounts give away")
            .flex()
            .flex_col()
            .px(scaled(16.))
            .pb(scaled(16.))
            .children(lines);
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.render_privacy_head(p))
            .child(
                scrolled(
                    format!("privacy-{p}-scroll"),
                    div().flex_grow(1.).min_h_0(),
                    list,
                )
                .track(&privacy.scroll)
                .follow(at),
            )
            .into_any_element()
    }

    /// The filters, "Show addresses" and "Check all".
    fn render_privacy_head(&self, p: u64) -> Div {
        let t = &self.tokens;
        let privacy = &self.privacy;
        let base = format!("kyubi.panel.privacy_dashboard.{p}");
        let severities = FILTERS.map(|(severity, arg)| {
            let name = severity.map_or("All", severity_name);
            let count = privacy.count(severity);
            self.privacy_choice(
                p,
                format!("{base}.filter.{}", name.to_lowercase()),
                format!("{name}, {}", counted(count, "finding", "findings")),
                privacy.severity == severity,
                Box::new(SetFilter { severity: arg }),
            )
            .role(Role::Tab)
            .child(name)
            .child(
                div()
                    .font_family(MONO)
                    .text_size(scaled(11.))
                    .text_color(t.text_muted)
                    .child(count.to_string()),
            )
        });
        let addresses = if privacy.shows_addresses {
            "Hide addresses"
        } else {
            "Show addresses"
        };
        let live = self.live_accounts();
        let accounts = (live.len() > 1).then(|| {
            let all = self
                .privacy_choice(
                    p,
                    format!("{base}.account.all"),
                    "All accounts".to_owned(),
                    privacy.account.is_none(),
                    Box::new(ShowAccount { account: None }),
                )
                .role(Role::Tab)
                .child("All accounts");
            let each = live.iter().map(|index| {
                self.privacy_choice(
                    p,
                    format!("{base}.account.{}", index + 1),
                    self.account_name(*index, Reader::Tree),
                    privacy.account == Some(*index),
                    Box::new(ShowAccount {
                        account: Some(index + 1),
                    }),
                )
                .role(Role::Tab)
                .child(self.account_avatar(*index, 14., Element::TabAccountAvatar))
                .child(crate::emoji::text(self.account_name(*index, Reader::Eye)))
            });
            div()
                .id(SharedString::from(format!("privacy-{p}-accounts")))
                .role(Role::TabList)
                .aria_label("Whose findings are listed")
                .flex()
                .flex_row()
                .flex_wrap()
                .gap(scaled(2.))
                .child(all)
                .children(each)
        });
        div()
            .flex_none()
            .px(scaled(9.))
            .py(scaled(6.))
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .border_b_1()
            .border_color(t.divider)
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(8.))
                    .child(
                        div()
                            .id(SharedString::from(format!("privacy-{p}-filters")))
                            .role(Role::TabList)
                            .aria_label("How serious the listed findings are")
                            .flex_1()
                            .flex()
                            .flex_row()
                            .gap(scaled(2.))
                            .children(severities),
                    )
                    .child(self.text_button(
                        p,
                        format!("{base}.addresses"),
                        addresses,
                        false,
                        Box::new(ToggleAddresses),
                    ))
                    .children((live.len() > 1).then(|| {
                        self.text_button(
                            p,
                            format!("{base}.check_all"),
                            if privacy.taking_turns {
                                "Checking all…"
                            } else {
                                "Check all"
                            },
                            false,
                            Box::new(CheckAll),
                        )
                    })),
            )
            .children(accounts)
    }

    /// One of the head's filters, drawn as chosen where it is `on`. The
    /// caller gives it its role and what it draws.
    fn privacy_choice(
        &self,
        p: u64,
        id: String,
        label: String,
        on: bool,
        action: Box<dyn Action>,
    ) -> gpui::Stateful<Div> {
        let t = &self.tokens;
        div()
            .id(SharedString::from(id.clone()))
            .aria_label(label)
            .aria_selected(on)
            .selectable(id, Some(p), action)
            .cursor_pointer()
            .flex_none()
            .h(scaled(22.))
            .px(scaled(8.))
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(5.))
            .rounded(RADIUS_CONTROL)
            .text_size(scaled(12.))
            .text_color(if on { t.text } else { t.text_muted })
            .when(on, |d| d.bg(t.selection).font_weight(FontWeight::SEMIBOLD))
            .when(!on, |d| d.hover(|d| d.bg(t.hover)))
    }

    /// The heading over a section.
    fn privacy_heading(&self, p: u64, name: &str, title: &'static str) -> AnyElement {
        div()
            .id(SharedString::from(format!("privacy-{p}-heading-{name}")))
            .role(Role::Heading)
            .aria_label(title)
            .accessibility_id(format!("kyubi.panel.privacy_dashboard.{p}.heading.{name}"))
            .flex_none()
            .pt(scaled(16.))
            .pb(scaled(6.))
            .text_size(scaled(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(self.tokens.text)
            .child(title)
            .into_any_element()
    }

    /// The frame of a line: its ground, and its edge, which is `plain` until
    /// the keys are on it.
    fn privacy_line(&self, line: Line, plain: Hsla) -> Div {
        let t = &self.tokens;
        let selected = self.privacy.selected() == Some(line);
        let focused = self.panel_kind(self.layout.focused_panel())
            == PanelKind::View(ViewKind::PrivacyDashboard);
        div()
            .flex_none()
            .w_full()
            .max_w(scaled(WIDTH))
            .flex()
            .flex_row()
            .rounded(RADIUS_CONTROL)
            .border_1()
            .border_color(if selected && focused {
                t.focus_ring
            } else {
                plain
            })
            .when(selected, |d| d.bg(t.hover))
    }

    /// The part of a line that a press selects.
    fn privacy_option(&self, p: u64, line: Line, label: String) -> gpui::Stateful<Div> {
        let (select, id) = match line {
            Line::Account(index) => (
                Select {
                    account: Some(index + 1),
                    finding: None,
                },
                format!("row.{}", index + 1),
            ),
            Line::Finding(number) => (
                Select {
                    account: None,
                    finding: Some(number),
                },
                format!("finding.{number}"),
            ),
        };
        let id = format!("kyubi.panel.privacy_dashboard.{p}.{id}");
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::ListBoxOption)
            .aria_label(label)
            .selectable(id, Some(p), Box::new(select))
            .keys_on(self.privacy.selected() == Some(line))
            .cursor_pointer()
            .flex_1()
            .min_w(scaled(260.))
    }

    /// An account's line: how it connects, what address its homeserver saw,
    /// and the button that asks for it.
    fn render_privacy_account(&self, p: u64, index: usize) -> Option<AnyElement> {
        let t = &self.tokens;
        let model = self.accounts.get(index)?;
        let known = self.privacy.known(index);
        let route = route_name(model.policy);
        let line = Line::Account(index);
        let (said, drawn, mono) = match known.and_then(super::privacy::Known::this_device) {
            None => ("Not checked yet", "Not checked yet".to_owned(), false),
            Some((_, device)) => match device.and_then(|device| device.address.as_deref()) {
                None => ("No address given", "No address given".to_owned(), false),
                Some(address) if self.privacy.shows_addresses => {
                    ("Address shown", address.to_owned(), true)
                }
                Some(_) => ("Address hidden", HIDDEN.to_owned(), true),
            },
        };
        let checked =
            known
                .and_then(super::privacy::Known::this_device)
                .and_then(|(at, device)| {
                    let checked = format!("Checked {}", labels::lately(at)?);
                    let seen = device.and_then(|device| labels::lately(device.seen?));
                    Some(match seen {
                        Some(seen) => format!("{checked}, last seen {seen}"),
                        None => checked,
                    })
                });
        let mut label = vec![
            self.account_name(index, Reader::Tree),
            route.to_owned(),
            said.to_owned(),
        ];
        label.extend(checked.clone());
        let muted = |text: String| {
            div()
                .flex_none()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(text)
        };
        let option = self
            .privacy_option(p, line, label.join(", "))
            .px(scaled(8.))
            .py(scaled(6.))
            .flex()
            .flex_row()
            .flex_wrap()
            .items_center()
            .gap_x(scaled(12.))
            .gap_y(scaled(2.))
            .child(
                div()
                    .w(scaled(200.))
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(7.))
                    .child(self.account_avatar(index, 18., Element::TabAccountAvatar))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(scaled(13.))
                            .child(crate::emoji::text(self.account_name(index, Reader::Eye))),
                    ),
            )
            .child(muted(route.to_owned()).w(scaled(90.)))
            .child(
                div()
                    .min_w(scaled(130.))
                    .text_size(scaled(12.))
                    .text_color(if mono { t.text } else { t.text_muted })
                    .when(mono, |d| d.font_family(MONO))
                    .child(drawn),
            )
            .children(checked.map(muted));
        let asking = known.map_or(Asking::No, |known| known.asking);
        let button = match asking {
            Asking::Waits => muted("Waiting…".to_owned()).into_any_element(),
            Asking::Asks => muted("Checking…".to_owned()).into_any_element(),
            Asking::No if model.state != AccountState::Syncing => {
                muted("Not connected".to_owned()).into_any_element()
            }
            Asking::No => self.text_button_for(
                p,
                format!("kyubi.panel.privacy_dashboard.{p}.check.{}", index + 1),
                "Check",
                false,
                vec![
                    Box::new(Select {
                        account: Some(index + 1),
                        finding: None,
                    }),
                    Box::new(Check::default()),
                ],
            ),
        };
        Some(
            self.privacy_line(line, transparent_black())
                .items_center()
                .pr(scaled(8.))
                .child(option)
                .child(button)
                .into_any_element(),
        )
    }

    /// The colour of a severity.
    fn severity_ink(&self, severity: Severity) -> Hsla {
        match severity {
            Severity::High => self.tokens.danger,
            Severity::Medium => self.tokens.warning,
            Severity::Info => self.tokens.link,
        }
    }

    /// A finding: how serious it is, what it is, who can see it, and its
    /// buttons.
    fn render_finding(&self, p: u64, row: &Row) -> AnyElement {
        let t = &self.tokens;
        let line = Line::Finding(row.number);
        let ink = self.severity_ink(row.severity);
        let severity = severity_name(row.severity);
        let heard = self.privacy_said(row, Reader::Tree);
        let said = self.privacy_said(row, Reader::Eye);
        let mut label = format!("{severity}: {}. {}", heard.title, heard.body);
        let seen_by = said.seen_by.map(|who| format!("Visible to {who}"));
        if let Some(seen_by) = &seen_by {
            label.push(' ');
            label.push_str(seen_by);
            label.push('.');
        }
        if row.dismissed {
            label.push_str(" Dismissed.");
        }
        // What the finding only counts, while the user has it shown.
        let bound = match &row.finding {
            Finding::Bound { .. } if self.privacy.shows_addresses => row
                .accounts
                .first()
                .and_then(|index| self.privacy.known(*index)?.bound.as_ref())
                .map(|bound| bound.iter().map(|b| b.address.clone()).collect::<Vec<_>>()),
            _ => None,
        };
        let muted = |text: String| {
            div()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child(text)
        };
        let option = self
            .privacy_option(p, line, label)
            .px(scaled(10.))
            .py(scaled(8.))
            .flex()
            .flex_col()
            .gap(scaled(3.))
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .gap(scaled(7.))
                    .child(
                        div()
                            .flex_none()
                            .px(scaled(5.))
                            .rounded(scaled(4.))
                            .border_1()
                            .border_color(ink)
                            .text_color(t.text)
                            .text_size(scaled(10.5))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(severity),
                    )
                    .child(
                        div()
                            .min_w_0()
                            .text_size(scaled(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::emoji::text(said.title)),
                    )
                    .children(row.dismissed.then(|| self.word_pill("Dismissed"))),
            )
            .child(
                div()
                    .text_size(scaled(12.5))
                    .line_height(scaled(18.))
                    .child(crate::emoji::text(said.body)),
            )
            .children(bound.into_iter().flatten().map(|address| {
                div()
                    .font_family(MONO)
                    .text_size(scaled(12.))
                    .child(address)
            }))
            .children(seen_by.map(muted));
        let select = || -> Box<dyn Action> {
            Box::new(Select {
                account: None,
                finding: Some(row.number),
            })
        };
        let base = format!("kyubi.panel.privacy_dashboard.{p}.finding.{}", row.number);
        let ways = self.privacy_ways(row);
        let buttons = ways.into_iter().enumerate().map(|(at, (way, said))| {
            // The first is what `enter` does, and says so in its tooltip.
            let fix = Fix {
                finding: None,
                way: (at > 0).then_some(way),
            };
            self.text_button_for(
                p,
                format!("{base}.{}", way_name(way)),
                said,
                false,
                vec![select(), Box::new(fix)],
            )
        });
        let dismiss = row.can_dismiss().then(|| {
            self.text_button_for(
                p,
                format!("{base}.dismiss"),
                if row.dismissed {
                    "Bring back"
                } else {
                    "Dismiss"
                },
                false,
                vec![select(), Box::new(Dismiss::default())],
            )
        });
        self.privacy_line(line, t.divider)
            .mb(scaled(6.))
            .bg(t.surface_raised)
            .child(
                div()
                    .flex_none()
                    .w(scaled(3.))
                    .my(scaled(6.))
                    .ml(scaled(5.))
                    .rounded_full()
                    .bg(ink),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .items_center()
                    .child(option)
                    .child(
                        div()
                            .flex_none()
                            .max_w_full()
                            .px(scaled(10.))
                            .py(scaled(8.))
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .gap(scaled(6.))
                            .children(buttons)
                            .children(dismiss),
                    ),
            )
            .into_any_element()
    }

    /// What stands where nothing is listed. It never says that all is well:
    /// kyubi knows only what it looks at.
    fn render_privacy_empty(&self, p: u64) -> AnyElement {
        let privacy = &self.privacy;
        let filtered = privacy.severity.is_some() || privacy.account.is_some();
        let unchecked = privacy.accounts().any(|index| {
            let known = privacy.known(index);
            known.is_none_or(|known| known.this_device().is_none())
        });
        let said = if self.live_accounts().is_empty() {
            "No accounts in this profile"
        } else if filtered {
            "No findings match the filter"
        } else if unchecked {
            "Nothing found so far. Check an account to compare what its homeserver has."
        } else {
            "Nothing found in what Kyubi compares"
        };
        div()
            .id(SharedString::from(format!("privacy-{p}-empty")))
            .role(Role::Status)
            .aria_label(said)
            .flex_none()
            .pt(scaled(20.))
            .text_size(scaled(13.))
            .text_color(self.tokens.text_muted)
            .child(said)
            .into_any_element()
    }

    /// What the list was not made from, and the way to the dismissed.
    fn render_privacy_foot(&self, p: u64) -> AnyElement {
        let t = &self.tokens;
        let privacy = &self.privacy;
        let unread = (privacy.report.unread > 0).then(|| {
            let accounts = counted(
                privacy.report.unread,
                "account of another profile has",
                "accounts of other profiles have",
            );
            format!(
                "{accounts} not run since Kyubi started. What they have in common with this \
                 profile is not known yet."
            )
        });
        let told = "Kyubi asks a homeserver only when you press Check, and asks nobody else. The \
                    address and the time are the homeserver's word: it may give an old one, or \
                    its own proxy's."
            .to_owned();
        let unnamed = (privacy.report.unnamed > 0).then(|| {
            let names = counted(
                privacy.report.unnamed,
                "display name is",
                "display names are",
            );
            format!("{names} not known yet and not compared. Check asks for the name too.")
        });
        let unreadable = privacy.report.unreadable.then(|| {
            "The list of accounts could not be read: what accounts have in common is not known."
                .to_owned()
        });
        let unset = (privacy.unread_settings() > 0).then(|| {
            let accounts = counted(privacy.unread_settings(), "account", "accounts");
            format!("The settings of {accounts} could not be read.")
        });
        let notes = [Some(told), unread, unnamed, unreadable, unset];
        let notes = notes.into_iter().flatten().enumerate();
        let dismissals = privacy.dismissals();
        div()
            .flex_none()
            .max_w(scaled(WIDTH))
            .pt(scaled(14.))
            .flex()
            .flex_col()
            .items_start()
            .gap(scaled(6.))
            .children(notes.map(|(at, note)| {
                div()
                    .id(SharedString::from(format!("privacy-{p}-note-{at}")))
                    .role(Role::Paragraph)
                    .aria_label(note.clone())
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(note)
            }))
            .children((dismissals > 0 || privacy.shows_dismissed).then(|| {
                self.text_button(
                    p,
                    format!("kyubi.panel.privacy_dashboard.{p}.dismissed"),
                    if privacy.shows_dismissed {
                        "Hide the dismissed"
                    } else {
                        "Show the dismissed"
                    },
                    false,
                    Box::new(ToggleDismissed),
                )
            }))
            .into_any_element()
    }

    /// The window bar's button (D599). While a High finding is open it
    /// counts those, and a click opens the dashboard at them. In either form
    /// it is as high as the bar (D812).
    pub(super) fn render_privacy_button(&self) -> gpui::Stateful<Div> {
        let high = self.privacy.report.high;
        let id = "kyubi.bar.privacy".to_owned();
        let action = Box::new(OpenDashboard);
        if high == 0 {
            let label = "Privacy dashboard";
            return self.bar_button(id, Icon::Shield, label, false, action);
        }
        let t = &self.tokens;
        let serious = counted(high, "serious finding", "serious findings");
        div()
            .id("kyubi.bar.privacy")
            .group("kyubi.bar.privacy")
            .role(Role::Button)
            .aria_label(format!("Privacy dashboard, {serious}"))
            .debug_selector(|| id.clone())
            .pressable(id, |_, window, cx| {
                window.dispatch_action(Box::new(OpenDashboard), cx);
                window.dispatch_action(Box::new(ShowAccount { account: None }), cx);
                let severity = SeverityArg::High;
                window.dispatch_action(Box::new(SetFilter { severity }), cx);
            })
            .key_tipped(self.badge_tip(
                Words::say(format!("Privacy dashboard, {serious}")),
                None,
                action,
            ))
            .cursor_pointer()
            .flex()
            .flex_none()
            .items_center()
            .h_full()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(scaled(3.))
                    .h(scaled(26.))
                    .px(scaled(5.))
                    .rounded(RADIUS_CONTROL)
                    .text_size(scaled(12.))
                    .text_color(t.text)
                    .group_hover("kyubi.bar.privacy", |d| d.bg(t.hover))
                    .child(icon(Icon::ShieldWarning, 15.).text_color(t.warning))
                    .child(high.to_string()),
            )
    }
}

/// What a section is called in accessibility IDs.
const fn section_name(section: Section) -> &'static str {
    match section {
        Section::Between => "between",
        Section::Devices => "devices",
        Section::Profile => "profile",
        Section::Settings => "settings",
    }
}

/// What a way is called in accessibility IDs.
const fn way_name(way: WayArg) -> &'static str {
    match way {
        WayArg::Restore => "restore",
        WayArg::Rooms => "rooms",
        WayArg::Setting => "setting",
        WayArg::TimeZone => "time_zone",
        WayArg::Account => "account",
        WayArg::DirectChats => "direct_chats",
        WayArg::Pause => "pause",
    }
}
