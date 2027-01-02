// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Animated pictures: whether one plays, holds the frame it shows or stands
//! still, what a press of its badge does, which pictures are tried and which
//! carry a badge or a button that pauses them, when a picture's file is
//! fetched, how long a frame lasts, and how many play at once (D750, D751).
//!
//! Component 145 of [verification.md](../../../docs/verification.md),
//! properties AM-1 to AM-12. The functions speak of a [`Motion`] in two
//! senses. [`motion`] says what a picture is to do, and [`file_step`] is told
//! that. [`press`], [`shows_badge`] and [`shows_pause`] are told what it does
//! on the screen, which is less while its file has not come, or where the
//! limits leave it no room.
use crate::media_limits::MediaLimits;
#[cfg(verus_only)]
use crate::media_limits::{lemma_bl4_the_defaults_in_values, spec_default_limits};
use vstd::prelude::*;

verus! {

/// AM-1. What a picture does in the media viewer: what was pressed, and else
/// it plays unless the system asks for less motion.
pub closed spec fn spec_in_viewer(pressed: Option<bool>, reduced_motion: bool) -> Motion {
    match pressed {
        Some(true) => Motion::Plays,
        Some(false) => Motion::Holds,
        None => if reduced_motion {
            Motion::Still
        } else {
            Motion::Plays
        },
    }
}

/// AM-2. Whether a picture outside the viewer is to move, wherever its window
/// is and whatever lies over it: play was pressed last, or nothing was and
/// the setting says so without the system asking for less motion.
pub closed spec fn spec_wanted(facts: PlayFacts) -> bool {
    match facts.pressed {
        Some(play) => play,
        None => !facts.reduced_motion && match facts.setting {
            AnimatedImages::Always => true,
            AnimatedImages::Hover => facts.pointed || facts.selected,
            AnimatedImages::Never => false,
        },
    }
}

/// AM-1, AM-2. What a picture is to do: in the viewer by AM-1; elsewhere it
/// holds its frame once pause was pressed, stands still unless it is wanted
/// to move, and then plays while it is in sight and holds its frame while it
/// is not. In sight is on the screen, in an active window and not under the
/// viewer.
pub closed spec fn spec_motion(facts: PlayFacts) -> Motion {
    if facts.viewer {
        spec_in_viewer(facts.pressed, facts.reduced_motion)
    } else if facts.pressed == Some(false) {
        Motion::Holds
    } else if !spec_wanted(facts) {
        Motion::Still
    } else if facts.active && !facts.covered && facts.on_screen {
        Motion::Plays
    } else {
        Motion::Holds
    }
}

/// AM-3, AM-5. Whether a picture moves on the screen: it plays, and has not
/// come to its last frame for good.
pub closed spec fn spec_moving(now: Motion, ended: bool) -> bool {
    now is Plays && !ended
}

/// AM-4. Whether playing a picture may be tried at all: what its file proved
/// to be; or else never a JPEG, and any other once play was pressed on it; or
/// else what its sender says; or else that it is a sticker or a custom emoji,
/// or of a type that can move.
pub closed spec fn spec_worth_trying(facts: MoveFacts, pressed: bool) -> bool {
    match (facts.learned, facts.kind, facts.stated) {
        (Some(moves), _, _) => moves,
        (None, ImageKind::Jpeg, _) => false,
        (None, _, Some(moves)) => pressed || moves,
        (None, kind, None) => pressed || match facts.part {
            PicturePart::Sticker | PicturePart::Emoji => true,
            PicturePart::Image => match kind {
                ImageKind::Gif | ImageKind::Apng | ImageKind::WebP => true,
                ImageKind::Png | ImageKind::Jpeg | ImageKind::Other => false,
            },
        },
    }
}

/// AM-5. Whether a picture is taken to move without having been tried: its
/// file proved to, or its sender says so, in words or by a type made for
/// moving pictures.
pub closed spec fn spec_said_to_move(facts: MoveFacts) -> bool {
    match facts.learned {
        Some(moves) => moves,
        None => match facts.stated {
            Some(moves) => moves && !(facts.kind is Jpeg),
            None => facts.kind is Gif || facts.kind is Apng,
        },
    }
}

/// AM-5. Whether a picture carries the badge: it is no custom emoji, it is
/// taken to move, and it does not.
pub closed spec fn spec_shows_badge(facts: MoveFacts, now: Motion, ended: bool) -> bool {
    !(facts.part is Emoji) && spec_said_to_move(facts) && !spec_moving(now, ended)
}

/// AM-6. How many milliseconds a frame lasts that its file gives `stated`.
pub closed spec fn spec_frame_time(stated: int) -> int {
    if stated <= 10 {
        100
    } else if stated < 20 {
        20
    } else {
        stated
    }
}

/// AM-7. The bytes an animation is counted at: three pictures of its full
/// size, of four bytes a pixel.
pub closed spec fn spec_cost(width: int, height: int) -> int {
    width * height * 4 * 3
}

/// AM-7. Whether one more animation may play in a window: it has pixels, no
/// more than a picture of 3840 by 2160 has, fewer than 64 play, and all of
/// them hold at most 256 MiB with it.
pub closed spec fn spec_admitted(playing: int, held: int, width: int, height: int) -> bool {
    &&& width > 0
    &&& height > 0
    &&& width * height <= 3840 * 2160
    &&& playing < 64
    &&& held + spec_cost(width, height) <= 256 * 1024 * 1024
}

/// AM-8. The setting that holds for a picture: in a room what was resolved
/// for the room, and `never` while nothing was; elsewhere what was resolved
/// for the account, or else the default.
pub closed spec fn spec_animated_images(
    in_room: bool,
    room: Option<AnimatedImages>,
    account: Option<AnimatedImages>,
) -> AnimatedImages {
    match (in_room, room, account) {
        (true, Some(chosen), _) => chosen,
        (true, None, _) => AnimatedImages::Never,
        (false, _, Some(chosen)) => chosen,
        (false, _, None) => AnimatedImages::Hover,
    }
}

/// AM-10. Whether a declared or found size is over a limit. A size nobody
/// knows is not.
pub closed spec fn spec_over(size: Option<u64>, limit: u64) -> bool {
    size is Some && size->0 > limit
}

/// AM-10. What is done about the file of a picture that is not at hand: the
/// first that applies. Nothing unless the picture is to play, is worth trying
/// and was pressed or looked at for a moment. No file over the largest size
/// comes. An upload that lies in the account's own store is read there. What
/// `media_loads` holds back, and what is over the size that loads by itself,
/// waits for a press. Everything else is fetched.
pub closed spec fn spec_file_step(facts: FileFacts, limits: MediaLimits) -> FileStep {
    if !(facts.motion is Plays) || !facts.tried || !(facts.pressed || facts.rested) {
        FileStep::Nothing
    } else if spec_over(facts.size, limits.spec_largest_bytes()) {
        FileStep::TooLarge
    } else if facts.local {
        FileStep::Fetch
    } else if !facts.loads {
        if facts.pressed {
            FileStep::Nothing
        } else {
            FileStep::WaitsForPress
        }
    } else if spec_over(facts.size, limits.spec_auto_bytes()) && !facts.pressed {
        FileStep::WaitsForPress
    } else {
        FileStep::Fetch
    }
}

/// AM-11. Whether a picture has the button that pauses it: outside the
/// viewer, on one that moves under the pointer, and would be wanted to move
/// without the pointer on it. One whose message is selected would be, with
/// `hover` too.
pub closed spec fn spec_shows_pause(facts: PlayFacts, now: Motion, ended: bool) -> bool {
    &&& !facts.viewer
    &&& spec_moving(now, ended)
    &&& facts.pointed
    &&& spec_wanted(PlayFacts { pointed: false, ..facts })
}

/// The setting `messages.media.animated_images`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AnimatedImages {
    /// Pictures that can move always do.
    Always,
    /// A picture moves while the pointer is on it, or its message is selected.
    Hover,
    /// A picture moves only once play is pressed.
    Never,
}

