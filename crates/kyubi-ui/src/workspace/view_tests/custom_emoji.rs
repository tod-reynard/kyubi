// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! View tests of custom emoji and stickers (`custom_emoji.rs`,
//! `stickers.rs`, D510 to D512), with a fake account that has two image
//! packs: which pictures drawing asks for, what a reaction is called, what
//! the picker and the `:` menu offer and put in the draft, and how a sticker
//! goes out and waits for its questions.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use eyeball_im::VectorDiff;
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use kyubi_core::layout::{OpenKind, PanelId};
use kyubi_feature_api::registry::Modules;
use kyubi_matrix::account::actor::{
    AccountEvent, AccountHandle, AccountState, ActorGone, Command, SendError, StickerSend,
};
use kyubi_matrix::account::image_packs::{ImagePack, PackImage, Stated};
use kyubi_matrix::account::mentions::{DraftText, MentionTo};
use kyubi_matrix::account::one_line::{Run, RunStyle};
use kyubi_matrix::account::previews::{PreviewAnswer, PreviewKey, PreviewPixels};
use kyubi_matrix::account::rows::{
    QuoteShown, QuoteText, Reaction, ReplyPreview, RoomKey, RowEmoji, RowKey, TimelineRow,
};
use kyubi_matrix::account::send_as::Target;
use kyubi_matrix::account::threads::ThreadKey;
use kyubi_matrix::account::unread::{ReceiptAnswer, ReceiptAt, UnreadCommand};
use kyubi_matrix::storage::AcctId;

use super::super::Workspace;
use super::super::drafts::ReplyTo;
use super::super::quotes::words;
use super::rich::{draw, html_row, status};
use super::{BELL, draft, feed, message_row, thread_waiting, waiting, workspace};
use crate::accounts::{self, composer};
use crate::snapshot::{EmojiPickerSnap, ModelSnap};
use crate::workspace::custom_emoji::ReactionKey;
use crate::workspace::emoji_large::Large;
use crate::workspace::emoji_picker_actions as emoji;

const WAVE: &str = "mxc://example.org/wave";

/// What the fake account was asked, and what it answers.
#[derive(Default)]
struct Asked {
    /// The rooms whose packs were asked for.
    packs: Vec<RoomKey>,
    /// Those whose packs were looked for in what the account holds alone.
    held: Vec<RoomKey>,
    /// How often it was to look at its counts of reactions again.
    looks: usize,
    /// The pictures asked for, with the room each is shown in.
    pictures: Vec<(PreviewKey, RoomKey)>,
    /// The pictures that were to play, and whether they were pressed.
    plays: Vec<(PreviewKey, bool)>,
    texts: Vec<DraftText>,
    reactions: Vec<(RowKey, String)>,
    stickers: Vec<Sent>,
    /// What the next stickers are answered with; then they are queued.
    refusals: Vec<SendError>,
}

/// A sticker as the account got it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Sent {
    name: String,
    answers: Option<RowKey>,
    thread: Option<ThreadKey>,
    /// Whether it notifies the person it answers (D695).
    notify: bool,
    send_confirmed: bool,
    row_confirmed: bool,
    /// Whether the user agreed to write under the thread's first message.
    root_confirmed: bool,
}

struct Account {
    acct: AcctId,
    asked: Arc<Mutex<Asked>>,
}

fn lock(asked: &Mutex<Asked>) -> MutexGuard<'_, Asked> {
    asked.lock().expect("one test")
}

impl AccountHandle for Account {
    fn acct(&self) -> AcctId {
        self.acct
    }

    fn command(&self, command: Command) -> Result<(), ActorGone> {
        let mut asked = lock(&self.asked);
        match command {
            Command::LoadImagePacks { room, .. } => asked.packs.push(room),
            Command::HeldImagePacks { room } => asked.held.push(room),
            Command::LookAtReactionUses => asked.looks += 1,
            Command::LoadPreviews { wants } => {
                let wants = wants.iter().map(|want| (want.preview, want.room));
                asked.pictures.extend(wants);
            }
            Command::PlayImage { want, .. } => {
                asked.plays.push((want.preview, want.pressed));
            }
            Command::SendText { body, done, .. } => {
                asked.texts.push(body);
                let _answered = done.send(Ok(()));
            }
            Command::React { row, key, .. } => asked.reactions.push((row, key)),
            // The room has no receipt.
            Command::Unread(UnreadCommand::Receipt { done, .. }) => {
                let _answered = done.send(ReceiptAnswer {
                    at: ReceiptAt::Never,
                    newest: None,
                });
            }
            Command::SendSticker(StickerSend {
                send_as,
                target,
                thread,
                answers,
                image,
                notify,
                confirmed,
                done,
                ..
            }) => {
                assert_eq!((send_as.acct, target.acct), (self.acct, self.acct));
                asked.stickers.push(Sent {
                    name: image.shortcode.to_string(),
                    answers,
                    root_confirmed: thread.as_ref().is_some_and(|to| to.confirmed),
                    thread: thread.map(|to| to.thread),
                    notify,
                    send_confirmed: send_as.confirmed_for == Some(self.acct),
                    row_confirmed: confirmed,
                });
                let refusal = (!asked.refusals.is_empty()).then(|| asked.refusals.remove(0));
                let _answered = done.send(refusal.map_or(Ok(()), Err));
            }
            _ => {}
        }
        Ok(())
    }

