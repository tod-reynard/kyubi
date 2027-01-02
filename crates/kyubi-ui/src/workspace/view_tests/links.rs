// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the link opener (`link_opener.rs`): a link no browser takes
//! waits behind its question and is copied, never opened; a second link is
//! refused while a question waits; and a Matrix link to a room the account
//! has not joined asks before it joins. `shift-y` copies the selected row's
//! permalink as the panel's account writes it. Web and mail links are in
//! `link_panel.rs`. A long room ID wraps beside its sigil.

use std::sync::{Arc, Mutex};

use eyeball_im::VectorDiff;
use gpui::{
    Context, Entity, IntoElement, ParentElement as _, Render, Styled as _, TestAppContext,
    VisualTestContext, Window, div, px,
};
use kyubi_core::egress::NetworkPolicy;
use kyubi_core::layout::OpenKind;
use kyubi_matrix::account::actor::{AccountHandle, ActorGone, Command};
use kyubi_matrix::account::focused::{FocusCommand, FocusTarget};
use kyubi_matrix::account::links::{
    LinkCommand, LinkTarget, LinkedEvent, Permalink, PermalinkError, Through,
};
use kyubi_matrix::account::rows::{
    RoomKey, RowContent, RowKey, RowSource, SendState, SentAs, Shield, TimelineRow,
};
use kyubi_matrix::storage::AcctId;
use kyubi_settings::schema::FileFormat;
use kyubi_settings::store::{AccountInfo, Options, Settings};

use super::super::link_opener::{LINK_WAITS, actions as link};
use super::super::rich_rows::actions::OpenLink;
use super::super::room_info::actions::CopyId;
use super::super::{PanelKind, Workspace};
use super::{click, feed, workspace};
use crate::settings::SettingsGlobal;
use crate::snapshot::ModelSnap;

/// An actor that takes every command and answers none: no link here is a
/// Matrix link, so none reaches it.
struct Quiet {
    acct: AcctId,
}

impl AccountHandle for Quiet {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, _command: Command) -> Result<(), ActorGone> {
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// A settings store over an empty user file, with `network.tor.required`
/// as `require_tor`, and the test's account registered under `policy`.
pub(super) fn settings(
    cx: &mut TestAppContext,
    name: &str,
    acct: AcctId,
    policy: NetworkPolicy,
    require_tor: bool,
) {
    let dir = std::env::temp_dir().join(format!("kyubi-links-{name}-{}", std::process::id()));
    let _clean = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("the config directory");
    let file = if require_tor {
        "{ \"network.tor.required\": true }"
    } else {
        "{}"
    };
    std::fs::write(dir.join("settings.jsonc"), file).expect("the user file");
    let mut settings = Settings::load(Options {
        config: dir,
        machine_policy: None,
        env: kyubi_core::network::EnvFindings {
            whonix_workstation_file: false,
            whonix_marker_file: false,
            tails_version_file: false,
            tor_socks_vars: false,
        },
        new_file_format: FileFormat::Jsonc,
    })
    .expect("the settings load")
    .with_memory_accounts();
    settings.set_account(
        &acct.to_string(),
        AccountInfo {
            profile: "default".to_owned(),
            network: policy,
        },
    );
    cx.update(|cx| cx.set_global(SettingsGlobal(settings)));
}

/// A message whose HTML body holds one link to `href`.
pub(super) fn linked_row(key: u64, href: &str) -> TimelineRow {
    let body = format!("see <a href=\"{href}\">the page</a>");
    TimelineRow {
        time: None,
        key: RowKey(key),
        sender: None,
        sender_name: "Carol".to_owned(),
        sender_id: None,
        own: false,
        send_state: SendState::Remote,
        content: RowContent::Message {
            body: "see the page".to_owned(),
            sent_as: SentAs::Text,
        },
        pool: None,
        source: Some(Arc::new(RowSource {
            original: None,
            latest_edit: None,
            encrypted: false,
            shield: Shield::None,
            shared: None,
            html: Some(Arc::from(body.as_str())),
            caption_html: None,
            addressed: None,
            image: None,
            file: None,
            utd: None,
            replaces: kyubi_matrix::account::edits::Replaces::Nothing,
            unsent: None,
            emoji: Arc::default(),
        })),
        pooled_html: None,
        fallback: None,
        poll: None,
        thread: None,
        pinned: false,
        face: kyubi_matrix::account::avatars::Face::default(),
        mention: false,
        everyone: false,
        edited: false,
        reply: None,
        reactions: Vec::new(),
        readers: Vec::new(),
    }
}

/// A workspace whose account, under `policy`, shows room 1 with one
/// message linking to `href`, selected; and the timeline panel's ID.
pub(super) fn shown<'a>(
    cx: &'a mut TestAppContext,
    name: &str,
    policy: Option<(NetworkPolicy, bool)>,
    href: &str,
) -> (Entity<Workspace>, &'a mut VisualTestContext, u64) {
    let acct = AcctId::new_random();
    if let Some((policy, require_tor)) = policy {
        settings(cx, name, acct, policy, require_tor);
    }
    let policy = policy.map(|(policy, _)| policy);
    shown_by(cx, Arc::new(Quiet { acct }), policy, linked_row(5, href))
}