/// What decides whether a picture plays.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PlayFacts {
    /// It is drawn in the media viewer, and not in a list, a picker, a card,
    /// a tooltip or the attachment review.
    pub viewer: bool,
    /// The setting that holds where it is drawn.
    pub setting: AnimatedImages,
    /// The last press of play (`true`) or pause (`false`) on it, where it is
    /// drawn and since it came on screen there.
    pub pressed: Option<bool>,
    /// The pointer is on it, or on the text a custom emoji stands in.
    pub pointed: bool,
    /// Its message is selected and its list has the keys.
    pub selected: bool,
    /// Its window is active.
    pub active: bool,
    /// It is under the media viewer.
    pub covered: bool,
    /// Some of it is inside what its list shows. That its list lays it out,
    /// ahead of the scrolling, is not enough. Not read in the viewer.
    pub on_screen: bool,
    /// The system asks for less motion.
    pub reduced_motion: bool,
}

/// What a picture does.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Motion {
    /// Its frames follow each other.
    Plays,
    /// It keeps the frame it shows, or its still picture if it showed none.
    Holds,
    /// It is its still picture, and starts anew when it plays next.
    Still,
}

/// What a picture is in kyubi's interface.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum PicturePart {
    /// The image of a message, or one in the attachment review.
    Image,
    /// A sticker.
    Sticker,
    /// A custom emoji, in a text, on a reaction, in the picker or a tooltip.
    Emoji,
}

/// What the declared type of a picture says about its format.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    /// `image/gif`.
    Gif,
    /// `image/apng`, the type of a PNG that moves.
    Apng,
    /// `image/png`, which says nothing of moving.
    Png,
    /// `image/webp`.
    WebP,
    /// `image/jpeg`, which cannot move.
    Jpeg,
    /// Another type, or none.
    Other,
}

/// What is known about whether a picture can move.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct MoveFacts {
    /// What its event says (`info.is_animated`), if anything.
    pub stated: Option<bool>,
    /// What its file proved to be, once it was read.
    pub learned: Option<bool>,
    /// Whether it is an image, a sticker or a custom emoji.
    pub part: PicturePart,
    /// Its declared type.
    pub kind: ImageKind,
}

/// What decides whether a picture's file is fetched for playing it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct FileFacts {
    /// What [`motion`] says the picture is to do.
    pub motion: Motion,
    /// What [`worth_trying`] answers for it.
    pub tried: bool,
    /// The user pressed play on it: the last press was of play. Never the
    /// pointer or the selection.
    pub pressed: bool,
    /// The pointer or the selection has rested on it for 150 milliseconds.
    /// Always true where the setting is `always`.
    pub rested: bool,
    /// The size of the file: the larger of what its event declares and what
    /// it was found to have, if anything is known of either.
    pub size: Option<u64>,
    /// What [`media_loads`](crate::egress::media_loads) answers for the file,
    /// asked with `clicked` as `pressed` is here.
    pub loads: bool,
    /// It is an upload that is still in the account's own store, so that no
    /// request is made for it.
    pub local: bool,
}

/// What is done about the file of a picture that is not at hand.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileStep {
    /// Nothing is asked for, and nothing is said.
    Nothing,
    /// The file is fetched, or read from the account's own store.
    Fetch,
    /// The file is not fetched until the user presses play.
    WaitsForPress,
    /// The file is too large to be fetched at all, pressed or not.
    TooLarge,
}

/// AM-1, AM-2. What a picture is to do: play, hold the frame it shows or be
/// its still picture.
pub fn motion(facts: PlayFacts) -> (motion: Motion)
    ensures
        motion == spec_motion(facts),
        // The same without its steps: each answer exactly when.
        motion is Plays <==> facts.pressed != Some(false) && (facts.pressed == Some(true)
            || !facts.reduced_motion) && (facts.viewer || (facts.active && !facts.covered
            && facts.on_screen && (facts.pressed == Some(true) || facts.setting is Always || (
        facts.setting is Hover && (facts.pointed || facts.selected))))),
        motion is Holds <==> facts.pressed == Some(false) || (!facts.viewer && (!facts.active
            || facts.covered || !facts.on_screen) && (facts.pressed == Some(true) || (
        !facts.reduced_motion && (facts.setting is Always || (facts.setting is Hover && (
        facts.pointed || facts.selected)))))),
        motion is Still <==> facts.pressed is None && (facts.reduced_motion || (!facts.viewer && (
        facts.setting is Never || (facts.setting is Hover && !facts.pointed && !facts.selected)))),
{
    if facts.viewer {
        return match facts.pressed {
            Some(true) => Motion::Plays,
            Some(false) => Motion::Holds,
            None => if facts.reduced_motion {
                Motion::Still
            } else {
                Motion::Plays
            },
        };
    }
    if let Some(false) = facts.pressed {
        return Motion::Holds;
    }
    if !wanted(facts) {
        Motion::Still
    } else if facts.active && !facts.covered && facts.on_screen {
        Motion::Plays
    } else {
        Motion::Holds
    }
}

