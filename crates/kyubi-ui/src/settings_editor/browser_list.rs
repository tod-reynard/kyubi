// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The widget of `general.links.browsers` (D900): a line for each browser, in the
//! order a link offers them, with whether it is offered and whether links go
//! to a private window of it. Every press writes the setting, by the action
//! that `settings::Set` is for any other.

use std::path::Path;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, InteractiveElement as _, IntoElement as _, ParentElement as _, Role,
    SharedString, StatefulInteractiveElement as _, Styled as _, Toggled, div,
};
use kyubi_settings::groups::LinkBrowser;

use super::choices::press;
use super::{RowView, Set};
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::theme::{
    OUTLINE, RADIUS_CONTROL, Tokens, scaled, shape::Corner, shape::Depth as _, spaced,
};
use crate::workspace::{Arranged, browser_icon, link_actions};

/// How a browser that is not on this computer is called: as its entry is, or
/// where that is a path, which may name the user, by the program alone.
fn unfound(id: &str) -> String {
    let path = Path::new(id);
    let program = path.file_name().filter(|_| path.is_absolute());
    program
        .map_or(id.into(), |name| name.to_string_lossy())
        .into_owned()
}

/// The value of the setting that has the lines of `all` up to the last that
/// must be in it: those it had already, and the one at `touched`. What
/// follows is as it would be without an entry.
fn written(all: &[Arranged], touched: usize) -> Vec<LinkBrowser> {
    let last = all.iter().rposition(|one| one.listed).unwrap_or(0);
    let entries = all.iter().take(last.max(touched) + 1);
    entries.map(|one| one.entry.clone()).collect()
}

/// `all` with the line at `at` one place nearer to the start, or with `down`
/// to the end; none where it is there already.
fn moved(all: &[Arranged], at: usize, down: bool) -> Option<Vec<LinkBrowser>> {
    let to = if down { at + 1 } else { at.checked_sub(1)? };
    (to < all.len()).then(|| {
        let mut list = written(all, at.max(to));
        list.swap(at, to);
        list
    })
}

/// The lines of `all`, for the row of the setting in editor `p`.
pub(super) fn browser_list(all: &[Arranged], p: u64, row: &RowView, t: &Tokens) -> AnyElement {
    let locked = row.locked().is_some();
    let lines = (0..all.len()).map(|at| line(all, at, p, row, t));
    let list = div()
        .id(SharedString::from(format!("setting-value-{p}-{}", row.key)))
        .role(Role::List)
        .aria_label(row.title)
        .flex()
        .flex_col()
        .rounded(RADIUS_CONTROL)
        .border(OUTLINE)
        .border_color(t.divider)
        .children(lines)
        .when(all.is_empty(), |d| {
            d.child(
                div()
                    .px(scaled(10.))
                    .py(spaced(8.))
                    .text_color(t.text_muted)
                    .child("No browser was found. Links go to the system\u{2019}s browser."),
            )
        });
    let buttons = div()
        .flex()
        .flex_row()
        .flex_wrap()
        .gap(scaled(7.))
        .child(button(
            p,
            ("add", "Add a browser\u{2026}", Icon::Plus),
            Box::new(link_actions::AddBrowser::default()),
            t,
        ))
        .child(button(
            p,
            ("look", "Look for browsers again", Icon::Refresh),
            Box::new(link_actions::FindBrowsers),
            t,
        ));
    div()
        .flex()
        .flex_col()
        .gap(scaled(7.))
        .child(list)
        .when(!locked, |d| d.child(buttons))
        .into_any_element()
}

/// A button under the list.
fn button(
    p: u64,
    (name, label, sign): (&'static str, &'static str, Icon),
    action: Box<dyn Action>,
    t: &Tokens,
) -> AnyElement {
    let id = format!("kyubi.panel.settings.{p}.browsers.{name}");
    div()
        .id(SharedString::from(id.clone()))
        .role(Role::Button)
        .aria_label(label)
        .debug_selector(|| id.clone())
        .pressable(id, press(p, vec![action]))
        .cursor_pointer()
        .flex()
        .flex_row()
        .items_center()
        .gap(scaled(6.))
        .px(scaled(9.))
        .py(spaced(4.))
        .rounded(RADIUS_CONTROL)
        .border(OUTLINE)
        .border_color(t.border)
        .stands_out(false)
        .hover(|d| d.bg(t.hover))
        .text_size(scaled(12.5))
        .child(icon(sign, 12.).text_color(t.text_muted))
        .child(label)
        .into_any_element()
}