    fn busy(&self) -> usize {
        0
    }
}

pub(super) fn image(key: u64, name: &str, emoji: bool, sticker: bool) -> PackImage {
    PackImage {
        uri: format!("mxc://example.org/{name}").into(),
        picture: PreviewKey(key),
        shortcode: name.into(),
        description: format!("a {name}").into(),
        emoji,
        sticker,
        stated: Stated::default(),
    }
}

/// The account's own pack, with an emoji and a sticker, and the room's.
fn packs() -> Vec<ImagePack> {
    vec![
        ImagePack {
            name: None,
            own: true,
            images: Arc::new([image(1, "wave", true, false), image(2, "nap", false, true)]),
        },
        ImagePack {
            name: Some("Foxes".into()),
            own: false,
            images: Arc::new([
                image(3, "fox", true, true),
                // Unicode has a short code of this name.
                image(4, "tada", true, false),
            ]),
        },
    ]
}

struct Window<'a> {
    workspace: Entity<Workspace>,
    cx: &'a mut VisualTestContext,
    asked: Arc<Mutex<Asked>>,
    acct: AcctId,
}

impl<'a> Window<'a> {
    /// A window on room 1 of the account, whose packs have not come.
    fn new(cx: &'a mut TestAppContext) -> Self {
        super::super::rich_rows::forget_prepared();
        let asked = Arc::<Mutex<Asked>>::default();
        let acct = AcctId::new_random();
        let handle = Account {
            acct,
            asked: Arc::clone(&asked),
        };
        let (workspace, cx) = workspace(cx, Arc::new(handle));
        workspace.update_in(cx, |ws, window, cx| {
            ws.open_room(0, RoomKey(1), OpenKind::Target, window, cx);
            ws.features.watch(0, RoomKey(1));
        });
        cx.run_until_parked();
        Self {
            workspace,
            cx,
            asked,
            acct,
        }
    }

    /// The same with its packs.
    fn with_packs(cx: &'a mut TestAppContext) -> Self {
        let mut window = Self::new(cx);
        window.packs_come(packs());
        window
    }

    fn asked(&self) -> MutexGuard<'_, Asked> {
        lock(&self.asked)
    }

    fn event(&mut self, event: AccountEvent) {
        self.workspace.update(self.cx, |ws, cx| {
            ws.account_event(0, event, cx);
            cx.notify();
        });
        draw(self.cx);
        self.cx.run_until_parked();
    }

    fn packs_come(&mut self, packs: Vec<ImagePack>) {
        let room = RoomKey(1);
        self.event(AccountEvent::ImagePacks { room, packs });
    }

    fn picture_comes(&mut self, picture: u64, answer: PreviewAnswer) {
        self.event(AccountEvent::Preview {
            preview: PreviewKey(picture),
            room: RoomKey(1),
            answer,
        });
    }

    fn focused(&mut self) -> PanelId {
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| workspace.read(cx).layout.focused_panel())
    }

    fn write(&mut self) {
        self.workspace.update_in(self.cx, |ws, window, cx| {
            let at = ws.messages_at(ws.layout.focused_panel());
            ws.focus_composer_at(at.expect("a composer"), window, cx);
        });
        self.cx.run_until_parked();
    }

    /// Types `text` as a person does, a letter at a time.
    fn typed(&mut self, text: &str) {
        for letter in text.chars() {
            self.cx.simulate_input(&letter.to_string());
            self.cx.run_until_parked();
        }
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn click(&mut self, name: &'static str) {
        let bounds = self.cx.debug_bounds(name);
        let at = bounds.unwrap_or_else(|| panic!("{name} is not drawn"));
        self.cx.simulate_click(at.center(), Modifiers::none());
        self.cx.run_until_parked();
    }

    fn text(&mut self) -> String {
        let panel = self.focused();
        draft(&self.workspace, self.cx, panel, false)
    }

    fn picker(&mut self) -> Option<EmojiPickerSnap> {
        let panel = self.focused();
        let workspace = &self.workspace;
        self.cx
            .update(|_, cx| match workspace.read(cx).panel_model(panel, cx) {
                Some(
                    ModelSnap::Timeline { emoji_picker, .. }
                    | ModelSnap::Thread { emoji_picker, .. },
                ) => emoji_picker.map(|picker| *picker),
                _ => None,
            })
    }

    /// What the open picker shows, the category and what is selected.
    fn picked(&mut self) -> (&'static str, Option<String>, Option<String>) {
        let picker = self.picker().expect("a picker");
        (picker.shows, picker.category, picker.selected)
    }

    fn offered(&mut self) -> Vec<String> {
        let panel = self.focused();
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let menu = workspace.read(cx).completion_snap(panel.raw());
            menu.map_or_default(|menu| menu.entries)
        })
    }

    fn rows(&mut self, rows: Vec<TimelineRow>) {
        let diffs = rows
            .into_iter()
            .map(|value| VectorDiff::PushBack { value })
            .collect();
        feed(&self.workspace, self.cx, diffs);
        draw(self.cx);
        self.cx.run_until_parked();
        // Once more, with the bodies parsed.
        draw(self.cx);
        self.cx.run_until_parked();
    }

    /// Has the draft answer row 5, `pooled` as confirmed.
    fn reply_to_5(&mut self) {
        let panel = self.focused().raw();
        let target = Target {
            acct: self.acct,
            room: RoomKey(1),
        };
        self.workspace.update(self.cx, |ws, _| {
            ws.timeline_ui.entry(panel).or_default().reply_to = Some(ReplyTo::of(5, target));
        });
    }

    fn reply_to(&mut self) -> Option<RowKey> {
        let panel = self.focused().raw();
        let workspace = &self.workspace;
        self.cx.update(|_, cx| {
            let ui = workspace.read(cx).timeline_ui.get(&panel)?;
            ui.reply_to.map(|reply| reply.row)
        })
    }

    fn status(&mut self) -> Option<String> {
        status(&self.workspace, self.cx)
    }
}

