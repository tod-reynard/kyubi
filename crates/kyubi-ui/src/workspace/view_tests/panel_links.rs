// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of rich text that acts outside a timeline panel (D136): in a
//! thread panel and in an event panel a link opens behind its question and
//! a spoiler is revealed, by key and by a click, for that panel alone, and
//! the snapshot says so; and what a panel has revealed is forgotten when
//! its thread is opened again, since a key may name another row then. A link
//! inside a masked spoiler waits for the spoiler (B38).

use std::sync::Arc;

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_matrix::account::actor::AccountHandle;
use kyubi_matrix::account::focused::FocusTarget;
use kyubi_matrix::account::rows::{RoomKey, RowKey, TimelineRow};
use kyubi_matrix::account::threads::{ThreadEvent, ThreadKey};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::store::AccountInfo;

use super::super::rich_rows::actions::OpenLink;
use super::super::{PanelKind, Workspace};
use super::links::{settings, shown};
use super::rich::{Quiet, draw, html_row, status};
use super::workspace_of;
use crate::a11y::Pressables;
use crate::settings::SettingsGlobal;
use crate::snapshot::{ModelSnap, RowSnap};

const HREF: &str = "https://example.org/page";

/// A message with a link, one with a spoiler and a `details`, and one with a
/// link inside a spoiler.
fn rows() -> Vec<TimelineRow> {
    vec![
        html_row(21, "see it", &format!("see <a href=\"{HREF}\">it</a>")),
        html_row(
            22,
            "the end: secret",
            "<p>the end: <span data-mx-spoiler=\"\">secret</span></p>\
             <details><summary>More</summary>inside</details>",
        ),
        html_row(
            23,
            "who did it: here",
            &format!("who did it: <span data-mx-spoiler=\"\"><a href=\"{HREF}\">here</a></span>"),
        ),
    ]
}

/// The focused panel's rows and link question, as its snapshot has them.
fn snap(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Vec<RowSnap>, Option<&'static str>) {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Thread { rows, link, .. } | ModelSnap::Event { rows, link, .. }) => {
                (rows, link.map(|l| l.ask))
            }
            _ => (Vec::new(), None),
        }
    })
}