/// The same for `row`, number 5, of the account `handle` leads to.
pub(super) fn shown_by(
    cx: &mut TestAppContext,
    handle: Arc<dyn AccountHandle>,
    policy: Option<NetworkPolicy>,
    row: TimelineRow,
) -> (Entity<Workspace>, &mut VisualTestContext, u64) {
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        if let (Some(model), Some(policy)) = (ws.accounts.get_mut(0), policy) {
            model.policy = policy;
        }
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let values = [row].into_iter().collect();
    feed(&workspace, cx, vec![VectorDiff::Reset { values }]);
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    (workspace, cx, panel)
}

/// What the focused timeline panel's question in the snapshot asks.
pub(super) fn asked(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
) -> Option<&'static str> {
    cx.update(|_, cx| {
        let ws = workspace.read(cx);
        match ws.panel_model(ws.layout.focused_panel(), cx) {
            Some(ModelSnap::Timeline { link: Some(l), .. }) => Some(l.ask),
            _ => None,
        }
    })
}

pub(super) fn status(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, cx| workspace.read(cx).status.as_ref().map(ToString::to_string))
}

/// LA-3: a `magnet` link is copied under every policy, and `link::Cancel`
/// drops the question without copying.
#[gpui::test]
fn a_magnet_link_is_copy_only_and_cancel_does_nothing(cx: &mut TestAppContext) {
    let href = "magnet:?xt=urn:btih:0000";
    let (workspace, cx, _) = shown(cx, "magnet", Some((NetworkPolicy::Direct, false)), href);
    cx.dispatch_action(OpenLink::default());
    cx.run_until_parked();
    assert_eq!(asked(&workspace, cx), Some("copy"));
    cx.dispatch_action(link::Cancel);
    cx.run_until_parked();
    assert_eq!(asked(&workspace, cx), None);
    assert!(cx.read_from_clipboard().is_none());
    assert_eq!(cx.opened_url(), None);
}

/// What a fake actor saw: each link command's `confirmed`, and each
/// focused timeline it was asked for.
#[derive(Default)]
struct Seen {
    confirmed: Vec<bool>,
    focuses: Vec<(RoomKey, FocusTarget)>,
}

/// An actor that answers a Matrix link as the core would for a room the
/// account has not joined: `AskJoin` until the user confirms, and then
/// room 2, joined, with the linked event not loaded (number 4).
struct Joining {
    acct: AcctId,
    seen: Arc<Mutex<Seen>>,
}