/// AM-3. What a press of a picture's badge, key or button asks for: play
/// (`true`) or pause (`false`). `now` is what it does on the screen. `ended`
/// says that it came to its last frame for good: the decoder's own answer
/// that every round the file asks for was shown, and nothing the shell counts
/// or infers from a frame that is late.
pub fn press(now: Motion, ended: bool) -> (play: bool)
    ensures
        play == !spec_moving(now, ended),
        // Case by case.
        now is Plays && !ended ==> !play,
        now is Plays && ended ==> play,
        now is Holds ==> play,
        now is Still ==> play,
{
    !moving(now, ended)
}

/// AM-4. Whether playing a picture may be tried at all. `pressed` says that
/// the user pressed play on it, as in [`FileFacts`]. [`file_step`] is told the
/// answer, and says whether the file is fetched for it.
pub fn worth_trying(facts: MoveFacts, pressed: bool) -> (tried: bool)
    ensures
        tried == spec_worth_trying(facts, pressed),
        // Case by case, the first that applies.
        facts.learned is Some ==> tried == facts.learned->0,
        facts.learned is None && facts.kind is Jpeg ==> !tried,
        facts.learned is None && !(facts.kind is Jpeg) && pressed ==> tried,
        facts.learned is None && !(facts.kind is Jpeg) && !pressed && facts.stated is Some ==> tried
            == facts.stated->0,
        facts.learned is None && !(facts.kind is Jpeg) && !pressed && facts.stated is None ==> (
        tried <==> facts.part is Sticker || facts.part is Emoji || facts.kind is Gif
            || facts.kind is Apng || facts.kind is WebP),
{
    if let Some(moves) = facts.learned {
        return moves;
    }
    if let ImageKind::Jpeg = facts.kind {
        return false;
    }
    if pressed {
        return true;
    }
    if let Some(moves) = facts.stated {
        return moves;
    }
    match facts.part {
        PicturePart::Sticker | PicturePart::Emoji => true,
        PicturePart::Image => match facts.kind {
            ImageKind::Gif | ImageKind::Apng | ImageKind::WebP => true,
            ImageKind::Png | ImageKind::Jpeg | ImageKind::Other => false,
        },
    }
}

/// AM-5. Whether a picture carries the badge that says it can move: an image
/// or a sticker may, and a custom emoji, which has no room for one, never
/// does. `now` and `ended` are as in [`press`].
pub fn shows_badge(facts: MoveFacts, now: Motion, ended: bool) -> (badge: bool)
    ensures
        badge == spec_shows_badge(facts, now, ended),
        // Case by case: none on an emoji or while it moves, and else by what
        // is known.
        facts.part is Emoji ==> !badge,
        now is Plays && !ended ==> !badge,
        facts.learned == Some(false) ==> !badge,
        !(facts.part is Emoji) && (!(now is Plays) || ended) ==> {
            &&& facts.learned == Some(true) ==> badge
            &&& facts.learned is None && facts.stated == Some(true) ==> badge == !(
            facts.kind is Jpeg)
            &&& facts.learned is None && facts.stated == Some(false) ==> !badge
            &&& facts.learned is None && facts.stated is None ==> (badge <==> facts.kind is Gif
                || facts.kind is Apng)
        },
{
    if let PicturePart::Emoji = facts.part {
        return false;
    }
    if moving(now, ended) {
        return false;
    }
    match (facts.learned, facts.stated) {
        (Some(moves), _) => moves,
        (None, Some(moves)) => moves && !matches!(facts.kind, ImageKind::Jpeg),
        (None, None) => matches!(facts.kind, ImageKind::Gif | ImageKind::Apng),
    }
}

/// AM-10. What is done about the file of a picture that is not at hand.
///
/// Nothing is fetched for a pointer alone where `media_loads` holds the file
/// back, however long it rests there, nor for the selection or the setting
/// `always`: that takes a press.
/// The one file that comes without its leave is an upload of the account's
/// own, which is read from its store and asks for nothing.
pub fn file_step(facts: FileFacts, limits: &MediaLimits) -> (step: FileStep)
    ensures
        step == spec_file_step(facts, *limits),
        // Held back, and not pressed: not fetched, whatever else is so.
        !facts.loads && !facts.pressed && !facts.local ==> !(step is Fetch),
        // Each answer exactly when.
        step is Fetch <==> {
            &&& facts.motion is Plays
            &&& facts.tried
            &&& facts.pressed || facts.rested
            &&& facts.size is None || facts.size->0 <= limits.spec_largest_bytes()
            &&& facts.local || (facts.loads && (facts.pressed || facts.size is None || facts.size->0
                <= limits.spec_auto_bytes()))
        },
        step is TooLarge <==> {
            &&& facts.motion is Plays
            &&& facts.tried
            &&& facts.pressed || facts.rested
            &&& facts.size is Some
            &&& facts.size->0 > limits.spec_largest_bytes()
        },
        step is WaitsForPress <==> {
            &&& facts.motion is Plays
            &&& facts.tried
            &&& facts.rested
            &&& !facts.pressed
            &&& !facts.local
            &&& facts.size is None || facts.size->0 <= limits.spec_largest_bytes()
            &&& !facts.loads || (facts.size is Some && facts.size->0 > limits.spec_auto_bytes())
        },
        step is Nothing <==> {
            ||| !(facts.motion is Plays)
            ||| !facts.tried
            ||| !facts.pressed && !facts.rested
            ||| {
                &&& facts.pressed
                &&& !facts.loads
                &&& !facts.local
                &&& facts.size is None || facts.size->0 <= limits.spec_largest_bytes()
            }
        },
{
    let plays = matches!(facts.motion, Motion::Plays);
    if !plays || !facts.tried || !(facts.pressed || facts.rested) {
        FileStep::Nothing
    } else if over(facts.size, limits.largest_bytes()) {
        FileStep::TooLarge
    } else if facts.local {
        FileStep::Fetch
    } else if facts.pressed {
        if facts.loads {
            FileStep::Fetch
        } else {
            FileStep::Nothing
        }
    } else if facts.loads && !over(facts.size, limits.auto_bytes()) {
        FileStep::Fetch
    } else {
        FileStep::WaitsForPress
    }
}