/// A picture of 4 by 4 pixels.
fn pixels() -> PreviewAnswer {
    PreviewAnswer::Loaded(PreviewPixels {
        width: 4,
        height: 4,
        rgba: vec![200; 64],
        moves: None,
    })
}

/// A message with the emoji `WAVE`, picture 1, in its text, inside `around`.
fn emoji_row(key: u64, around: (&str, &str)) -> TimelineRow {
    let (before, after) = around;
    let html = format!(
        "<p>hi {before}<img data-mx-emoticon src=\"{WAVE}\" alt=\":wave:\" title=\":wave:\" \
         height=\"32\">{after} there</p>"
    );
    let mut row = html_row(key, "hi :wave: there", &html);
    if let Some(source) = row.source.as_mut().and_then(Arc::get_mut) {
        source.emoji = Arc::new([RowEmoji {
            uri: WAVE.into(),
            preview: PreviewKey(1),
        }]);
    }
    row
}

fn sent(name: &str) -> Sent {
    Sent {
        name: name.to_owned(),
        answers: None,
        thread: None,
        notify: true,
        send_confirmed: false,
        row_confirmed: false,
        root_confirmed: false,
    }
}

/// Drawing a message asks for the picture of its custom emoji once, for the
/// room it is in. One in a masked spoiler is asked for when it is revealed.
#[gpui::test]
fn a_custom_emoji_is_asked_for_when_it_is_drawn(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.rows(vec![emoji_row(
        5,
        ("<span data-mx-spoiler=\"\">", "</span>"),
    )]);
    assert!(w.asked().pictures.is_empty(), "it is masked");
    w.cx.dispatch_action(accounts::SelectRow { row: 5 });
    // Nor for the card of the message's emoji (D514).
    w.cx.dispatch_action(accounts::ShowEmoji);
    w.cx.run_until_parked();
    assert_eq!(
        w.status().as_deref(),
        Some("The selected message has no emoji")
    );
    assert!(w.asked().pictures.is_empty(), "still masked");
    w.cx.dispatch_action(super::super::rich_text_actions::ToggleSpoilers::default());
    w.cx.run_until_parked();
    draw(w.cx);
    w.cx.run_until_parked();
    let one = [(PreviewKey(1), RoomKey(1))];
    assert_eq!(w.asked().pictures, one);
    w.rows(vec![emoji_row(6, ("", ""))]);
    assert_eq!(w.asked().pictures, one, "asked for once");
    assert!(w.asked().packs.is_empty(), "a message names its emoji");
    // Each answer is drawn: the picture, and the name in its place.
    for answer in [pixels(), PreviewAnswer::Failed] {
        w.picture_comes(1, answer);
    }
}

/// The custom emoji of a message play while it is selected (D750), once the
/// selection rested on it, and stand still in the others.
#[gpui::test]
fn the_emoji_of_the_selected_message_play(cx: &mut TestAppContext) {
    cx.update(|cx| crate::features::install(Modules::collect(), cx));
    let mut w = Window::new(cx);
    w.cx.update(|window, cx| {
        crate::os_window::pretend_less_motion(false, cx);
        window.activate_window();
    });
    super::motions::set(&w.workspace, w.cx, "hover");
    w.rows(vec![
        emoji_row(5, ("", "")),
        html_row(6, "hello", "<p>hello</p>"),
    ]);
    w.picture_comes(1, pixels());
    let wait = |w: &mut Window<'_>| {
        draw(w.cx);
        w.cx.executor().advance_clock(Duration::from_millis(200));
        w.cx.run_until_parked();
    };
    w.cx.dispatch_action(accounts::SelectRow { row: 6 });
    wait(&mut w);
    assert!(w.asked().plays.is_empty(), "another is selected");
    w.cx.dispatch_action(accounts::SelectRow { row: 5 });
    wait(&mut w);
    assert_eq!(w.asked().plays, [(PreviewKey(1), false)]);
}

