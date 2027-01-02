// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sounds and voice messages that play in their message (D851;
//! [ui-and-keyboard.md, Files in messages](../../../../docs/ui-and-keyboard.md#files-in-messages)).
//!
//! One plays at a time in a window, and it goes on while its panel shows the
//! room it is from. `media::Open` plays one, pauses it and goes on, and
//! `media::JumpInSound` jumps. What it plays with is the media viewer's
//! ([`super::player_page`]); only its place in the window is its own.

use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AnyElement, Context, FutureExt as _, InteractiveElement as _, IntoElement as _, MouseButton,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Task,
    WeakEntity, Window, div,
};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::actor::Command;
use kyubi_matrix::account::downloads::{FileKey, NotFetched};
use kyubi_matrix::account::rows::{FileKind, RoomKey, RowFile, RowKey};
use kyubi_matrix::account::streams::Streamed;
use kyubi_player::NotPlayed;
use kyubi_player::wire::Size;
use tokio::sync::{Notify, oneshot};

use super::Workspace;
use super::key_tip::Words;
use super::media::{actions, file_of};
use super::player_page::{Page, part, said_time, track, words};
use super::previews::in_words;
use super::status::StatusLine;
use crate::a11y::Pressable as _;
use crate::assets::{Icon, icon};
use crate::theme::{OUTLINE, PILL, RADIUS_CONTROL, scaled, spaced};

/// How often the bar of a sound that plays moves.
const MOVES: Duration = Duration::from_millis(250);
/// The room for the pictures of a file that is only heard.
const NO_ROOM: Size = Size {
    width: 2,
    height: 2,
};

/// The sound that was played last in a window.
pub(super) struct Sound {
    panel: PanelId,
    place: (usize, RoomKey, FileKey),
    /// None until the account has begun to fetch it.
    page: Option<Page>,
    /// Whether it is to stand once it has.
    paused: bool,
    /// Where it goes on then, if not at its start.
    resume: Option<u64>,
    /// The window it plays in, for a click on its bar.
    window: WeakEntity<Workspace>,
    _task: Task<()>,
}

impl Sound {
    /// Whether it is of `account`.
    pub(super) const fn is_of(&self, account: usize) -> bool {
        self.place.0 == account
    }

    /// Pauses it.
    pub(super) fn pause(&mut self) {
        self.paused = true;
        if let Some(page) = &mut self.page {
            page.pause();
        }
    }
}