/// What the parts of one line share.
struct Line<'a> {
    /// The editor.
    p: u64,
    /// The start of the parts' IDs.
    base: String,
    /// Whether the setting cannot be changed.
    locked: bool,
    t: &'a Tokens,
}

impl Line<'_> {
    /// A small button with `sign`; its place is kept empty without an
    /// `action`.
    fn small(
        &self,
        part: &str,
        label: String,
        sign: Icon,
        action: Option<Box<dyn Action>>,
    ) -> AnyElement {
        let (p, t) = (self.p, self.t);
        let id = format!("{}.{part}", self.base);
        let action = action.filter(|_| !self.locked);
        let colour = if action.is_some() {
            t.text_muted
        } else {
            gpui::transparent_black()
        };
        div()
            .id(SharedString::from(id.clone()))
            .flex_none()
            .p(scaled(3.))
            .rounded(Corner::Small(3.))
            .child(icon(sign, 13.).text_color(colour))
            .when_some(action, |d, action| {
                d.role(Role::Button)
                    .aria_label(label)
                    .debug_selector(|| id.clone())
                    .pressable(id, press(p, vec![action]))
                    .cursor_pointer()
                    .hover(|d| d.bg(t.hover))
            })
            .into_any_element()
    }

    /// A box that is ticked or not, with `text` after it.
    fn tick(
        &self,
        part: &str,
        (label, text): (String, Option<&'static str>),
        on: bool,
        action: Box<dyn Action>,
    ) -> AnyElement {
        let (p, t) = (self.p, self.t);
        let id = format!("{}.{part}", self.base);
        div()
            .id(SharedString::from(id.clone()))
            .role(Role::CheckBox)
            .aria_label(label)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .debug_selector(|| id.clone())
            .pressable(id, press(p, vec![action]))
            .cursor_pointer()
            .flex_none()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(6.))
            .text_size(scaled(12.5))
            .child(
                div()
                    .flex_none()
                    .size(scaled(15.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(Corner::Small(4.))
                    .border(OUTLINE)
                    .map(|d| match (on, self.locked) {
                        (true, false) => d.border_color(t.link).bg(t.link),
                        (true, true) => d.border_color(t.text_disabled).bg(t.text_disabled),
                        (false, _) => d.border_color(t.border).bg(t.background),
                    })
                    .children(on.then(|| icon(Icon::Check, 11.).text_color(t.background))),
            )
            .children(text)
            .into_any_element()
    }
}

/// The line of the browser at `at`.
fn line(all: &[Arranged], at: usize, p: u64, row: &RowView, t: &Tokens) -> AnyElement {
    let Some(one) = all.get(at) else {
        return div().into_any_element();
    };
    let known = one.known.as_deref();
    let name = known.map_or_else(|| unfound(&one.entry.browser), |known| known.name.clone());
    let parts = Line {
        p,
        base: format!("kyubi.panel.settings.{p}.browser.{at}"),
        locked: row.locked().is_some(),
        t,
    };
    let set = |list: Vec<LinkBrowser>| -> Box<dyn Action> {
        Box::new(Set {
            key: row.key.to_owned(),
            value: serde_json::to_string(&list).unwrap_or_default(),
        })
    };
    let changed = |change: &dyn Fn(&mut LinkBrowser)| {
        let mut list = written(all, at);
        if let Some(entry) = list.get_mut(at) {
            change(entry);
        }
        set(list)
    };
    let note = match known {
        None => Some("Not on this computer"),
        Some(known) if known.system => Some("The system\u{2019}s browser"),
        Some(_) => None,
    };
    let private = known.and_then(|known| {
        if known.always_private {
            let says = div()
                .flex_none()
                .text_size(scaled(12.))
                .text_color(t.text_muted)
                .child("Always private");
            return Some(says.into_any_element());
        }
        let on = one.entry.private;
        known.takes_private.then(|| {
            parts.tick(
                "private",
                (
                    format!("Open links in a private window of {name}"),
                    Some("Private window"),
                ),
                on,
                changed(&|entry| entry.private = !on),
            )
        })
    });
    // An entry with a path is there because the user added it.
    let own = Path::new(&one.entry.browser).is_absolute();
    let remove = (one.listed && (known.is_none() || own)).then(|| {
        let others = all.iter().enumerate();
        let others = others.filter(|(place, one)| *place != at && one.listed);
        let list = others.map(|(_, one)| one.entry.clone()).collect();
        parts.small(
            "remove",
            format!("Remove {name}"),
            Icon::Trash,
            Some(set(list)),
        )
    });
    let shown = one.entry.show;
    let words = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .child(
            div()
                .truncate()
                .when(!shown || known.is_none(), |d| d.text_color(t.text_muted))
                .child(crate::emoji::text(name.clone())),
        )
        .children(note.map(|note| {
            div()
                .text_size(scaled(11.5))
                .text_color(t.text_muted)
                .child(note)
        }));
    div()
        .id(SharedString::from(parts.base.clone()))
        .role(Role::ListItem)
        .aria_label(name.clone())
        .accessibility_id(parts.base.clone())
        .flex()
        .flex_row()
        .items_center()
        .gap(scaled(8.))
        .px(scaled(8.))
        .py(spaced(6.))
        .when(at > 0, |d| d.border_t(OUTLINE).border_color(t.divider))
        .child(parts.tick(
            "show",
            (format!("Offer {name} for links"), None),
            shown,
            changed(&|entry| entry.show = !shown),
        ))
        .child(browser_icon(known, 22., t))
        .child(words)
        .children(private)
        .children(remove)
        .child(parts.small(
            "up",
            format!("Move {name} up"),
            Icon::ChevronUp,
            moved(all, at, false).map(set),
        ))
        .child(parts.small(
            "down",
            format!("Move {name} down"),
            Icon::ChevronDown,
            moved(all, at, true).map(set),
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use kyubi_settings::groups::LinkBrowser;

    use super::{Arranged, moved, unfound, written};

    fn lines(all: &[(&str, bool)]) -> Vec<Arranged> {
        let line = |(name, listed): &(&str, bool)| Arranged {
            entry: LinkBrowser {
                browser: (*name).to_owned(),
                show: true,
                private: false,
            },
            listed: *listed,
            known: None,
        };
        all.iter().map(line).collect()
    }

    fn names(list: &[LinkBrowser]) -> String {
        list.iter().map(|one| one.browser.as_str()).collect()
    }

    /// A change of one browser keeps the order the user sees, and names no
    /// more browsers than that takes, so that one installed later is still
    /// offered where it was found.
    #[test]
    fn a_change_keeps_the_order_that_is_shown() {
        let all = lines(&[("a", true), ("b", false), ("c", false), ("d", false)]);
        assert_eq!(names(&written(&all, 0)), "a");
        assert_eq!(names(&written(&all, 2)), "abc");
        let to = |at, down| moved(&all, at, down).map(|list| names(&list));
        assert_eq!(to(0, false), None);
        assert_eq!(to(2, false).as_deref(), Some("acb"));
        assert_eq!(to(0, true).as_deref(), Some("ba"));
        assert_eq!(to(3, true), None);
    }

    /// A path may name the user, and what is drawn reaches labels and
    /// snapshots.
    #[test]
    fn a_browser_that_is_gone_is_called_by_its_file() {
        let folder = std::env::temp_dir();
        let path = folder.join("web").to_string_lossy().into_owned();
        assert_eq!(unfound(&path), "web");
        assert_eq!(unfound("org.example.Web"), "org.example.Web");
    }
}