/// A run of a quote's line that says `text`, with picture `picture` for a
/// custom emoji.
fn run(text: &str, style: RunStyle, picture: Option<u64>) -> Run {
    Run {
        text: text.into(),
        style,
        picture: picture.map(|key| RowEmoji {
            uri: format!("mxc://example.org/{key}").into(),
            preview: PreviewKey(key),
        }),
    }
}

/// The line over a reply asks for the pictures of its custom emoji as a
/// message does, but never for one that a spoiler covers or that the line has
/// no room for, and says its words with each spoiler masked (D696). No emoji
/// under a spoiler is drawn (B1069). Where a picture can't be had its name
/// stands.
#[gpui::test]
fn a_quote_draws_its_custom_emoji(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let plain = RunStyle::default();
    let covered = RunStyle {
        spoiler: true,
        ..plain
    };
    let bold = RunStyle {
        bold: true,
        ..plain
    };
    let quote = ReplyPreview {
        shown: QuoteShown::Own,
        sender_name: "Dave".to_owned(),
        text: Some(QuoteText::Line(Arc::new([
            run("hi ", plain, None),
            run(":wave:", bold, Some(1)),
            run(" the \u{1f98a} butler ", covered, None),
            run(":fox:", covered, Some(3)),
            run(&" and so on".repeat(200), plain, None),
            run(":tada:", plain, Some(4)),
        ]))),
        ..ReplyPreview::default()
    };
    assert_eq!(
        words(&quote),
        format!("hi :wave:(spoiler){}:tada:", " and so on".repeat(200))
    );
    let _before = crate::emoji::drawn::take();
    w.rows(vec![TimelineRow {
        reply: Some(Arc::new(quote)),
        ..message_row(5, false)
    }]);
    let place = crate::emoji::PLACE;
    let line = |texts: &BTreeSet<String>| {
        let mut lines = texts.iter().filter(|text| text.contains("and so on"));
        lines.next().cloned().expect("the quote is drawn")
    };
    assert!(
        line(&crate::emoji::drawn::take()).starts_with(&format!("hi {place} the {place} butler"))
    );
    // The last stands past the cut.
    assert_eq!(w.asked().pictures, [(PreviewKey(1), RoomKey(1))]);
    w.picture_comes(1, PreviewAnswer::Failed);
    let _before = crate::emoji::drawn::take();
    draw(w.cx);
    assert!(
        line(&crate::emoji::drawn::take()).starts_with(&format!("hi :wave: the {place} butler"))
    );
    assert_eq!(w.asked().pictures.len(), 1, "asked for once");
}

/// A custom emoji is shown large with its picture, its name and that it is
/// one, and one whose picture is not there by its name alone; one in a
/// masked spoiler is not listed (D514).
#[gpui::test]
fn a_custom_emoji_is_shown_large(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let around = ("\u{1f389} <span data-mx-spoiler=\"\">\u{1f98a}</span> ", "");
    let row = emoji_row(5, around);
    w.rows(vec![row.clone()]);
    let panel = w.focused().raw();
    let listed = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| {
            let emoji = workspace.read(cx).emoji_of(panel, (0, RoomKey(1)), &row);
            let said = |one: &Large| (one.label(), one.key.is_picture());
            emoji.iter().map(said).collect::<Vec<_>>()
        })
    };
    let expected = |picture| {
        vec![
            ("party popper, :tada:".to_owned(), false),
            (":wave:, Custom emoji".to_owned(), picture),
        ]
    };
    assert_eq!(listed(&mut w), expected(true), "on its way");
    w.picture_comes(1, PreviewAnswer::Failed);
    assert_eq!(listed(&mut w), expected(false));
}

/// A reaction whose key is a picture is asked for with the packs that name
/// it, and is called by its name, never by its address.
#[gpui::test]
fn a_custom_reaction_is_called_by_its_name(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let mut row = message_row(5, false);
    row.reactions = vec![Reaction {
        key: WAVE.to_owned(),
        count: 2,
        own: true,
        people: Vec::new(),
        image: Some(PreviewKey(1)),
    }];
    let reaction = row.reactions[0].clone();
    w.rows(vec![row]);
    assert_eq!(w.asked().pictures, [(PreviewKey(1), RoomKey(1))]);
    assert_eq!(w.asked().packs, [RoomKey(1)]);
    let named = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| {
            let key = workspace.read(cx).reaction_key(0, RoomKey(1), &reaction);
            (key.name.to_string(), key.is_picture())
        })
    };
    assert_eq!(named(&mut w), ("custom emoji".to_owned(), true));
    w.packs_come(packs());
    assert_eq!(named(&mut w), (":wave:".to_owned(), true));
    w.picture_comes(1, PreviewAnswer::Failed);
    assert_eq!(named(&mut w), (":wave:".to_owned(), false));
    assert_eq!(w.asked().packs, [RoomKey(1)], "asked for once");
    // An address that is no valid one names a homeserver all the same.
    for key in ["mxc://example.org/cat.png", " MXC://example.org/a#b"] {
        let mut near = reaction.clone();
        near.key = key.to_owned();
        near.image = None;
        assert_eq!(ReactionKey::named(&near).name, "custom emoji");
    }
}