/// AM-11. Whether a picture has the button that pauses it, outside the
/// viewer: while it moves under the pointer and would go on without the
/// pointer, as one does whose message is selected. `now` and `ended` are as
/// in [`press`]. Not to be asked of a custom emoji, which has no room for a
/// button: `facts` do not say what the picture is.
pub fn shows_pause(facts: PlayFacts, now: Motion, ended: bool) -> (shown: bool)
    ensures
        shown == spec_shows_pause(facts, now, ended),
        // Without its steps.
        shown <==> !facts.viewer && now is Plays && !ended && facts.pointed && (facts.pressed
            == Some(true) || (facts.pressed is None && !facts.reduced_motion && (
        facts.setting is Always || (facts.setting is Hover && facts.selected)))),
{
    let left = PlayFacts { pointed: false, ..facts };
    !facts.viewer && moving(now, ended) && facts.pointed && wanted(left)
}

/// AM-6. How many milliseconds a frame is shown whose file gives it
/// `stated_ms`.
pub fn frame_time(stated_ms: u32) -> (time: u32)
    ensures
        time == spec_frame_time(stated_ms as int),
        // By what no frame does: one is never shorter than 20, never shorter
        // than its file says, and longer only where that is under 20.
        time >= 20,
        time >= stated_ms,
        stated_ms >= 20 ==> time == stated_ms,
        10 < stated_ms < 20 ==> time == 20,
        stated_ms <= 10 ==> time == 100,
{
    if stated_ms <= 10 {
        100
    } else if stated_ms < 20 {
        20
    } else {
        stated_ms
    }
}

/// AM-7. The bytes an animation of `width` by `height` pixels is counted at
/// while it is open, or `u64::MAX` where they are more than that. Both sides
/// are the file's own, as the decoding process reads them, and never what its
/// event says.
pub fn cost(width: u32, height: u32) -> (bytes: u64)
    ensures
        spec_cost(width as int, height as int) <= u64::MAX ==> bytes == spec_cost(
            width as int,
            height as int,
        ),
        spec_cost(width as int, height as int) > u64::MAX ==> bytes == u64::MAX,
        // In plain numbers.
        bytes <= width * height * 12,
        bytes < u64::MAX ==> bytes == width * height * 12,
{
    proof {
        lemma_pixels_fit(width, height);
    }
    (u64::from(width) * u64::from(height)).saturating_mul(12)
}

/// AM-7. Whether one more animation, of `width` by `height` pixels, may play
/// beside the `playing` that a window has open, which hold `held` bytes by
/// [`cost`]. Both sides are the file's own, as the decoding process reads them,
/// and never what its event says, which its sender chose.
pub fn admitted(playing: u32, held: u64, width: u32, height: u32) -> (may: bool)
    ensures
        may == spec_admitted(playing as int, held as int, width as int, height as int),
        // In plain numbers: what holds of the window once it plays, and what
        // is over a limit where it may not.
        may ==> playing + 1 <= 64 && held + width * height * 12 <= 268_435_456,
        may ==> 1 <= width * height <= 8_294_400,
        !may ==> {
            ||| width == 0
            ||| height == 0
            ||| width * height > 8_294_400
            ||| playing >= 64
            ||| held + width * height * 12 > 268_435_456
        },
{
    proof {
        lemma_pixels_fit(width, height);
    }
    let pixels = u64::from(width) * u64::from(height);
    if width == 0 || height == 0 || pixels > 3840 * 2160 || playing >= 64 {
        return false;
    }
    let limit: u64 = 256 * 1024 * 1024;
    held <= limit && cost(width, height) <= limit - held
}

/// AM-8. The setting that holds for a picture. `in_room` says that it is drawn
/// in a room's context, and not in the emoji picker or another place of an
/// account alone. `room` and `account` are what the settings' resolver
/// answered for the one and for the other: the room's answer already holds
/// what its space, its account and its profile set, and the account's what its
/// profile set. `None` says that there is no answer: not read yet, or not
/// readable.
///
/// In a room without an answer nothing moves by itself, since the room may say
/// `never`; the account's answer does not stand in for it.
pub fn animated_images(
    in_room: bool,
    room: Option<AnimatedImages>,
    account: Option<AnimatedImages>,
) -> (chosen: AnimatedImages)
    ensures
        chosen == spec_animated_images(in_room, room, account),
        // Case by case.
        in_room && room is Some ==> chosen == room->0,
        in_room && room is None ==> chosen is Never,
        !in_room && account is Some ==> chosen == account->0,
        !in_room && account is None ==> chosen is Hover,
{
    if in_room {
        match room {
            Some(chosen) => chosen,
            None => AnimatedImages::Never,
        }
    } else {
        match account {
            Some(chosen) => chosen,
            None => AnimatedImages::Hover,
        }
    }
}

/// Whether a picture outside the viewer is to move, as [`motion`] and
/// [`shows_pause`] ask it.
fn wanted(facts: PlayFacts) -> (wanted: bool)
    ensures
        wanted == spec_wanted(facts),
{
    match facts.pressed {
        Some(play) => play,
        None => !facts.reduced_motion && match facts.setting {
            AnimatedImages::Always => true,
            AnimatedImages::Hover => facts.pointed || facts.selected,
            AnimatedImages::Never => false,
        },
    }
}

/// Whether a picture moves on the screen.
fn moving(now: Motion, ended: bool) -> (moving: bool)
    ensures
        moving == spec_moving(now, ended),
{
    matches!(now, Motion::Plays) && !ended
}

