// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of the image previews (`previews.rs`, D190): drawing a row
//! asks its account's actor for the image once, the row shows what the
//! actor answers, and `timeline::ShowImage` asks again as the user's own
//! wish where the image was held back or did not load.

use std::sync::{Arc, Mutex, PoisonError};

use gpui::{Entity, TestAppContext, VisualTestContext};
use kyubi_core::animation::ImageKind;
use kyubi_matrix::account::actor::{AccountEvent, AccountHandle, AccountState, ActorGone, Command};
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewPixels, PreviewWant};
use kyubi_matrix::account::rows::{RoomKey, RowImage, RowKey, TimelineRow};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::previews::actions::ShowImage;
use super::rich::{draw, html_row, rich, shown_with, status};

/// The previews an actor was asked for, oldest first.
type Heard = Arc<Mutex<Vec<PreviewWant>>>;

/// An actor that notes the previews it is asked for.
struct Hearing {
    acct: AcctId,
    heard: Heard,
}

impl AccountHandle for Hearing {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        if let Command::LoadPreviews { wants } = command {
            self.heard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .extend(wants);
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

/// The preview every row here shows.
const PREVIEW: PreviewKey = PreviewKey(7);

/// A message whose image is `PREVIEW`, 400 by 200 as declared.
fn image_row(key: u64) -> TimelineRow {
    let mut row = html_row(key, "fox.png", "");
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.html = None;
        source.image = Some(RowImage {
            preview: PREVIEW,
            size: Some((400, 200)),
            bytes: Some(2_000_000),
            captioned: false,
            sticker: false,
            moves: None,
            kind: ImageKind::Other,
            drawing: false,
        });
    }
    row
}

/// Room 1 open with an image message (row 5, selected) and a text message
/// (row 6), drawn, and what its account was asked for.
fn shown(cx: &mut TestAppContext) -> (Entity<Workspace>, &mut VisualTestContext, Heard) {
    let heard = Heard::default();
    let handle = Arc::new(Hearing {
        acct: AcctId::new_random(),
        heard: Arc::clone(&heard),
    });
    let rows = vec![image_row(5), html_row(6, "hello", "<p>hello</p>")];
    let (workspace, cx, _panel) = shown_with(cx, handle, rows, 5);
    draw(cx);
    cx.run_until_parked();
    (workspace, cx, heard)
}

/// Takes what was asked for so far, as (preview, room, clicked).
fn asked(heard: &Heard) -> Vec<(u64, u64, bool)> {
    std::mem::take(&mut *heard.lock().unwrap_or_else(PoisonError::into_inner))
        .into_iter()
        .map(|want| (want.preview.0, want.room.0, want.clicked))
        .collect()
}

/// The account's actor answers for `PREVIEW` in `room`.
fn answer(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    room: u64,
    answer: PreviewAnswer,
) {
    let event = AccountEvent::Preview {
        preview: PREVIEW,
        room: RoomKey(room),
        answer,
    };
    workspace.update(cx, |ws, cx| {
        ws.account_event(0, event, cx);
        cx.notify();
    });
    draw(cx);
    cx.run_until_parked();
}

/// An image of `width` by `height` pixels, as an actor sends it.
fn pixels(width: u32, height: u32) -> PreviewAnswer {
    let bytes = usize::try_from(width * height * 4).expect("a small image");
    PreviewAnswer::Loaded(PreviewPixels {
        width,
        height,
        rgba: vec![200; bytes],
        moves: None,
    })
}

/// What the snapshot says of the image in row `key`.
fn state(
    workspace: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    key: u64,
) -> Option<&'static str> {
    rich(workspace, cx, key).and_then(|snap| snap.image)
}

/// Whether the palette offers `timeline::ShowImage` for the selected
/// message.
fn offered(workspace: &Entity<Workspace>, cx: &mut VisualTestContext) -> bool {
    cx.update(|_, cx| workspace.read(cx).image_waits())
}

/// Runs `timeline::ShowImage` as given.
fn show(cx: &mut VisualTestContext, action: ShowImage) {
    cx.dispatch_action(action);
    draw(cx);
    cx.run_until_parked();
}