impl AccountHandle for Joining {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        match command {
            Command::Links(LinkCommand::Open {
                confirmed, done, ..
            }) => {
                if let Ok(mut seen) = self.seen.lock() {
                    seen.confirmed.push(confirmed);
                }
                let answer = if confirmed {
                    LinkTarget::Room {
                        room: RoomKey(2),
                        event: Some(LinkedEvent::NotLoaded(4)),
                    }
                } else {
                    LinkTarget::AskJoin
                };
                let _answered = done.send(Ok(answer));
            }
            Command::Focus(FocusCommand::Open { room, target, .. }) => {
                if let Ok(mut seen) = self.seen.lock() {
                    seen.focuses.push((room, target));
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// B711: each link of a message says itself what it opens. Along one line,
/// the tooltip of the link the pointer was on goes, and the one it is on
/// now shows its own.
#[gpui::test]
fn each_link_of_a_message_has_its_own_tooltip(cx: &mut TestAppContext) {
    let (first, second) = ("https://one.example/", "https://two.example/");
    // The row's own markup closes the second link.
    let two = format!("{first}\">one</a> or <a href=\"{second}");
    let (_workspace, cx, panel) = shown(cx, "tips", Some((NetworkPolicy::Direct, false)), &two);
    let mut rest_on = |n: usize| {
        let name: &'static str = format!("link-{panel}-5-0-{n}-0").leak();
        let at = cx.debug_bounds(name).expect("the link");
        cx.simulate_mouse_move(at.center(), None, gpui::Modifiers::default());
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        let _before = crate::emoji::drawn::take();
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let drawn = crate::emoji::drawn::take();
        [first, second].map(|url| drawn.iter().any(|text| text.contains(url)))
    };
    assert_eq!(rest_on(0), [true, false]);
    assert_eq!(rest_on(1), [false, true]);
    assert_eq!(rest_on(0), [true, false]);
}

/// LA-9: a Matrix link to a room the account has not joined asks first,
/// and nothing is confirmed until `link::Confirm`; then the link goes to
/// the actor again, confirmed, the joined room opens, and the event the
/// link names, not loaded there, opens in an event panel (D68) through
/// the number the actor gave.
#[gpui::test]
fn a_matrix_link_to_an_unjoined_room_asks_then_joins(cx: &mut TestAppContext) {
    let href = "https://matrix.to/#/!elsewhere:example.org/$event?via=example.org";
    let seen = Arc::new(Mutex::new(Seen::default()));
    let acct = AcctId::new_random();
    settings(cx, "join", acct, NetworkPolicy::Direct, false);
    let handle: Arc<dyn AccountHandle> = Arc::new(Joining {
        acct,
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: [linked_row(5, href)].into_iter().collect(),
        }],
    );
    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });

    cx.dispatch_action(OpenLink::default());
    cx.run_until_parked();
    assert_eq!(asked(&workspace, cx), Some("join"));
    assert_eq!(
        seen.lock().unwrap().confirmed.clone(),
        [false],
        "asked once, unconfirmed"
    );

    cx.dispatch_action(link::Confirm);
    cx.run_until_parked();
    assert_eq!(
        seen.lock().unwrap().confirmed.clone(),
        [false, true],
        "sent again, confirmed"
    );
    let kinds = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        ws.layout
            .panels()
            .into_iter()
            .map(|p| ws.panel_kind(p))
            .collect::<Vec<_>>()
    });
    assert!(
        kinds.contains(&PanelKind::Timeline(0, RoomKey(2))),
        "the joined room opens: {kinds:?}"
    );
    assert_eq!(
        seen.lock().unwrap().focuses.clone(),
        [(RoomKey(2), FocusTarget::Link(4))],
        "the event opens in an event panel"
    );
    assert_eq!(
        cx.opened_url(),
        None,
        "a Matrix link never reaches the browser"
    );
}

/// An actor that writes the permalink of row 5 of room 1 and refuses any
/// other row, recording the rows it was asked for.
struct Permalinking {
    acct: AcctId,
    /// Which servers its links are said to name.
    through: Through,
    asked: Arc<Mutex<Vec<(RoomKey, RowKey)>>>,
}