/// Whether a size is known and over `limit`.
fn over(size: Option<u64>, limit: u64) -> (over: bool)
    ensures
        over == spec_over(size, limit),
{
    match size {
        Some(size) => size > limit,
        None => false,
    }
}

/// The pixels of any picture fit in a `u64`, and one with both sides has some.
proof fn lemma_pixels_fit(width: u32, height: u32)
    ensures
        0 <= width * height <= u64::MAX,
        width > 0 && height > 0 ==> width * height >= 1,
{
    assert(0 <= width * height <= u32::MAX * u32::MAX) by (nonlinear_arith)
        requires
            0 <= width <= u32::MAX,
            0 <= height <= u32::MAX,
    ;
    assert(width > 0 && height > 0 ==> width * height >= 1) by (nonlinear_arith);
}

/// AM-1. The viewer hears what was pressed there and the system's wish for
/// less motion, and nothing else: neither the setting nor the pointer, the
/// selection, the window, the list or what covers what.
pub proof fn lemma_am1_the_viewer_asks_nothing_else(a: PlayFacts, b: PlayFacts)
    requires
        a.viewer,
        b.viewer,
        a.pressed == b.pressed,
        a.reduced_motion == b.reduced_motion,
    ensures
        spec_motion(a) == spec_motion(b),
        a.pressed is None && !a.reduced_motion ==> spec_motion(a) is Plays,
{
}

/// AM-1, AM-2. Where the system asks for less motion nothing moves that was
/// not pressed, in the viewer either; with `never` nothing does outside it.
pub proof fn lemma_am2_nothing_moves_unasked(facts: PlayFacts)
    requires
        facts.pressed is None,
    ensures
        facts.reduced_motion ==> spec_motion(facts) is Still,
        facts.setting is Never && !facts.viewer ==> spec_motion(facts) is Still,
{
}

/// AM-2. Out of sight, that is off the screen, in a window that is not active
/// or under the viewer, a picture that would play stops at its frame, and every other is
/// what it would be in sight.
pub proof fn lemma_am2_out_of_sight_it_stops(facts: PlayFacts)
    requires
        !facts.viewer,
        !facts.active || facts.covered || !facts.on_screen,
    ensures
        ({
            let seen = PlayFacts { active: true, covered: false, on_screen: true, ..facts };
            &&& !(spec_motion(facts) is Plays)
            &&& !(spec_motion(seen) is Plays) ==> spec_motion(facts) == spec_motion(seen)
            &&& spec_motion(seen) is Plays ==> spec_motion(facts) is Holds
        }),
{
}

/// AM-2. The selection does what the pointer does (D200), and what was
/// pressed counts over both, the setting and the wish for less motion.
pub proof fn lemma_am2_keys_and_pointer_alike(facts: PlayFacts, other: PlayFacts)
    requires
        !facts.viewer && !other.viewer,
        facts.active == other.active && facts.covered == other.covered,
        facts.on_screen == other.on_screen,
        facts.pressed == other.pressed,
    ensures
        facts.pressed is Some ==> spec_motion(facts) == spec_motion(other),
        facts.setting == other.setting && facts.reduced_motion == other.reduced_motion
            && facts.pointed == other.selected && facts.selected == other.pointed ==> spec_motion(
            facts,
        ) == spec_motion(other),
{
}

/// AM-2. D750 in values, for a picture in a timeline with the default
/// setting: it stands still; plays under the pointer; is its still picture
/// again once the pointer left, not a held frame; plays while its message is
/// selected; holds its frame when its window stops being active or it leaves
/// the screen; and plays without the pointer once play was pressed.
pub proof fn lemma_am2_hover_in_values()
    ensures
        ({
            let idle = PlayFacts {
                viewer: false,
                setting: AnimatedImages::Hover,
                pressed: None,
                pointed: false,
                selected: false,
                active: true,
                covered: false,
                on_screen: true,
                reduced_motion: false,
            };
            let under = PlayFacts { pointed: true, ..idle };
            &&& spec_motion(idle) == Motion::Still
            &&& spec_motion(under) == Motion::Plays
            &&& spec_motion(PlayFacts { selected: true, ..idle }) == Motion::Plays
            &&& spec_motion(PlayFacts { active: false, ..under }) == Motion::Holds
            &&& spec_motion(PlayFacts { covered: true, ..under }) == Motion::Holds
            &&& spec_motion(PlayFacts { on_screen: false, ..under }) == Motion::Holds
            &&& spec_motion(PlayFacts { active: false, ..idle }) == Motion::Still
            &&& spec_motion(PlayFacts { reduced_motion: true, ..under }) == Motion::Still
            &&& spec_motion(PlayFacts { pressed: Some(true), ..idle }) == Motion::Plays
            &&& spec_motion(PlayFacts { pressed: Some(false), ..under }) == Motion::Holds
            &&& spec_motion(PlayFacts { setting: AnimatedImages::Always, ..idle }) == Motion::Plays
            &&& spec_motion(PlayFacts { setting: AnimatedImages::Never, ..under }) == Motion::Still
            &&& spec_motion(
                PlayFacts { setting: AnimatedImages::Never, pressed: Some(true), ..idle },
            ) == Motion::Plays
        }),
{
}

/// AM-3. A press always turns a picture: one that plays holds its frame
/// after it, and one that does not plays, wherever it is in sight. One that
/// came to its end stays to be played.
pub proof fn lemma_am3_a_press_turns_it(facts: PlayFacts)
    ensures
        ({
            let now = spec_motion(facts);
            let pressed = PlayFacts { pressed: Some(!spec_moving(now, false)), ..facts };
            let again = PlayFacts { pressed: Some(!spec_moving(now, true)), ..facts };
            let in_sight = facts.viewer || (facts.active && !facts.covered && facts.on_screen);
            &&& now is Plays ==> spec_motion(pressed) is Holds
            &&& !(now is Plays) && in_sight ==> spec_motion(pressed) is Plays
            &&& now is Plays ==> spec_motion(again) is Plays
        }),
{
}