/// Drawing the row asks for its image, once however often it is drawn, and
/// the answer is shown at the declared shape, no larger than the bound.
#[gpui::test]
fn an_image_is_asked_for_once_and_shown(cx: &mut TestAppContext) {
    let (workspace, cx, heard) = shown(cx);
    assert_eq!(state(&workspace, cx, 5), Some("loading"));
    assert_eq!(state(&workspace, cx, 6), None, "a text message has none");
    draw(cx);
    cx.run_until_parked();
    assert_eq!(asked(&heard), [(7, 1, false)]);

    answer(&workspace, cx, 1, pixels(640, 320));
    assert_eq!(state(&workspace, cx, 5), Some("shown"));
    let selector = cx.update(|_, cx| {
        let panel = workspace.read(cx).layout.focused_panel().raw();
        format!("preview-{panel}-5")
    });
    let selector: &'static str = Box::leak(selector.into_boxed_str());
    let size = cx.debug_bounds(selector).map(|b| b.size);
    let (width, height) = size.map_or((0., 0.), |s| (f32::from(s.width), f32::from(s.height)));
    assert!(
        width > 0. && width <= 320. && (width / height - 2.).abs() < 0.05,
        "{width} by {height}"
    );

    // Nothing is left to ask for, and the action says so.
    assert!(!offered(&workspace, cx));
    show(cx, ShowImage::default());
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the image is shown, loading or too large")
    );
    assert_eq!(asked(&heard), []);
}