impl AccountHandle for Permalinking {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::Links(LinkCommand::Permalink { room, row, done }) = command {
            if let Ok(mut asked) = self.asked.lock() {
                asked.push((room, row));
            }
            let answer = if (room, row) == (RoomKey(1), RowKey(5)) {
                Ok(Permalink {
                    link: PERMALINK.to_owned(),
                    through: self.through,
                })
            } else {
                Err(PermalinkError::NoSuchRow)
            };
            let _answered = done.send(answer);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The permalink the fake writes.
pub(super) const PERMALINK: &str = "https://matrix.to/#/!room:example.org/$event?via=example.org";

/// An account handle that writes the permalink of row 5 of room 1.
pub(super) fn permalinking() -> Arc<dyn AccountHandle> {
    Arc::new(Permalinking {
        acct: AcctId::new_random(),
        through: Through::Servers,
        asked: Arc::default(),
    })
}

/// `timeline::CopyPermalink` (`shift-y`) asks the panel's account for the
/// selected row's permalink and copies what it writes; the status line
/// says so without the link, and the snapshot never holds it. With no row
/// selected nothing is asked.
#[gpui::test]
fn the_selected_rows_permalink_is_copied(cx: &mut TestAppContext) {
    let asked = Arc::new(Mutex::new(Vec::new()));
    let handle: Arc<dyn AccountHandle> = Arc::new(Permalinking {
        acct: AcctId::new_random(),
        through: Through::Servers,
        asked: Arc::clone(&asked),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: [linked_row(5, "https://example.org/page")]
                .into_iter()
                .collect(),
        }],
    );

    cx.dispatch_action(link::CopyPermalink);
    cx.run_until_parked();
    assert!(
        status(&workspace, cx).is_some_and(|s| s.starts_with("Refused")),
        "no message selected"
    );
    assert!(asked.lock().unwrap().is_empty(), "nothing asked");

    workspace.update(cx, |ws, _| {
        ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
    });
    cx.dispatch_action(link::CopyPermalink);
    cx.run_until_parked();
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
        Some(PERMALINK)
    );
    assert_eq!(status(&workspace, cx).as_deref(), Some("Permalink copied"));
    assert_eq!(asked.lock().unwrap().clone(), [(RoomKey(1), RowKey(5))]);
    let snap = cx.update(|_, cx| {
        let ws = workspace.read(cx);
        format!("{:?}", ws.panel_model(ws.layout.focused_panel(), cx))
    });
    assert!(
        !snap.contains(PERMALINK),
        "the snapshot never holds the link"
    );
}