/// AM-4. D751 in values, for a file that was never read. Without a press: a
/// picture said to move, a GIF, an APNG and a WebP are tried, and any sticker
/// or custom emoji; a PNG and a picture of another type only when said to
/// move; a JPEG never; and none that is said to stand still. A press tries
/// each of them but the JPEG.
pub proof fn lemma_am4_tried_in_values()
    ensures
        ({
            let image = |kind: ImageKind, stated: Option<bool>|
                MoveFacts { stated, learned: None, part: PicturePart::Image, kind };
            let sticker = |kind: ImageKind, stated: Option<bool>|
                MoveFacts { stated, learned: None, part: PicturePart::Sticker, kind };
            let emoji = |kind: ImageKind, stated: Option<bool>|
                MoveFacts { stated, learned: None, part: PicturePart::Emoji, kind };
            &&& spec_worth_trying(image(ImageKind::Gif, None), false)
            &&& spec_worth_trying(image(ImageKind::Apng, None), false)
            &&& spec_worth_trying(image(ImageKind::WebP, None), false)
            &&& !spec_worth_trying(image(ImageKind::Png, None), false)
            &&& !spec_worth_trying(image(ImageKind::Other, None), false)
            &&& !spec_worth_trying(image(ImageKind::Jpeg, None), false)
            &&& spec_worth_trying(image(ImageKind::Png, Some(true)), false)
            &&& spec_worth_trying(image(ImageKind::Other, Some(true)), false)
            &&& !spec_worth_trying(image(ImageKind::Jpeg, Some(true)), false)
            &&& !spec_worth_trying(image(ImageKind::WebP, Some(false)), false)
            &&& !spec_worth_trying(image(ImageKind::Gif, Some(false)), false)
            &&& spec_worth_trying(sticker(ImageKind::Png, None), false)
            &&& spec_worth_trying(sticker(ImageKind::Other, None), false)
            &&& !spec_worth_trying(sticker(ImageKind::Jpeg, None), false)
            &&& !spec_worth_trying(sticker(ImageKind::Png, Some(false)), false)
            &&& spec_worth_trying(emoji(ImageKind::Png, None), false)
            &&& !spec_worth_trying(emoji(ImageKind::Png, Some(false)), false)
            &&& spec_worth_trying(image(ImageKind::Png, None), true)
            &&& spec_worth_trying(image(ImageKind::Other, None), true)
            &&& spec_worth_trying(image(ImageKind::Gif, Some(false)), true)
            &&& spec_worth_trying(sticker(ImageKind::Png, Some(false)), true)
            &&& !spec_worth_trying(image(ImageKind::Jpeg, None), true)
            &&& !spec_worth_trying(image(ImageKind::Jpeg, Some(true)), true)
            &&& !spec_worth_trying(sticker(ImageKind::Jpeg, None), true)
        }),
{
}

/// AM-4, AM-5. Whatever carries a badge is worth trying, pressed or not, so a
/// press of one is never lost on what is known of the picture. It may be lost
/// on its size: the file may be over 64 MiB (AM-10), or its picture over the
/// limits (AM-7), and the shell then says so. A press only ever adds to what
/// is tried, and a file that was read decides alone, whatever was said of it
/// and pressed on it.
pub proof fn lemma_am5_a_badge_can_be_pressed(
    facts: MoveFacts,
    now: Motion,
    ended: bool,
    pressed: bool,
)
    ensures
        spec_shows_badge(facts, now, ended) ==> spec_worth_trying(facts, pressed),
        spec_worth_trying(facts, false) ==> spec_worth_trying(facts, true),
        facts.learned is Some ==> spec_worth_trying(facts, pressed) == facts.learned->0
            && spec_said_to_move(facts) == facts.learned->0,
{
}

/// AM-5. D750 in values: a GIF that nobody spoke of has the badge while it
/// stands still, none while it plays, and has it again while it is paused and
/// once it ended; a WebP and a PNG sticker that nobody spoke of have none
/// until their file was read; a custom emoji has none even then.
pub proof fn lemma_am5_badges_in_values()
    ensures
        ({
            let gif = MoveFacts {
                stated: None,
                learned: None,
                part: PicturePart::Image,
                kind: ImageKind::Gif,
            };
            let webp = MoveFacts { kind: ImageKind::WebP, ..gif };
            let sticker = MoveFacts { part: PicturePart::Sticker, kind: ImageKind::Png, ..gif };
            let emoji = MoveFacts { part: PicturePart::Emoji, ..gif };
            let still = |facts: MoveFacts| spec_shows_badge(facts, Motion::Still, false);
            &&& still(gif)
            &&& !spec_shows_badge(gif, Motion::Plays, false)
            &&& spec_shows_badge(gif, Motion::Holds, false)
            &&& spec_shows_badge(gif, Motion::Plays, true)
            &&& !still(webp)
            &&& !still(sticker)
            &&& still(MoveFacts { learned: Some(true), ..webp })
            &&& still(MoveFacts { learned: Some(true), ..sticker })
            &&& still(MoveFacts { stated: Some(true), ..webp })
            &&& !still(MoveFacts { learned: Some(false), ..gif })
            &&& !still(MoveFacts { stated: Some(false), ..gif })
            &&& !still(emoji)
            &&& !still(MoveFacts { learned: Some(true), ..emoji })
            &&& !spec_shows_badge(emoji, Motion::Plays, true)
        }),
{
}

/// AM-6. The browsers' times in values.
pub proof fn lemma_am6_frame_times_in_values()
    ensures
        spec_frame_time(0) == 100,
        spec_frame_time(10) == 100,
        spec_frame_time(11) == 20,
        spec_frame_time(19) == 20,
        spec_frame_time(20) == 20,
        spec_frame_time(21) == 21,
        spec_frame_time(40) == 40,
        spec_frame_time(99) == 99,
        spec_frame_time(5000) == 5000,
{
}