/// `messages.media.picture_size` bounds a picture that is shown already, and
/// asks for none again (D1207).
#[gpui::test]
fn a_picture_is_as_large_as_the_setting_says(cx: &mut TestAppContext) {
    use super::super::stage_tests::Config;
    use crate::settings::SettingsGlobal;

    let (workspace, cx, heard) = shown(cx);
    draw(cx);
    cx.run_until_parked();
    answer(&workspace, cx, 1, pixels(640, 320));
    let panel = cx.update(|_, cx| workspace.read(cx).layout.focused_panel().raw());
    let selector: &'static str = Box::leak(format!("preview-{panel}-5").into_boxed_str());
    asked(&heard);
    let mut width = |file: &str| {
        let config = Config::new(&[]);
        config.write("settings.jsonc", file);
        let settings = config.load();
        cx.update(|_, cx| cx.set_global(SettingsGlobal(settings)));
        workspace.update_in(cx, Workspace::apply_appearance);
        draw(cx);
        cx.run_until_parked();
        let bounds = cx.debug_bounds(selector).expect("the picture is drawn");
        f32::from(bounds.size.width)
    };
    for (file, wanted) in [
        ("{}", 320.),
        (r#"{ "messages.media.picture_size": 160 }"#, 160.),
        // The event says that it is 400 pixels wide, and it is never
        // drawn larger.
        (r#"{ "messages.media.picture_size": 480 }"#, 400.),
    ] {
        let drawn = width(file);
        assert!((drawn - wanted).abs() < 1., "{drawn} for {wanted}");
    }
    assert_eq!(asked(&heard), []);
}

/// An image held back, or one that did not load, is asked for as the
/// user's own wish by `timeline::ShowImage`, on the selected message or a
/// named one; an image too large is not.
#[gpui::test]
fn a_held_image_loads_when_asked_for(cx: &mut TestAppContext) {
    let (workspace, cx, heard) = shown(cx);
    assert_eq!(asked(&heard), [(7, 1, false)]);

    answer(&workspace, cx, 1, PreviewAnswer::Held);
    assert_eq!(state(&workspace, cx, 5), Some("held"));
    assert_eq!(asked(&heard), [], "held is an answer, not a reason to ask");
    assert!(offered(&workspace, cx));
    show(cx, ShowImage::default());
    assert_eq!(asked(&heard), [(7, 1, true)]);
    assert_eq!(state(&workspace, cx, 5), Some("loading"));
    assert!(!offered(&workspace, cx));

    answer(&workspace, cx, 1, PreviewAnswer::Failed);
    assert_eq!(state(&workspace, cx, 5), Some("failed"));
    assert!(offered(&workspace, cx));
    let named = ShowImage {
        panel: None,
        row: Some(5),
    };
    show(cx, named);
    assert_eq!(asked(&heard), [(7, 1, true)]);

    answer(&workspace, cx, 1, PreviewAnswer::TooLarge);
    assert_eq!(state(&workspace, cx, 5), Some("too_large"));
    assert!(!offered(&workspace, cx));
    show(cx, ShowImage::default());
    assert_eq!(asked(&heard), []);
    // Another state of the account changes nothing about that, and another
    // setting may (D1202).
    workspace.update(cx, |ws, cx| {
        ws.previews.ask_again(Some(0));
        cx.notify();
    });
    draw(cx);
    cx.run_until_parked();
    assert_eq!(asked(&heard), []);
    workspace.update(cx, |ws, cx| {
        ws.previews.ask_again(None);
        cx.notify();
    });
    draw(cx);
    cx.run_until_parked();
    assert_eq!(asked(&heard), [(7, 1, false)]);

    let text = ShowImage {
        panel: None,
        row: Some(6),
    };
    show(cx, text);
    assert_eq!(
        status(&workspace, cx).as_deref(),
        Some("Refused: the message has no image")
    );
}

/// An update that puts another version of the decoding program beside this
/// kyubi is said, in the image's place and in the status bar, and not as an
/// image that asking again could load (B1300, D1130).
#[gpui::test]
fn an_update_meanwhile_is_said(cx: &mut TestAppContext) {
    const SAID: &str = "Kyubi was updated while it ran. Start it again to see new pictures";
    let (workspace, cx, heard) = shown(cx);
    asked(&heard);
    crate::picture::decode_in_process();
    answer(&workspace, cx, 1, PreviewAnswer::Failed);
    assert_eq!(state(&workspace, cx, 5), Some("failed"));
    assert_eq!(status(&workspace, cx), None);
    show(cx, ShowImage::default());
    assert_eq!(asked(&heard), [(7, 1, true)]);

    crate::picture::decode_with_another_version();
    answer(&workspace, cx, 1, PreviewAnswer::Failed);
    assert_eq!(state(&workspace, cx, 5), Some("updated"));
    assert_eq!(status(&workspace, cx).as_deref(), Some(SAID));
    assert!(!offered(&workspace, cx));
    workspace.update(cx, |ws, _| ws.status = None);
    show(cx, ShowImage::default());
    assert_eq!(asked(&heard), []);
    assert_eq!(status(&workspace, cx).as_deref(), Some(SAID));

    // The version before was put back, and the account asked again.
    crate::picture::decode_in_process();
    answer(&workspace, cx, 1, pixels(640, 320));
    assert_eq!(state(&workspace, cx, 5), Some("shown"));
}

/// The keys of `timeline::ShowImage` run it on the selected message.
#[gpui::test]
fn the_keys_ask_for_a_held_image(cx: &mut TestAppContext) {
    let (workspace, cx, heard) = shown(cx);
    answer(&workspace, cx, 1, PreviewAnswer::Held);
    asked(&heard);
    cx.simulate_keystrokes("g i");
    cx.run_until_parked();
    assert_eq!(asked(&heard), [(7, 1, true)]);
}

/// An image that takes long is among the background tasks, one that loads
/// at once never is, and one that failed meanwhile is said to be missed.
#[gpui::test]
fn a_slow_image_is_listed(cx: &mut TestAppContext) {
    let (workspace, cx, _heard) = shown(cx);
    let tasks = |cx: &mut VisualTestContext| {
        let snap = workspace.read_with(cx, |ws, _| ws.tasks_snap());
        let line = |task: &super::super::tasks::TaskSnap| (task.kind, task.state);
        snap.tasks.iter().map(line).collect::<Vec<_>>()
    };
    let wait = |cx: &mut VisualTestContext, secs: u64| {
        cx.executor()
            .advance_clock(std::time::Duration::from_secs(secs));
        cx.run_until_parked();
    };
    assert_eq!(tasks(cx), []);
    wait(cx, 4);
    assert_eq!(tasks(cx), []);
    wait(cx, 2);
    assert_eq!(tasks(cx), [("images", "running")]);
    answer(&workspace, cx, 1, pixels(4, 2));
    wait(cx, 3);
    assert_eq!(tasks(cx), [], "it is there now");
}

/// What an account that stops was loading is not under way any more.
#[gpui::test]
fn an_image_does_not_load_at_a_stopped_account(cx: &mut TestAppContext) {
    let (workspace, cx, _heard) = shown(cx);
    let tasks =
        |cx: &mut VisualTestContext| workspace.read_with(cx, |ws, _| ws.tasks_snap().tasks.len());
    cx.executor()
        .advance_clock(std::time::Duration::from_secs(6));
    cx.run_until_parked();
    assert_eq!(tasks(cx), 1);
    workspace.update(cx, |ws, cx| ws.actor_gone(0, cx));
    cx.run_until_parked();
    assert_eq!(tasks(cx), 0);
}

/// An answer for the same image in another room says nothing of this one.
#[gpui::test]
fn an_answer_counts_in_its_own_room(cx: &mut TestAppContext) {
    let (workspace, cx, _heard) = shown(cx);
    answer(&workspace, cx, 2, pixels(4, 2));
    assert_eq!(state(&workspace, cx, 5), Some("loading"));
}

/// Pixels that do not fill the size they are said to have are a failure,
/// and a late refusal does not take a shown image away.
#[gpui::test]
fn a_bad_or_late_answer_is_harmless(cx: &mut TestAppContext) {
    let (workspace, cx, _heard) = shown(cx);
    let short = PreviewAnswer::Loaded(PreviewPixels {
        width: 10,
        height: 10,
        rgba: vec![0; 3],
        moves: None,
    });
    answer(&workspace, cx, 1, short);
    assert_eq!(state(&workspace, cx, 5), Some("failed"));
    answer(&workspace, cx, 1, pixels(4, 2));
    answer(&workspace, cx, 1, PreviewAnswer::Failed);
    assert_eq!(state(&workspace, cx, 5), Some("shown"));
}

/// Once the account syncs again, what was held or failed is asked for
/// again, never as the user's wish, and what is shown is not.
#[gpui::test]
fn a_new_sync_asks_again_for_what_is_missing(cx: &mut TestAppContext) {
    let (workspace, cx, heard) = shown(cx);
    answer(&workspace, cx, 1, PreviewAnswer::Failed);
    asked(&heard);
    let syncs = |cx: &mut VisualTestContext| {
        for state in [AccountState::Starting, AccountState::Syncing] {
            workspace.update(cx, |ws, cx| {
                ws.account_event(0, AccountEvent::State(state), cx);
                cx.notify();
            });
        }
        draw(cx);
        cx.run_until_parked();
    };
    syncs(cx);
    assert_eq!(asked(&heard), [(7, 1, false)]);
    answer(&workspace, cx, 1, pixels(4, 2));
    syncs(cx);
    assert_eq!(asked(&heard), []);
    assert_eq!(state(&workspace, cx, 5), Some("shown"));
}

/// A removed account's previews go, and a late answer brings none back.
#[gpui::test]
fn a_removed_account_keeps_no_previews(cx: &mut TestAppContext) {
    let (workspace, cx, _heard) = shown(cx);
    answer(&workspace, cx, 1, pixels(4, 2));
    let row = image_row(RowKey(5).0);
    let peek = |ws: &Workspace| ws.preview_state((0, RoomKey(1)), &row);
    workspace.update(cx, |ws, cx| {
        assert_eq!(peek(ws), Some("shown"));
        ws.account_removed(0, cx);
        assert_eq!(peek(ws), Some("loading"), "nothing is kept");
        ws.preview_answered(0, RoomKey(1), PREVIEW, pixels(4, 2), cx);
        assert_eq!(peek(ws), Some("loading"), "nothing is taken");
    });
}

/// Two accounts number their images apart, so one's answer is none for the
/// other's image of the same number, and what one shows goes with it alone.
#[gpui::test]
fn an_answer_counts_for_its_own_account(cx: &mut TestAppContext) {
    let (workspace, cx, _heard) = shown(cx);
    let row = image_row(5);
    let peek = |ws: &Workspace, account: usize| ws.preview_state((account, RoomKey(1)), &row);
    workspace.update(cx, |ws, cx| {
        let other = Arc::new(Hearing {
            acct: AcctId::new_random(),
            heard: Heard::default(),
        });
        ws.accounts.push(super::model(other, 1));
        ws.preview_answered(0, RoomKey(1), PREVIEW, pixels(4, 2), cx);
        assert_eq!((peek(ws, 0), peek(ws, 1)), (Some("shown"), Some("loading")));
        ws.preview_answered(1, RoomKey(1), PREVIEW, PreviewAnswer::Held, cx);
        assert_eq!((peek(ws, 0), peek(ws, 1)), (Some("shown"), Some("held")));
        ws.account_removed(0, cx);
        assert_eq!((peek(ws, 0), peek(ws, 1)), (Some("loading"), Some("held")));
    });
}