/// While the account was away its packs came from its store alone, so they
/// are asked for again once it syncs (B511).
#[gpui::test]
fn packs_are_asked_for_again_after_a_sync(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    let mut row = message_row(5, false);
    row.reactions = vec![Reaction {
        key: WAVE.to_owned(),
        count: 1,
        own: false,
        people: Vec::new(),
        image: Some(PreviewKey(1)),
    }];
    w.rows(vec![row]);
    w.packs_come(Vec::new());
    assert_eq!(w.asked().packs, [RoomKey(1)]);
    for state in [AccountState::Offline, AccountState::Syncing] {
        w.event(AccountEvent::State(state));
    }
    draw(w.cx);
    w.cx.run_until_parked();
    assert_eq!(w.asked().packs, [RoomKey(1); 2]);
}

/// The picker lists the packs' emoji by pack behind the recent ones. One
/// goes to the draft as a unit that names the picture, and is sent as one.
#[gpui::test]
fn a_custom_emoji_goes_to_the_draft(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    w.write();
    w.typed("ab");
    w.keys("left secondary-e");
    assert_eq!(w.asked().packs, [RoomKey(1)], "opening asks for news");
    w.keys("ctrl-pagedown");
    let own = Some("Your pack".to_owned());
    assert_eq!(w.picked(), ("emoji", own, Some(":wave:".to_owned())));
    w.keys("ctrl-pagedown right");
    let foxes = Some("Foxes".to_owned());
    assert_eq!(w.picked(), ("emoji", foxes, Some(":tada:".to_owned())));
    w.keys("ctrl-pagedown");
    let smileys = Some("Smileys and emotion".to_owned());
    assert_eq!(w.picked().1, smileys);
    // One button stands for every pack.
    w.click("emoji-category-1");
    w.keys("enter");
    assert_eq!((w.text().as_str(), w.picker()), ("a:wave:b", None));
    w.keys("enter");
    let texts = w.asked().texts.clone();
    let [text] = texts.as_slice() else {
        panic!("one message, not {texts:?}");
    };
    let mentions: Vec<_> = text
        .mentions
        .iter()
        .map(|m| (m.range.clone(), &m.to))
        .collect();
    assert_eq!(mentions, [(1..7, &MentionTo::Emoji(WAVE.to_owned()))]);
}

/// The filter finds pictures by their name and by what they show.
#[gpui::test]
fn the_filter_finds_pictures(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    w.write();
    w.keys("secondary-e");
    w.typed("tada");
    let found = w.picker().expect("a picker");
    assert_eq!((found.listed, found.selected.as_deref()), (2, Some("🎉")));
    assert!(!found.picture);
    w.keys("right");
    let custom = w.picker().expect("a picker");
    assert_eq!(custom.selected.as_deref(), Some(":tada:"));
    assert_eq!(custom.category.as_deref(), Some("Foxes"));
    assert!(custom.picture);
    w.keys("secondary-e secondary-a");
    w.typed("a nap");
    assert_eq!(w.picked().2.as_deref(), Some(":nap:"));
    w.keys("secondary-a");
    w.typed("wave");
    assert_eq!(w.picker().expect("a picker").listed, 0, "no sticker");
}

/// Packs that come while the picker is open are listed at once, and what
/// was selected stays selected.
#[gpui::test]
fn packs_come_to_an_open_picker(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.write();
    w.keys("secondary-e ctrl-pagedown right");
    let before = w.picker().expect("a picker");
    w.packs_come(packs());
    let after = w.picker().expect("a picker");
    assert_eq!(after.listed, before.listed + 3);
    assert_eq!(
        (after.category, after.selected),
        (before.category, before.selected)
    );
    w.keys("ctrl-pageup");
    assert_eq!(w.picked().1.as_deref(), Some("Foxes"));
    let mut turned = packs();
    turned.reverse();
    w.packs_come(turned);
    assert_eq!(w.picked().2.as_deref(), Some(":fox:"));
}