/// AM-7. The limits in values. A picture of 3840 by 2160 pixels is counted at
/// 99,532,800 bytes and plays, upright too, and one that is a line larger
/// does not. Two of them play at once, and no third. Ten of 1920 by 1080
/// play at once, and no eleventh. Of small ones 64 do, and no 65th.
pub proof fn lemma_am7_limits_in_values()
    ensures
        spec_cost(3840, 2160) == 99_532_800,
        spec_cost(1920, 1080) == 24_883_200,
        spec_admitted(0, 0, 3840, 2160),
        spec_admitted(0, 0, 2160, 3840),
        !spec_admitted(0, 0, 3840, 2161),
        spec_admitted(1, 99_532_800, 3840, 2160),
        !spec_admitted(2, 199_065_600, 3840, 2160),
        spec_admitted(9, 223_948_800, 1920, 1080),
        !spec_admitted(10, 248_832_000, 1920, 1080),
        spec_admitted(63, 756, 1, 1),
        !spec_admitted(64, 768, 1, 1),
        !spec_admitted(0, 0, 0, 2160),
        !spec_admitted(0, 0, 3840, 0),
{
}

/// AM-8. Until a room's settings were read, nothing moves in it that was not
/// pressed, whatever its account says; and neither place hears the other's
/// setting.
pub proof fn lemma_am8_an_unread_room_moves_nothing(
    facts: PlayFacts,
    room: Option<AnimatedImages>,
    account: Option<AnimatedImages>,
    other: Option<AnimatedImages>,
)
    ensures
        !facts.viewer && facts.pressed is None && facts.setting == spec_animated_images(
            true,
            None,
            account,
        ) ==> spec_motion(facts) is Still,
        spec_animated_images(true, room, account) == spec_animated_images(true, room, other),
        spec_animated_images(false, room, account) == spec_animated_images(false, other, account),
{
}

/// AM-10. What the pointer or the selection alone may bring: a file that
/// `media_loads` lets load without a click and that is not known to be over
/// the limit for it, once one of them rested on a picture that is to play and
/// is worth trying; or an upload of the account's own.
pub proof fn lemma_am10_a_pointer_alone_brings_little(facts: FileFacts, limits: MediaLimits)
    requires
        !facts.pressed,
    ensures
        spec_file_step(facts, limits) is Fetch ==> facts.motion is Plays && facts.tried
            && facts.rested,
        spec_file_step(facts, limits) is Fetch && !facts.local ==> facts.loads && (
        facts.size is None || facts.size->0 <= limits.spec_auto_bytes()),
        !facts.loads && !facts.local ==> spec_file_step(facts, limits) == spec_file_step(
            FileFacts { size: None, ..facts },
            limits,
        ) || spec_file_step(facts, limits) is TooLarge,
{
}

/// AM-10. What waits for a press is fetched after one that `media_loads`
/// hears as a click, and nothing is where it says no to the click too. What
/// is too large stays so, whatever is pressed and wherever it lies. A press
/// waits for no press, and for no moment of rest.
pub proof fn lemma_am10_a_press_answers(
    facts: FileFacts,
    loads: bool,
    local: bool,
    limits: MediaLimits,
)
    ensures
        ({
            let after = FileFacts { pressed: true, loads, ..facts };
            &&& spec_file_step(facts, limits) is WaitsForPress && loads ==> spec_file_step(
                after,
                limits,
            ) is Fetch
            &&& spec_file_step(facts, limits) is WaitsForPress && !loads ==> spec_file_step(
                after,
                limits,
            ) is Nothing
            &&& spec_file_step(facts, limits) is TooLarge ==> spec_file_step(
                FileFacts { local, ..after },
                limits,
            ) is TooLarge
            &&& !(spec_file_step(after, limits) is WaitsForPress)
            &&& spec_file_step(after, limits) == spec_file_step(
                FileFacts { rested: true, ..after },
                limits,
            )
        }),
{
}

/// AM-10. A file that may be fetched at one size may be at every smaller one
/// and at one that nobody knows. So the shell may ask again once a file came,
/// with the size it proved to have, and play only what would have been
/// fetched at that size too.
pub proof fn lemma_am10_a_smaller_file_comes_too(facts: FileFacts, less: u64, limits: MediaLimits)
    requires
        facts.size is Some,
        less <= facts.size->0,
        spec_file_step(facts, limits) is Fetch,
    ensures
        spec_file_step(FileFacts { size: Some(less), ..facts }, limits) is Fetch,
        spec_file_step(FileFacts { size: None, ..facts }, limits) is Fetch,
{
}

/// AM-10. D751 in values, with the default limits, for a picture the pointer
/// rests on: its file is fetched up to 8 MiB and where nobody knows its size,
/// waits for a press above that and where `privacy.media.autoload` holds it back, and never
/// comes over 64 MiB. Before the moment has passed nothing is asked for,
/// unless play was pressed. An upload is read from the store up to 64 MiB.
pub proof fn lemma_am10_fetches_in_values()
    ensures
        ({
            let limits = spec_default_limits();
            let rests = FileFacts {
                motion: Motion::Plays,
                tried: true,
                pressed: false,
                rested: true,
                size: Some(8_388_608),
                loads: true,
                local: false,
            };
            let pressed = FileFacts { pressed: true, rested: false, ..rests };
            let of = |facts: FileFacts, size: u64|
                spec_file_step(FileFacts { size: Some(size), ..facts }, limits);
            &&& spec_file_step(rests, limits) == FileStep::Fetch
            &&& spec_file_step(FileFacts { size: None, ..rests }, limits) == FileStep::Fetch
            &&& of(rests, 8_388_609) == FileStep::WaitsForPress
            &&& of(rests, 67_108_864) == FileStep::WaitsForPress
            &&& of(rests, 67_108_865) == FileStep::TooLarge
            &&& of(pressed, 8_388_609) == FileStep::Fetch
            &&& of(pressed, 67_108_864) == FileStep::Fetch
            &&& of(pressed, 67_108_865) == FileStep::TooLarge
            &&& spec_file_step(FileFacts { size: None, ..pressed }, limits) == FileStep::Fetch
            &&& spec_file_step(FileFacts { loads: false, ..rests }, limits)
                == FileStep::WaitsForPress
            &&& spec_file_step(FileFacts { loads: false, size: None, ..rests }, limits)
                == FileStep::WaitsForPress
            &&& of(FileFacts { loads: false, ..rests }, 67_108_865) == FileStep::TooLarge
            &&& spec_file_step(FileFacts { loads: false, ..pressed }, limits) == FileStep::Nothing
            &&& spec_file_step(FileFacts { rested: false, ..rests }, limits) == FileStep::Nothing
            &&& spec_file_step(FileFacts { tried: false, ..pressed }, limits) == FileStep::Nothing
            &&& spec_file_step(FileFacts { motion: Motion::Still, ..rests }, limits)
                == FileStep::Nothing
            &&& spec_file_step(FileFacts { motion: Motion::Holds, ..pressed }, limits)
                == FileStep::Nothing
            &&& of(FileFacts { local: true, loads: false, ..rests }, 67_108_864) == FileStep::Fetch
            &&& of(FileFacts { local: true, loads: false, ..rests }, 67_108_865)
                == FileStep::TooLarge
            &&& spec_file_step(FileFacts { local: true, rested: false, ..rests }, limits)
                == FileStep::Nothing
        }),
{
    lemma_bl4_the_defaults_in_values();
}