/// Row 22's text, its spoilers and its `details`.
fn secret(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> (Option<String>, Option<&'static str>, Vec<&'static str>) {
    let (rows, _) = snap(workspace, cx);
    let Some(row) = rows.into_iter().find(|r| r.key == 22) else {
        return (None, None, Vec::new());
    };
    let rich = row.rich.unwrap_or_default();
    (row.text, rich.spoilers, rich.details)
}

fn focused(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> PanelId {
    cx.update(|_, cx| workspace.read(cx).layout.focused_panel())
}

/// Clicks what the last frame drew with an `accessibility_id` that ends
/// with `end`, in the view named `view`.
fn click(cx: &mut VisualTestContext, view: &str, end: &str) {
    draw(cx);
    let start = format!("kyubi.panel.{view}.");
    let bounds = cx
        .update(|window, cx| {
            Pressables::drawn(window, cx)
                .into_iter()
                .find(|p| p.id.starts_with(&start) && p.id.ends_with(end))
                .map(|p| p.bounds)
        })
        .unwrap_or_else(|| panic!("{view} {end} is drawn"));
    cx.simulate_click(bounds.center(), Modifiers::default());
    cx.run_until_parked();
}

/// What both panels do, in the focused one, whose view is named `view`.
fn acts(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, view: &str) {
    draw(cx);
    cx.run_until_parked();
    let select = |cx: &mut VisualTestContext, row: u64| {
        let panel = focused(workspace, cx);
        workspace.update(cx, |ws, cx| {
            ws.select_message(panel, RowKey(row));
            cx.notify();
        });
        cx.run_until_parked();
    };

    // The spoiler and the `details`, by key.
    select(cx, 22);
    let (text, spoilers, details) = secret(workspace, cx);
    assert!(
        text.as_deref()
            .is_some_and(|t| t.starts_with("the end: (spoiler)")),
        "{text:?}"
    );
    assert_eq!((spoilers, details), (Some("masked"), vec!["closed"]));
    cx.simulate_keystrokes("g h");
    let (text, spoilers, _) = secret(workspace, cx);
    assert_eq!(
        (text.as_deref(), spoilers),
        (Some("the end: secret"), Some("revealed"))
    );
    cx.simulate_keystrokes("g d");
    assert_eq!(secret(workspace, cx).2, ["open"]);
    cx.simulate_keystrokes("g h");
    assert_eq!(secret(workspace, cx).1, Some("masked"));

    // The link, by key: its question waits in this panel, and only the
    // answer opens the browser.
    select(cx, 21);
    cx.simulate_keystrokes("o");
    cx.run_until_parked();
    assert_eq!(snap(workspace, cx).1, Some("browser"));
    assert_eq!(cx.opened_url(), None, "nothing opens before the answer");
    cx.simulate_keystrokes("escape");
    assert_eq!(snap(workspace, cx).1, None, "`escape` drops the question");
    assert_eq!(cx.opened_url(), None);

    // By the mouse.
    click(cx, view, ".row.22.spoiler.0.0");
    assert_eq!(secret(workspace, cx).1, Some("revealed"));
    click(cx, view, ".row.21.link.0");
    assert_eq!(snap(workspace, cx).1, Some("browser"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.opened_url().as_deref(), Some(HREF));
    assert_eq!(snap(workspace, cx).1, None);

    // `o` on a message without a link or a file says so.
    select(cx, 22);
    cx.simulate_keystrokes("o");
    assert_eq!(
        status(workspace, cx).as_deref(),
        Some("Refused: the message has nothing to open")
    );
}

/// B38: a link inside a masked spoiler is opened by nothing until the row
/// is revealed, in the focused panel, whose view is named `view`.
fn hides_its_link(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, view: &str) {
    let hidden = |cx: &mut VisualTestContext| {
        let rows = snap(workspace, cx).0;
        let row = rows.into_iter().find(|r| r.key == 23).expect("the row");
        row.rich.and_then(|r| r.spoilers)
    };
    let panel = focused(workspace, cx);
    workspace.update(cx, |ws, cx| {
        ws.select_message(panel, RowKey(23));
        cx.notify();
    });
    cx.run_until_parked();
    let refused = Some("Refused: a spoiler hides the link until it is revealed");
    cx.simulate_keystrokes("o");
    assert_eq!(status(workspace, cx).as_deref(), refused);
    cx.dispatch_action(OpenLink::default());
    assert_eq!(status(workspace, cx).as_deref(), refused);
    assert_eq!((hidden(cx), snap(workspace, cx).1), (Some("masked"), None));

    // The first click reveals and asks nothing, and the second is the link's.
    click(cx, view, ".row.23.spoiler.0.0");
    assert_eq!(
        (hidden(cx), snap(workspace, cx).1),
        (Some("revealed"), None)
    );
    click(cx, view, ".row.23.link.0");
    assert_eq!(snap(workspace, cx).1, Some("browser"));
    cx.simulate_keystrokes("escape");
    // By key too, once it is revealed.
    cx.simulate_keystrokes("o");
    cx.run_until_parked();
    assert_eq!(snap(workspace, cx).1, Some("browser"));
    cx.simulate_keystrokes("escape");
}

/// The rows of thread 9, as the actor sends them when it opens.
fn thread_rows(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    workspace.update(cx, |ws, cx| {
        ws.threads.apply(
            0,
            ThreadEvent::Timeline {
                room: RoomKey(1),
                thread: ThreadKey(9),
                diffs: vec![VectorDiff::Reset {
                    values: rows().into_iter().collect(),
                }],
            },
        );
        ws.data_revision += 1;
        cx.notify();
    });
    cx.run_until_parked();
}

#[gpui::test]
fn a_thread_panels_links_and_spoilers_act(cx: &mut TestAppContext) {
    let policy = Some((NetworkPolicy::Direct, false));
    let (workspace, cx, timeline) = shown(cx, "thread-panel", policy, HREF);
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(9), window, cx);
    });
    cx.run_until_parked();
    let panel = focused(&workspace, cx);
    let kind = cx.update(|_, cx| workspace.read(cx).panel_kind(panel));
    assert_eq!(kind, PanelKind::Thread(0, RoomKey(1), ThreadKey(9)));
    thread_rows(&workspace, cx);
    acts(&workspace, cx, "thread");
    hides_its_link(&workspace, cx, "thread");
    let elsewhere = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        (
            ws.spoilers_revealed(timeline, RowKey(22)),
            ws.link_asking(timeline),
        )
    });
    assert_eq!(elsewhere, (false, false), "the other panel is as it was");

    // A change that does not fit has the thread opened again, and a key may
    // name another row then: nothing stays revealed.
    assert_eq!(secret(&workspace, cx).1, Some("revealed"));
    workspace.update(cx, |ws, cx| {
        let (room, thread) = (RoomKey(1), ThreadKey(9));
        let diffs = vec![VectorDiff::Remove { index: 99 }];
        let unfit = ThreadEvent::Timeline {
            room,
            thread,
            diffs,
        };
        ws.threads.apply(0, unfit);
        cx.notify();
    });
    cx.run_until_parked();
    thread_rows(&workspace, cx);
    assert_eq!(secret(&workspace, cx).1, Some("masked"));
}

#[gpui::test]
fn an_event_panels_links_and_spoilers_act(cx: &mut TestAppContext) {
    let policy = Some((NetworkPolicy::Direct, false));
    let (workspace, cx, _) = shown(cx, "event-panel", policy, HREF);
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        let target = FocusTarget::Thread(ThreadKey(9));
        ws.open_focused(from, 0, RoomKey(1), target, window, cx);
    });
    cx.run_until_parked();
    show_event_rows(&workspace, cx, 0);
    acts(&workspace, cx, "event");
    hides_its_link(&workspace, cx, "event");
}