/// The `:` menu offers a pack's emoji behind Unicode's as good, with its pack; a
/// code typed whole is Unicode's first, and then a pack's.
#[gpui::test]
fn a_short_code_completes_a_custom_emoji(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    w.write();
    w.typed(":tad");
    assert_eq!(w.asked().packs, [RoomKey(1)], "the menu asks for news");
    // Unicode has a stadium too, which only has it inside.
    let offered = w.offered();
    assert_eq!(offered[..2], ["🎉, tada", ":tada:, Foxes"]);
    assert_eq!(offered.len(), 3);
    w.keys("down enter");
    assert_eq!(w.text(), ":tada: ");
    w.typed(":tada:");
    assert_eq!(w.text(), ":tada: 🎉");
    w.typed(" :fox: :nap:");
    assert_eq!(w.text(), ":tada: 🎉 :fox: :nap:");
    w.keys("enter");
    let texts = w.asked().texts.clone();
    let mentions: Vec<_> = texts[0].mentions.iter().map(|m| m.to.clone()).collect();
    let emoji = |name| MentionTo::Emoji(format!("mxc://example.org/{name}"));
    let units = [emoji("tada"), emoji("fox")];
    assert_eq!(mentions, units, "a sticker is no emoji");
}

/// A reaction may be a pack's emoji, and is its address; it is no sticker.
#[gpui::test]
fn a_custom_emoji_is_a_reaction(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    w.rows(vec![message_row(5, false)]);
    w.cx.dispatch_action(accounts::SelectRow { row: 5 });
    w.keys("+");
    w.keys("secondary-e");
    assert_eq!(w.picked().0, "emoji");
    assert_eq!(
        w.status().as_deref(),
        Some("Refused: a reaction is an emoji")
    );
    w.keys("ctrl-pagedown");
    let custom = w.picker().expect("a picker").selected;
    assert_eq!(custom.as_deref(), Some(":wave:"));
    w.keys("enter");
    assert_eq!(w.asked().reactions, [(RowKey(5), WAVE.to_owned())]);
}

/// A sticker is sent as it is taken, by key and by mouse, answers what the
/// draft answers, and leaves the draft's text alone.
#[gpui::test]
fn a_sticker_is_sent_as_it_is_taken(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    w.rows(vec![message_row(5, false)]);
    w.write();
    w.typed("later");
    w.reply_to_5();
    // The reply's bell holds for it as for a text (D695).
    w.keys(&format!("{BELL} secondary-e secondary-e"));
    let own = Some("Your pack".to_owned());
    assert_eq!(w.picked(), ("stickers", own, Some(":nap:".to_owned())));
    w.keys("enter");
    assert_eq!(w.picker(), None);
    let mut answer = sent("nap");
    answer.answers = Some(RowKey(5));
    answer.notify = false;
    assert_eq!(w.asked().stickers, [answer]);
    assert_eq!((w.text().as_str(), w.reply_to()), ("later", None));

    w.asked().stickers.clear();
    w.cx.dispatch_action(composer::PickSticker);
    w.cx.run_until_parked();
    w.click("emoji-side-emoji");
    assert_eq!(w.picked().0, "emoji");
    w.click("emoji-side-stickers");
    w.click("emoji-1-0");
    assert_eq!(w.asked().stickers, [sent("fox")]);
    assert_eq!(w.text(), "later");
}

/// A sticker sent from further up goes to the end, as a message does (D521).
#[gpui::test]
fn a_sticker_brings_the_view_to_the_end(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    w.rows((1..=80).map(|k| message_row(k, false)).collect());
    w.keys("escape g g");
    let panel = w.focused().raw();
    let at_tail = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| workspace.read(cx).lists.at_tail(panel))
    };
    assert!(!at_tail(&mut w));
    w.write();
    w.keys("secondary-e secondary-e enter");
    assert_eq!(w.asked().stickers.len(), 1);
    assert!(at_tail(&mut w));
}

/// `writing.composer.confirm_send` asks about a sticker as about a message, in a
/// room and in a thread; one sent meanwhile is refused.
#[gpui::test]
fn a_sticker_waits_for_its_confirmation(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    w.write();
    w.asked().refusals = vec![SendError::ConfirmSend];
    let keep = emoji::Take {
        keep_open: true,
        ..emoji::Take::default()
    };
    w.cx.dispatch_action(composer::PickSticker);
    w.cx.run_until_parked();
    w.cx.dispatch_action(keep);
    w.cx.run_until_parked();
    let (what, text) = waiting(&w.workspace, w.cx).expect("it waits");
    assert_eq!(what, "sticker");
    assert!(text.contains("Account 1"), "{text}");
    assert_eq!(w.picker(), None, "the question is not under the picker");
    w.keys("enter");
    let mut confirmed = sent("nap");
    confirmed.send_confirmed = true;
    assert_eq!(w.asked().stickers, [sent("nap"), confirmed]);
    assert_eq!(waiting(&w.workspace, w.cx), None);
}