/// A permalink that names no server but the user's own is shown in a question
/// first (D1320): nothing is copied before the yes, and nothing after a no.
/// One that names no server at all is copied, and the status line says what it
/// is good for.
#[gpui::test]
fn a_permalink_with_the_users_own_server_asks_first(cx: &mut TestAppContext) {
    let shown = |cx: &mut TestAppContext, through| {
        let handle: Arc<dyn AccountHandle> = Arc::new(Permalinking {
            acct: AcctId::new_random(),
            through,
            asked: Arc::default(),
        });
        let (workspace, cx) = workspace(cx, handle);
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
            let panel = ws.layout.focused_panel().raw();
            ws.timeline_ui.entry(panel).or_default().selected = Some(RowKey(5));
        });
        cx.run_until_parked();
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("before".to_owned()));
        cx.dispatch_action(link::CopyPermalink);
        cx.run_until_parked();
        (workspace, cx.clone())
    };
    let held = |cx: &mut VisualTestContext| cx.read_from_clipboard().and_then(|c| c.text());
    let asked = |workspace: &Entity<Workspace>, cx: &mut VisualTestContext| {
        cx.update(|_, cx| {
            let ws = workspace.read(cx);
            let panel = ws.layout.focused_panel().raw();
            ws.link_snap(panel).map(|snap| snap.ask)
        })
    };

    let (workspace, mut window) = shown(cx, Through::OwnOnly);
    assert_eq!(asked(&workspace, &mut window), Some("own-server"));
    assert_eq!(held(&mut window).as_deref(), Some("before"));
    window.dispatch_action(link::Cancel);
    window.run_until_parked();
    assert_eq!(asked(&workspace, &mut window), None);
    assert_eq!(held(&mut window).as_deref(), Some("before"));
    window.dispatch_action(link::CopyPermalink);
    window.run_until_parked();
    window.dispatch_action(link::Confirm);
    window.run_until_parked();
    assert_eq!(held(&mut window).as_deref(), Some(PERMALINK));
    assert_eq!(
        status(&workspace, &mut window).as_deref(),
        Some("Permalink copied")
    );

    let (workspace, mut window) = shown(cx, Through::Nobody);
    assert_eq!(asked(&workspace, &mut window), None);
    assert_eq!(held(&mut window).as_deref(), Some(PERMALINK));
    assert_eq!(
        status(&workspace, &mut window).as_deref(),
        Some(
            "Permalink copied. It names no server to join through, so it opens only for those in the room"
        )
    );
}

/// `link::OpenUri`, what the operating system's hand-over is to dispatch:
/// a `matrix:` URI given as text goes to the focused timeline's account
/// unconfirmed, so `action=join` asks before it joins (LA-10); text the
/// core's parser refuses is refused and sends nothing.
#[gpui::test]
fn a_matrix_uri_given_as_text_asks_before_it_joins(cx: &mut TestAppContext) {
    let seen = Arc::new(Mutex::new(Seen::default()));
    let acct = AcctId::new_random();
    settings(cx, "uri", acct, NetworkPolicy::Direct, false);
    let handle: Arc<dyn AccountHandle> = Arc::new(Joining {
        acct,
        seen: Arc::clone(&seen),
    });
    let (workspace, cx) = workspace(cx, handle);
    workspace.update_in(cx, |ws, window, cx| {
        ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
    });
    cx.run_until_parked();

    cx.dispatch_action(link::OpenUri {
        uri: "https://example.org/not-matrix".to_owned(),
    });
    cx.run_until_parked();
    assert!(
        status(&workspace, cx).is_some_and(|s| s.starts_with("Refused")),
        "not a matrix: URI"
    );
    assert!(seen.lock().unwrap().confirmed.is_empty(), "nothing sent");

    cx.dispatch_action(link::OpenUri {
        uri: "matrix:roomid/elsewhere:example.org?action=join&via=example.org".to_owned(),
    });
    cx.run_until_parked();
    assert_eq!(asked(&workspace, cx), Some("join"));
    assert_eq!(
        seen.lock().unwrap().confirmed.clone(),
        [false],
        "sent unconfirmed, whatever its action says"
    );
}

/// The question about a link that is only copied has a button for each
/// answer, which a click gives as the key does (D261), and a second link is
/// refused while it waits.
#[gpui::test]
fn a_links_question_is_answered_by_clicks(cx: &mut TestAppContext) {
    let href = "magnet:?xt=urn:btih:0001";
    let (workspace, cx, _) = shown(cx, "clicked", Some((NetworkPolicy::Direct, false)), href);
    let ask = |cx: &mut VisualTestContext| {
        cx.dispatch_action(OpenLink::default());
        cx.run_until_parked();
        assert_eq!(asked(&workspace, cx), Some("copy"));
    };
    ask(cx);
    ask(cx);
    assert_eq!(status(&workspace, cx).as_deref(), Some(LINK_WAITS));
    click(cx, ".link.cancel");
    assert_eq!(asked(&workspace, cx), None);
    assert!(cx.read_from_clipboard().is_none());
    ask(cx);
    click(cx, ".link.yes");
    let copied = cx.read_from_clipboard().and_then(|c| c.text());
    assert_eq!(copied.as_deref(), Some(href));
    assert_eq!(asked(&workspace, cx), None);
    assert_eq!(cx.opened_url(), None);
}