/// The policy a link is judged by is the panel's own account's: beside a
/// direct account whose timeline is open, a thread panel and an event panel
/// of a `tor` account warn that the browser is not on Tor (D11, LB-2).
#[gpui::test]
fn a_tor_accounts_panels_warn_beside_a_direct_account(cx: &mut TestAppContext) {
    let direct = AcctId::new_random();
    let tor = AcctId::new_random();
    settings(cx, "two-accounts", direct, NetworkPolicy::Direct, false);
    cx.update(|cx| {
        let info = AccountInfo {
            profile: "default".to_owned(),
            network: NetworkPolicy::Tor,
        };
        let settings = &mut cx.global_mut::<SettingsGlobal>().0;
        settings.set_account(&tor.to_string(), info);
    });
    let handles: Vec<Arc<dyn AccountHandle>> = vec![
        Arc::new(Quiet { acct: direct }),
        Arc::new(Quiet { acct: tor }),
    ];
    let (workspace, cx) = workspace_of(cx, handles);
    let from = workspace.update_in(cx, |ws, window, cx| {
        ws.accounts[0].policy = NetworkPolicy::Direct;
        ws.accounts[1].policy = NetworkPolicy::Tor;
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 1, RoomKey(1), ThreadKey(9), window, cx);
        from
    });
    cx.run_until_parked();
    let diffs = vec![VectorDiff::Reset {
        values: rows().into_iter().collect(),
    }];
    workspace.update(cx, |ws, cx| {
        let (room, thread) = (RoomKey(1), ThreadKey(9));
        let rows = ThreadEvent::Timeline {
            room,
            thread,
            diffs,
        };
        ws.threads.apply(1, rows);
        cx.notify();
    });
    asks_for_tor(&workspace, cx);
    workspace.update_in(cx, |ws, window, cx| {
        let target = FocusTarget::Thread(ThreadKey(9));
        ws.open_focused(from, 1, RoomKey(1), target, window, cx);
    });
    cx.run_until_parked();
    show_event_rows(&workspace, cx, 1);
    asks_for_tor(&workspace, cx);
}

/// `o` on the linked message of the focused panel asks for a browser and
/// warns, and `enter` alone opens none, since none is Tor Browser.
fn asks_for_tor(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) {
    cx.run_until_parked();
    draw(cx);
    cx.run_until_parked();
    let panel = focused(workspace, cx);
    workspace.update(cx, |ws, _| ws.select_message(panel, RowKey(21)));
    cx.simulate_keystrokes("o");
    cx.run_until_parked();
    assert_eq!(snap(workspace, cx).1, Some("browser"));
    let leaves = cx.update(|_, cx| {
        let asked = workspace.read(cx).link_snap(panel.raw());
        asked
            .and_then(|asked| asked.browser)
            .map(|panel| panel.leaves)
    });
    assert_eq!(leaves, Some("tor"));
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.opened_url(), None);
    cx.simulate_keystrokes("escape");
    assert_eq!(snap(workspace, cx).1, None);
}

/// A policy that turns strict while the question waits is the one that
/// decides: `enter` then opens nothing, and the question is asked anew.
#[gpui::test]
fn a_policy_that_turned_strict_opens_nothing(cx: &mut TestAppContext) {
    let policy = Some((NetworkPolicy::Direct, false));
    let (workspace, cx, _) = shown(cx, "turned-strict", policy, HREF);
    workspace.update_in(cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(9), window, cx);
    });
    cx.run_until_parked();
    thread_rows(&workspace, cx);
    let panel = focused(&workspace, cx);
    workspace.update(cx, |ws, _| ws.select_message(panel, RowKey(21)));
    cx.simulate_keystrokes("o");
    cx.run_until_parked();
    assert_eq!(snap(&workspace, cx).1, Some("browser"));
    workspace.update(cx, |ws, _| ws.accounts[0].policy = NetworkPolicy::Tor);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(cx.opened_url(), None);
}

/// Shows [`rows`] in the focused event panel of `account`.
fn show_event_rows(workspace: &Entity<Workspace>, cx: &mut VisualTestContext, account: usize) {
    event_rows(workspace, cx, account, rows());
}

/// Shows `rows` in the focused event panel of `account`.
pub(super) fn event_rows(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    account: usize,
    rows: Vec<TimelineRow>,
) {
    let panel = focused(workspace, cx);
    workspace.update(cx, |ws, cx| {
        let PanelKind::Event(_, _, focus) = ws.panel_kind(panel) else {
            panic!("an event panel has the focus");
        };
        let last = rows.last().map(|row| row.key);
        ws.show_focused_rows(focus, account, rows, last);
        ws.data_revision += 1;
        cx.notify();
    });
    cx.run_until_parked();
}