/// In a thread whose root another account's keys decrypted, the user is
/// asked first, and then `writing.composer.confirm_send` asks.
#[gpui::test]
fn a_sticker_in_a_thread_asks_for_its_root(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    w.workspace.update_in(w.cx, |ws, window, cx| {
        let from = ws.layout.focused_panel();
        ws.open_thread(from, 0, RoomKey(1), ThreadKey(7), window, cx);
    });
    w.cx.run_until_parked();
    w.write();
    w.asked().refusals = vec![SendError::RootNeedsConfirmation, SendError::ConfirmSend];
    w.keys("secondary-e secondary-e enter");
    let asks = |w: &mut Window<'_>| thread_waiting(&w.workspace, w.cx).map(|(what, _)| what);
    assert_eq!(asks(&mut w).as_deref(), Some("pooled_thread_reply"));
    w.keys("enter");
    assert_eq!(asks(&mut w).as_deref(), Some("sticker"));
    w.keys("enter");
    assert_eq!(asks(&mut w), None);
    let to = |send_confirmed, root_confirmed| Sent {
        thread: Some(ThreadKey(7)),
        send_confirmed,
        root_confirmed,
        ..sent("nap")
    };
    assert_eq!(
        w.asked().stickers,
        [to(false, false), to(false, true), to(true, true)]
    );
}

/// Where no pack has a sticker the picker says where they come from, and
/// takes nothing.
#[gpui::test]
fn a_room_without_stickers_says_so(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    w.write();
    w.keys("secondary-e secondary-e");
    assert_eq!(w.picked(), ("stickers", None, None));
    w.keys("enter ctrl-pagedown down");
    assert_eq!(
        w.status().as_deref(),
        Some("Refused: select a sticker first")
    );
    assert_eq!(w.asked().stickers, []);
}

/// The settings of room 1 as its actor answers them.
pub(super) fn quick_settings(list: &[&str], most: u8) -> AccountEvent {
    use kyubi_matrix::account::room_settings::RoomSettingValues;
    let values = RoomSettingValues(vec![
        (
            "messages.reactions.quick".to_owned(),
            Some(serde_json::json!(list)),
        ),
        (
            "messages.reactions.most_used".to_owned(),
            Some(serde_json::json!(most)),
        ),
    ]);
    AccountEvent::RoomSettings {
        room: RoomKey(1),
        in_thread: values.clone(),
        values,
    }
}

const PARTY: &str = "\u{1f389}";
const EYES: &str = "\u{1f440}";
const FOX: &str = "mxc://example.org/fox";

/// The quick reactions are the user's list, a custom one by its name in the
/// room's packs, and behind it what the account sent most. An entry that is
/// not to be had keeps its place and says so (D515, QR-1 to QR-4).
#[gpui::test]
fn the_quick_reactions_are_the_user_s(cx: &mut TestAppContext) {
    let mut w = Window::new(cx);
    // Without settings: the ones there always were, and nothing counted.
    let thumb = "\u{1f44d}";
    w.rows(vec![message_row(5, false)]);
    assert_eq!(
        quick(&mut w),
        [(thumb, 1), ("\u{2764}\u{fe0f}", 2), ("\u{1f44e}", 3)].map(at)
    );
    assert!(w.asked().held.is_empty(), "no entry needs them");
    // The room may have a list of its own, so no key sends by another.
    w.cx.dispatch_action(accounts::SelectRow { row: 5 });
    w.cx.dispatch_action(accounts::QuickReact { nth: 1 });
    w.cx.run_until_parked();
    let unread = "Refused: the settings of this room are not read yet";
    assert_eq!(w.status().as_deref(), Some(unread));

    // A most used custom emoji is looked up in what the account holds: no
    // homeserver is asked for packs that nobody named.
    w.event(AccountEvent::ReactionUses(vec![FOX.into()]));
    assert_eq!(quick(&mut w).len(), 3);
    w.cx.run_until_parked();
    assert_eq!(w.asked().held, [RoomKey(1)]);
    assert_eq!(w.asked().packs, []);
    w.event(AccountEvent::ReactionUses(Vec::new()));

    // A name no emoji of Unicode's has needs the room's packs, once.
    w.event(quick_settings(&[":fox:", "nap", ":tada:"], 2));
    assert_eq!(quick(&mut w), [at((PARTY, 3))]);
    w.cx.run_until_parked();
    assert_eq!(w.asked().packs, [RoomKey(1)]);
    w.packs_come(packs());
    // `nap` is a sticker alone, and Unicode's own `:tada:` goes first.
    let list = [(FOX, 1), (PARTY, 3)].map(at);
    assert_eq!(quick(&mut w), list);

    // Of the most used, the first two that the room has and the list lacks.
    let used = [
        PARTY,
        "mxc://example.org/elsewhere",
        EYES,
        FOX,
        thumb,
        "\u{1f600}",
    ];
    w.event(AccountEvent::ReactionUses(used.map(Into::into).to_vec()));
    let all: Vec<_> = list
        .iter()
        .cloned()
        .chain([(EYES.to_owned(), None), (thumb.to_owned(), None)])
        .collect();
    assert_eq!(quick(&mut w), all);

    // Each key sends the entry of its place, or says why not.
    for (nth, key) in [(1, FOX), (3, PARTY)] {
        w.cx.dispatch_action(accounts::QuickReact { nth });
        w.cx.run_until_parked();
        assert_eq!(
            w.asked().reactions.last(),
            Some(&(RowKey(5), key.to_owned()))
        );
    }
    for nth in [0, 2, 5] {
        w.cx.dispatch_action(accounts::QuickReact { nth });
        w.cx.run_until_parked();
        let why = format!("Refused: quick reaction {nth} is not set, or this room lacks it");
        assert_eq!(w.status(), Some(why));
    }
    assert_eq!(w.asked().reactions.len(), 2);
    assert_eq!(w.asked().packs, [RoomKey(1)], "once for a room");
    assert_eq!(w.asked().held, [RoomKey(1)]);
    // Any settings may turn the counting off.
    let looks = w.asked().looks;
    w.workspace.update(w.cx, Workspace::refresh_features);
    assert_eq!(w.asked().looks, looks + 1);
}