/// A link's tooltip is gone as soon as the pointer is on another link of the
/// same text, and that one's comes up where the pointer is: the address of
/// the first is never read as the second's (B722).
#[gpui::test]
fn a_tooltip_stays_with_its_link(cx: &mut TestAppContext) {
    let (workspace, cx, panel) = shown(cx, "tooltips", None, "");
    let mut row = linked_row(5, "");
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = Some(Arc::from(
            "<a href=\"https://example.org/one\">the first link</a> and \
             <a href=\"https://example.org/two\">the second link</a>",
        ));
    }
    feed(
        &workspace,
        cx,
        vec![VectorDiff::Reset {
            values: [row].into_iter().collect(),
        }],
    );
    cx.run_until_parked();
    let middle = |cx: &mut VisualTestContext, link: usize| {
        let id = format!("kyubi.panel.timeline.{panel}.row.5.link.{link}");
        cx.update(|window, cx| {
            let drawn = crate::a11y::Pressables::drawn(window, cx);
            let found = drawn.into_iter().find(|p| p.id == id);
            found.expect("the link is drawn").bounds.center()
        })
    };
    let (first, second) = (middle(cx, 0), middle(cx, 1));
    let point_at = |cx: &mut VisualTestContext, at| {
        // A real pointer moves more than once over what it stops at.
        for _ in 0..2 {
            cx.simulate_mouse_move(at, None, gpui::Modifiers::default());
            cx.run_until_parked();
        }
    };
    let rest = |cx: &mut VisualTestContext| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(1));
        cx.run_until_parked();
        cx.debug_bounds("tip").map(|tip| tip.left())
    };
    point_at(cx, first);
    let of_first = rest(cx).expect("the first link's tooltip");
    point_at(cx, second);
    assert!(cx.debug_bounds("tip").is_none(), "the first's is gone");
    let of_second = rest(cx).expect("the second link's tooltip");
    assert!(of_first < first.x + px(40.) && of_second > first.x);
    // Between the two there is none.
    point_at(cx, gpui::point((first.x + second.x) / 2., first.y));
    assert_eq!(rest(cx), None);
}

/// A window that shows an identifier as the room info view does, in a
/// width.
struct Named {
    workspace: Entity<Workspace>,
    id: &'static str,
    width: f32,
}

impl Render for Named {
    fn render(&mut self, _: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let part = ("id", "Room ID", "Copy the room ID");
        let ws = self.workspace.read(cx);
        let named = ws.info_name(("info", 1), part, self.id, Box::new(CopyId));
        div().w(px(self.width)).child(named)
    }
}

/// The ID of a room of version 12 needs two lines in a narrow panel, and
/// both hold as much of it as fits: its `!` stands on no line of its own
/// (B496).
#[gpui::test]
fn a_long_room_id_starts_beside_its_sigil(cx: &mut TestAppContext) {
    let handle = Arc::new(Quiet {
        acct: AcctId::new_random(),
    });
    let (workspace, cx) = workspace(cx, handle);
    let (shown, cx) = cx.add_window_view(|_, _| Named {
        workspace,
        id: "!a",
        width: 300.,
    });
    let mut height = |id: &'static str, width: f32| {
        shown.update(cx, |shown, cx| {
            (shown.id, shown.width) = (id, width);
            cx.notify();
        });
        cx.run_until_parked();
        cx.debug_bounds("info-1-id").expect("the ID").size.height
    };
    let line = height("!a", 300.);
    let long = "!hxiFLhDATPa5HnJJYwhbr4qBxHOkdN97U8tkVgW8tf4";
    assert_eq!(height(long, 260.), line * 2.);
    assert_eq!(height(long, 900.), line);
}