/// AM-12. Under higher limits everything is fetched that was fetched before, and
/// nothing is too large that was not.
pub proof fn lemma_am12_a_higher_limit_refuses_nothing_more(
    facts: FileFacts,
    lower: MediaLimits,
    higher: MediaLimits,
)
    requires
        lower.spec_nowhere_over(higher),
    ensures
        spec_file_step(facts, lower) is Fetch ==> spec_file_step(facts, higher) is Fetch,
        spec_file_step(facts, higher) is TooLarge ==> spec_file_step(facts, lower) is TooLarge,
{
}

/// AM-12, in values: a user who has 20 MiB load by themselves and 100 MiB on a
/// press.
pub proof fn lemma_am12_limits_of_ones_own_in_values(limits: MediaLimits)
    requires
        limits.spec_auto_bytes() == 20_971_520,
        limits.spec_largest_bytes() == 104_857_600,
    ensures
        ({
            let step = |size: u64, pressed: bool|
                spec_file_step(
                    FileFacts {
                        motion: Motion::Plays,
                        tried: true,
                        pressed,
                        rested: true,
                        size: Some(size),
                        loads: true,
                        local: false,
                    },
                    limits,
                );
            &&& step(20_971_520, false) == FileStep::Fetch
            &&& step(20_971_521, false) == FileStep::WaitsForPress
            &&& step(104_857_600, true) == FileStep::Fetch
            &&& step(104_857_601, true) == FileStep::TooLarge
        }),
{
}

/// AM-11. The button is on what moves under the pointer and would go on once
/// the pointer left it, and on nothing that would stop then. A press of it
/// asks for a pause.
pub proof fn lemma_am11_the_button_is_on_what_goes_on(facts: PlayFacts, now: Motion, ended: bool)
    requires
        !facts.viewer,
    ensures
        ({
            let left = PlayFacts {
                pointed: false,
                active: true,
                covered: false,
                on_screen: true,
                ..facts
            };
            &&& spec_shows_pause(facts, now, ended) ==> spec_motion(left) is Plays
            &&& spec_moving(now, ended) && facts.pointed && !spec_shows_pause(facts, now, ended)
                ==> !(spec_motion(left) is Plays)
            &&& spec_shows_pause(facts, now, ended) ==> spec_moving(now, ended)
        }),
{
}

/// AM-5, AM-11. The button and the badge are never both on a picture.
pub proof fn lemma_am11_never_beside_the_badge(
    facts: PlayFacts,
    moves: MoveFacts,
    now: Motion,
    ended: bool,
)
    ensures
        !(spec_shows_pause(facts, now, ended) && spec_shows_badge(moves, now, ended)),
{
}

/// AM-11. D750 in values, for a picture that plays under the pointer: with
/// `hover` it has no button, but has one while its message is selected; with
/// `always` it has one, and so it has under each setting once play was
/// pressed. The selection gives none with `never`, nor where the system asks
/// for less motion. There is none without the pointer, none in the viewer,
/// and none once it ended.
pub proof fn lemma_am11_buttons_in_values()
    ensures
        ({
            let hover = PlayFacts {
                viewer: false,
                setting: AnimatedImages::Hover,
                pressed: None,
                pointed: true,
                selected: false,
                active: true,
                covered: false,
                on_screen: true,
                reduced_motion: false,
            };
            let selected = PlayFacts { selected: true, ..hover };
            let always = PlayFacts { setting: AnimatedImages::Always, ..hover };
            let pressed = PlayFacts { pressed: Some(true), ..hover };
            let never = PlayFacts { setting: AnimatedImages::Never, ..pressed };
            let shown = |facts: PlayFacts| spec_shows_pause(facts, Motion::Plays, false);
            &&& !shown(hover)
            &&& shown(selected)
            &&& !shown(PlayFacts { pointed: false, ..selected })
            &&& !shown(PlayFacts { setting: AnimatedImages::Never, ..selected })
            &&& !shown(PlayFacts { reduced_motion: true, ..selected })
            &&& !shown(PlayFacts { pressed: Some(false), ..selected })
            &&& shown(always)
            &&& shown(pressed)
            &&& shown(never)
            &&& shown(PlayFacts { reduced_motion: true, ..pressed })
            &&& !shown(PlayFacts { pressed: Some(false), ..always })
            &&& !shown(PlayFacts { pointed: false, ..always })
            &&& !shown(PlayFacts { viewer: true, ..always })
            &&& !spec_shows_pause(always, Motion::Plays, true)
            &&& !spec_shows_pause(always, Motion::Still, false)
            &&& !spec_shows_pause(pressed, Motion::Holds, false)
        }),
{
}

/// AM-7. What may play beside many may play beside fewer that hold less, so
/// one that stops never stops another; and asked with nothing beside it, as
/// the viewer does, the size alone decides.
pub proof fn lemma_am7_fewer_refuse_nothing(
    playing: int,
    held: int,
    fewer: int,
    less: int,
    width: int,
    height: int,
)
    requires
        fewer <= playing,
        less <= held,
    ensures
        spec_admitted(playing, held, width, height) ==> spec_admitted(fewer, less, width, height),
        spec_admitted(0, 0, width, height) <==> width > 0 && height > 0 && width * height
            <= 8_294_400,
{
}

} // verus!