impl Workspace {
    /// Plays the sound of message `row` in `panel`; pauses it where it plays,
    /// and goes on where it is paused.
    pub(super) fn play_sound(
        &mut self,
        panel: PanelId,
        row: RowKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let found = self.message_rows(panel).and_then(|(account, room, rows)| {
            let row = rows.iter().find(|r| r.key == row)?;
            Some((account, room, file_of(row)?.file))
        });
        let Some(place) = found else {
            return;
        };
        let mut resume = None;
        if let Some(sound) = self.media.sound.as_mut().filter(|s| s.place == place) {
            sound.panel = panel;
            resume = sound.page.as_ref().and_then(Page::cut_short);
            if resume.is_none() {
                if let Some(page) = &sound.page {
                    page.toggle();
                    self.look_at_sound(window, cx);
                } else {
                    sound.paused = !sound.paused;
                    self.data_revision += 1;
                    cx.notify();
                }
                return;
            }
        }
        let (account, room, file) = place;
        let (done, answer) = oneshot::channel();
        let play = Command::PlayFile { file, room, done };
        let asked = self
            .accounts
            .get(account)
            .filter(|model| !model.removed)
            .is_some_and(|model| model.handle.command(play).is_ok());
        if !asked {
            return self.say("Refused: the account is not connected", cx);
        }
        let task = cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await.unwrap_or(Err(NotFetched::Failed));
            let _closed = this.update_in(cx, |this, window, cx| {
                this.sound_came(answer, window, cx);
            });
        });
        self.media.sound = Some(Sound {
            panel,
            place,
            page: None,
            paused: false,
            resume,
            window: cx.weak_entity(),
            _task: task,
        });
        self.data_revision += 1;
        cx.notify();
    }

    /// Plays the sound that the account has begun to fetch.
    fn sound_came(
        &mut self,
        answer: Result<Streamed, NotFetched>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        let streamed = match answer {
            Ok(streamed) => streamed,
            Err(why) => {
                self.media.sound = None;
                self.say(StatusLine::failed(format!("Not played: {why}")), cx);
                return;
            }
        };
        let came = Arc::new(Notify::new());
        let news = Arc::clone(&came);
        let looks = cx.spawn_in(window, async move |this, cx| {
            loop {
                let moves = this.update_in(cx, Self::look_at_sound);
                let Ok(moves) = moves else {
                    return;
                };
                if moves {
                    let executor = cx.background_executor().clone();
                    // Too long without news is as good as news.
                    let _news = news.notified().with_timeout(MOVES, &executor).await;
                } else {
                    news.notified().await;
                }
            }
        });
        let volume = self.media.volume.audible();
        let page = Page::plays(streamed, NO_ROOM, volume, came, looks, cx);
        if page.is_none() {
            self.media.sound = None;
            return self.sound_failed(NotPlayed::Unavailable, cx);
        }
        if let Some(sound) = &mut self.media.sound {
            sound.page = page;
            if let (Some(page), Some(at)) = (&sound.page, sound.resume.take()) {
                page.resume(at);
            }
            if sound.paused {
                sound.pause();
            }
        }
    }

    /// Lets go of the sound once its panel shows another room, also of one
    /// that is paused or over. Called with each frame.
    pub(super) fn reconcile_sound(&mut self) {
        if !self.sound_is_here() {
            self.media.sound = None;
        }
    }

    /// Whether there is no sound, or its panel shows the room it is from.
    fn sound_is_here(&self) -> bool {
        self.media.sound.as_ref().is_none_or(|sound| {
            self.message_rows(sound.panel)
                .is_some_and(|(account, room, _)| (account, room) == (sound.place.0, sound.place.1))
        })
    }

    /// Nobody sees this workspace any more: its sound stands.
    pub(super) fn pause_sound(&mut self) {
        if let Some(sound) = &mut self.media.sound {
            sound.pause();
        }
    }

    /// Takes over how far the sound is. Whether it moves by itself.
    fn look_at_sound(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> bool {
        if !self.sound_is_here() {
            // Dropped here, it would take this very look with it.
            let gone = self.media.sound.take();
            cx.defer(move |_| drop(gone));
            return false;
        }
        let Some(page) = self.media.sound.as_mut().and_then(|s| s.page.as_mut()) else {
            return false;
        };
        let news = page.look(window, cx);
        let (moves, failed) = (page.moves(), page.failed());
        if let Some(why) = failed {
            let gone = self.media.sound.take();
            cx.defer(move |_| drop(gone));
            self.sound_failed(why, cx);
            return false;
        }
        if news {
            self.data_revision += 1;
            cx.notify();
        }
        moves
    }

    /// Says why a sound does not play.
    fn sound_failed(&mut self, why: NotPlayed, cx: &mut Context<'_, Self>) {
        let first = match why {
            NotPlayed::Altered => "The sound was stopped",
            why => words(why).0,
        };
        self.say(StatusLine::failed(first), cx);
    }

    /// `media::JumpInSound`: jumps in the sound that plays or is paused.
    pub(super) fn jump_in_sound(
        &mut self,
        by: &actions::JumpInSound,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(page) = self.media.sound.as_mut().and_then(|s| s.page.as_mut()) else {
            return self.say("Refused: no sound is being played", cx);
        };
        page.jump(i64::from(by.seconds) * 1_000_000);
        self.look_at_sound(window, cx);
    }

    /// Whether a sound plays or is paused.
    pub(super) const fn has_sound(&self) -> bool {
        self.media.sound.is_some()
    }

    /// How the sound at `place` is doing, if it is the one played last.
    pub(super) fn sound_state(&self, place: (usize, RoomKey, FileKey)) -> Option<&'static str> {
        let sound = self.media.sound.as_ref().filter(|s| s.place == place)?;
        let waits = if sound.paused { "paused" } else { "waiting" };
        Some(sound.page.as_ref().map_or(waits, Page::name))
    }

    /// The card of a sound: play or pause, its name and size, and a bar with
    /// the time.
    pub(super) fn sound_card(
        &self,
        p: u64,
        (account, room): (usize, RoomKey),
        key: RowKey,
        file: &RowFile,
        save: Option<AnyElement>,
    ) -> AnyElement {
        debug_assert_eq!(file.kind, FileKind::Audio);
        let t = &self.tokens;
        let view = self.preview_view(p);
        let id = format!("kyubi.panel.{view}.{p}.row.{}", key.0);
        let place = (account, room, file.file);
        let sound = self.media.sound.as_ref().filter(|s| s.place == place);
        let page = sound.and_then(|s| s.page.as_ref());
        let plays = sound.is_some_and(|s| s.page.as_ref().map_or(!s.paused, Page::goes_on));
        let declared = file.length.map(|ms| ms.saturating_mul(1000));
        let (at, length) = page.map_or((0, declared), |page| {
            let (at, length) = page.time();
            (at * 1000, length.map(|ms| ms * 1000).or(declared))
        });
        let time = said_time(at, length);
        let arrived = page.and_then(Page::only_part);
        let size = arrived.or_else(|| file.bytes.map(in_words));
        let label = [
            Some(file.name.to_string()),
            size.clone(),
            Some(time.clone()),
        ];
        let label = label.into_iter().flatten().collect::<Vec<_>>().join(", ");
        let (act, which) = if plays {
            ("Pause", Icon::Pause)
        } else {
            ("Play", Icon::Play)
        };
        let open = actions::Open {
            panel: Some(p),
            row: Some(key.0),
            drawing: None,
        };
        let hover = t.hover;
        let focus = self.focus_handles.get(&p).cloned();
        let button = div()
            .id(SharedString::from(format!("sound-{p}-{}", key.0)))
            .debug_selector(|| format!("sound-{p}-{}", key.0))
            .role(Role::Button)
            .aria_label(format!("{act} {}", file.name))
            .tooltip(
                self.key_tip_in(Words::say(act), focus.into_iter().collect(), move |_| {
                    vec![Box::new(actions::Open::default())]
                }),
            )
            .pressable(format!("{id}.file.play"), move |_, window, cx| {
                cx.stop_propagation();
                window.dispatch_action(Box::new(open.clone()), cx);
            })
            .flex_none()
            .cursor_pointer()
            .p(scaled(8.))
            .rounded(PILL)
            .bg(t.background)
            .hover(move |d| d.bg(hover))
            .child(icon(which, 18.).text_color(t.text));
        let bar = page.map_or_default(Page::time_bar);
        let bar = div()
            .id(SharedString::from(format!("sound-bar-{p}-{}", key.0)))
            .debug_selector(|| format!("sound-bar-{p}-{}", key.0))
            .py(spaced(6.))
            .child(track(bar, (part(at, length.unwrap_or(0)), 0.), t));
        let bar = if let Some(sound) = sound.filter(|s| s.page.is_some()) {
            let of = sound.window.clone();
            bar.cursor_pointer()
                .on_mouse_down(MouseButton::Left, move |event, window, cx| {
                    cx.stop_propagation();
                    let _gone = of.update(cx, |this, cx| {
                        let sound = this.media.sound.as_mut().filter(|s| s.place == place);
                        if let Some(page) = sound.and_then(|s| s.page.as_mut()) {
                            page.jump_on_bar(event.position, window);
                        }
                        this.look_at_sound(window, cx);
                    });
                })
        } else {
            bar
        };
        div()
            .id(SharedString::from(format!("file-{p}-{}", key.0)))
            .debug_selector(|| format!("file-{p}-{}", key.0))
            .role(Role::Group)
            .aria_label(label)
            .accessibility_id(format!("{id}.file"))
            .w(scaled(super::media::CARD))
            .max_w_full()
            .flex()
            .flex_row()
            .items_center()
            .gap(scaled(10.))
            .px(scaled(10.))
            .py(spaced(7.))
            .rounded(RADIUS_CONTROL)
            .border(OUTLINE)
            .border_color(t.divider)
            .bg(t.surface_raised)
            .child(button)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .child(crate::emoji::text(file.name.to_string())),
                    )
                    .child(bar)
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .justify_between()
                            .text_size(scaled(11.5))
                            .text_color(t.text_muted)
                            .child(time)
                            .children(size),
                    ),
            )
            .children(save)
            .into_any_element()
    }
}