fn at((key, nth): (&str, usize)) -> (String, Option<usize>) {
    (key.to_owned(), Some(nth))
}

/// The quick reactions offered in room 1, each with its place in the list.
fn quick(w: &mut Window<'_>) -> Vec<(String, Option<usize>)> {
    let workspace = &w.workspace;
    w.cx.update(|_, cx| {
        let ws = workspace.read(cx);
        let at = ws.messages_at(ws.layout.focused_panel()).expect("a room");
        let quick = ws.quick_reactions(at, std::iter::empty(), cx).into_iter();
        quick.map(|one| (one.key, one.nth)).collect()
    })
}

/// A message's menu has them at the top, those the account sent marked. It
/// opens on its first entry, `up` leads to them, and the pointer and the keys
/// send them alike (D515, QR-8).
#[gpui::test]
fn a_message_s_menu_starts_with_the_quick_reactions(cx: &mut TestAppContext) {
    use crate::workspace::context_menu_actions as menu;
    let mut w = Window::with_packs(cx);
    w.event(quick_settings(&["fox", PARTY], 1));
    w.event(AccountEvent::ReactionUses(vec![EYES.into()]));
    let mut row = message_row(5, false);
    row.reactions = vec![Reaction {
        key: PARTY.to_owned(),
        count: 1,
        own: true,
        people: Vec::new(),
        image: None,
    }];
    w.rows(vec![row]);
    w.cx.dispatch_action(accounts::SelectRow { row: 5 });
    let open = |w: &mut Window<'_>| {
        w.cx.dispatch_action(menu::Open::default());
        w.cx.run_until_parked();
        draw(w.cx);
        w.cx.run_until_parked();
    };
    let shown = |w: &mut Window<'_>| {
        let workspace = &w.workspace;
        w.cx.update(|_, cx| {
            let menu = workspace.read(cx).menu.as_ref().expect("a menu");
            menu.read(cx).quick_shown()
        })
    };
    open(&mut w);
    let cells = [(FOX, false), (PARTY, true), (EYES, false)];
    let cells = cells.map(|(key, own)| (key.to_owned(), own)).to_vec();
    assert_eq!(shown(&mut w), (cells.clone(), None));
    // Past the ends nothing moves, and down goes back to the entries.
    for (keys, selected) in [
        ("up", Some(0)),
        ("left", Some(0)),
        ("right right right", Some(2)),
        ("down", None),
        ("right", None),
        ("up left right", Some(1)),
    ] {
        w.keys(keys);
        assert_eq!(shown(&mut w), (cells.clone(), selected), "{keys}");
    }
    w.keys("enter");
    assert_eq!(w.asked().reactions, [(RowKey(5), PARTY.to_owned())]);
    open(&mut w);
    w.click("menu-most_used.1");
    assert_eq!(
        w.asked().reactions.last(),
        Some(&(RowKey(5), EYES.to_owned()))
    );
    assert!(w.workspace.read_with(w.cx, |ws, _| ws.menu.is_none()));

    // A menu of something else has none.
    w.workspace.update_in(w.cx, |ws, window, cx| {
        let on = Some(menu::Subject::StatusBar);
        ws.open_menu(&menu::Open { on, at: None }, window, cx);
    });
    assert_eq!(shown(&mut w), (Vec::new(), None));
}

/// The picker starts with what the account sent most, without its tone and
/// behind what was picked in this window.
#[gpui::test]
fn the_picker_starts_with_the_most_used(cx: &mut TestAppContext) {
    let mut w = Window::with_packs(cx);
    let used = ["\u{1f44d}\u{1f3fd}", FOX, EYES];
    w.event(AccountEvent::ReactionUses(used.map(Into::into).to_vec()));
    w.write();
    w.cx.dispatch_action(composer::PickEmoji);
    w.cx.run_until_parked();
    let (_, category, selected) = w.picked();
    assert_eq!(category.as_deref(), Some("Recent and common"));
    assert_eq!(selected.as_deref(), Some("\u{1f44d}"));
    w.keys("right");
    assert_eq!(w.picked().2.as_deref(), Some(EYES));
}
