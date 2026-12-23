// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Animated pictures: whether one plays, holds the frame it shows or stands
//! still, what a press of its badge does, which pictures are tried and which
//! carry a badge, how long a frame lasts, and how many play at once (D750,
//! D751).
//!
//! Component 145 of [verification.md](../../../docs/verification.md),
//! properties AM-1 to AM-9. Two of the functions speak of a [`Motion`] in two
//! senses. [`motion`] says what a picture is to do. [`press`] and
//! [`shows_badge`] are told what it does on the screen, which is less while
//! its file has not come, or where the limits leave it no room.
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
/// is not.
pub closed spec fn spec_motion(facts: PlayFacts) -> Motion {
    if facts.viewer {
        spec_in_viewer(facts.pressed, facts.reduced_motion)
    } else if facts.pressed == Some(false) {
        Motion::Holds
    } else if !spec_wanted(facts) {
        Motion::Still
    } else if facts.active && !facts.covered {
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
/// to be, or else, unless it is a JPEG, what its sender says, or else that it
/// is a sticker or a custom emoji, or of a type that can move.
pub closed spec fn spec_worth_trying(facts: MoveFacts) -> bool {
    match (facts.learned, facts.kind, facts.stated) {
        (Some(moves), _, _) => moves,
        (None, ImageKind::Jpeg, _) => false,
        (None, _, Some(moves)) => moves,
        (None, kind, None) => facts.small || match kind {
            ImageKind::Gif | ImageKind::Apng | ImageKind::WebP => true,
            ImageKind::Png | ImageKind::Jpeg | ImageKind::Other => false,
        },
    }
}

/// AM-5. Whether an image or a sticker is taken to move without having been
/// tried: its file proved to, or its sender says so, in words or by a type
/// made for moving pictures.
pub closed spec fn spec_said_to_move(facts: MoveFacts) -> bool {
    match facts.learned {
        Some(moves) => moves,
        None => match facts.stated {
            Some(moves) => moves && !(facts.kind is Jpeg),
            None => facts.kind is Gif || facts.kind is Apng,
        },
    }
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

/// AM-8. The setting that holds for a picture: its room's, or else its
/// account's, or else the default.
pub closed spec fn spec_animated_images(
    room: Option<AnimatedImages>,
    account: Option<AnimatedImages>,
) -> AnimatedImages {
    match (room, account) {
        (Some(chosen), _) => chosen,
        (None, Some(chosen)) => chosen,
        (None, None) => AnimatedImages::Hover,
    }
}

/// The setting `timeline.animated_images`.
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
    /// It is a sticker or a custom emoji.
    pub small: bool,
    /// Its declared type.
    pub kind: ImageKind,
}

/// AM-1, AM-2. What a picture is to do: play, hold the frame it shows or be
/// its still picture.
pub fn motion(facts: PlayFacts) -> (motion: Motion)
    ensures
        motion == spec_motion(facts),
        // The same without its steps: each answer exactly when.
        motion is Plays <==> facts.pressed != Some(false) && (facts.pressed == Some(true)
            || !facts.reduced_motion) && (facts.viewer || (facts.active && !facts.covered && (
        facts.pressed == Some(true) || facts.setting is Always || (facts.setting is Hover && (
        facts.pointed || facts.selected))))),
        motion is Holds <==> facts.pressed == Some(false) || (!facts.viewer && (!facts.active
            || facts.covered) && (facts.pressed == Some(true) || (!facts.reduced_motion && (
        facts.setting is Always || (facts.setting is Hover && (facts.pointed
            || facts.selected)))))),
        motion is Still <==> facts.pressed is None && (facts.reduced_motion || (!facts.viewer && (
        facts.setting is Never || (facts.setting is Hover && !facts.pointed && !facts.selected)))),
{
    // The stub of the frozen spec: nothing ever moves.
    let _ = facts;
    Motion::Still
}

/// AM-3. What a press of a picture's badge, key or button asks for: play
/// (`true`) or pause (`false`). `now` is what it does on the screen, and
/// `ended` says that it came to its last frame for good.
pub fn press(now: Motion, ended: bool) -> (play: bool)
    ensures
        play == !spec_moving(now, ended),
        // Case by case.
        now is Plays && !ended ==> !play,
        now is Plays && ended ==> play,
        now is Holds ==> play,
        now is Still ==> play,
{
    // The stub of the frozen spec: a press always pauses.
    let _ = (now, ended);
    false
}

/// AM-4. Whether playing a picture may be tried at all, and its file fetched
/// for that.
pub fn worth_trying(facts: MoveFacts) -> (tried: bool)
    ensures
        tried == spec_worth_trying(facts),
        // Case by case, the first that applies.
        facts.learned is Some ==> tried == facts.learned->0,
        facts.learned is None && facts.kind is Jpeg ==> !tried,
        facts.learned is None && !(facts.kind is Jpeg) && facts.stated is Some ==> tried
            == facts.stated->0,
        facts.learned is None && !(facts.kind is Jpeg) && facts.stated is None ==> (tried
            <==> facts.small || facts.kind is Gif || facts.kind is Apng || facts.kind is WebP),
{
    // The stub of the frozen spec: nothing is ever tried.
    let _ = facts;
    false
}

/// AM-5. Whether an image or a sticker carries the badge that says it can
/// move. `now` and `ended` are as in [`press`]. Not to be asked of a custom
/// emoji, which has no room for one.
pub fn shows_badge(facts: MoveFacts, now: Motion, ended: bool) -> (badge: bool)
    ensures
        badge == (spec_said_to_move(facts) && !spec_moving(now, ended)),
        // Case by case: none while it moves, and else by what is known.
        now is Plays && !ended ==> !badge,
        facts.learned == Some(false) ==> !badge,
        !(now is Plays) || ended ==> {
            &&& facts.learned == Some(true) ==> badge
            &&& facts.learned is None && facts.stated == Some(true) ==> badge == !(
            facts.kind is Jpeg)
            &&& facts.learned is None && facts.stated == Some(false) ==> !badge
            &&& facts.learned is None && facts.stated is None ==> (badge <==> facts.kind is Gif
                || facts.kind is Apng)
        },
{
    // The stub of the frozen spec: no badge at all.
    let _ = (facts, now, ended);
    false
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
    // The stub of the frozen spec: what the file says.
    stated_ms
}

/// AM-7. The bytes an animation of `width` by `height` pixels is counted at
/// while it plays, or `u64::MAX` where they are more than that.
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
    // The stub of the frozen spec: nothing costs anything.
    let _ = (width, height);
    0
}

/// AM-7. Whether one more animation, of `width` by `height` pixels, may play
/// beside the `playing` that a window has, which hold `held` bytes by
/// [`cost`].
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
    // The stub of the frozen spec: nothing may play.
    let _ = (playing, held, width, height);
    false
}

/// AM-8. The setting that holds for a picture, from what its room and its
/// account set; `None` where there is no room, or nothing was read there.
pub fn animated_images(room: Option<AnimatedImages>, account: Option<AnimatedImages>) -> (chosen:
    AnimatedImages)
    ensures
        chosen == spec_animated_images(room, account),
        // Case by case.
        room is Some ==> chosen == room->0,
        room is None && account is Some ==> chosen == account->0,
        room is None && account is None ==> chosen is Hover,
{
    // The stub of the frozen spec: the default, whatever is set.
    let _ = (room, account);
    AnimatedImages::Hover
}

/// AM-1. The viewer hears what was pressed there and the system's wish for
/// less motion, and nothing else: neither the setting nor the pointer, the
/// selection, the window or what covers what.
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

/// AM-2. Out of sight, that is in a window that is not active or under the
/// viewer, a picture that would play stops at its frame, and every other is
/// what it would be in sight.
pub proof fn lemma_am2_out_of_sight_it_stops(facts: PlayFacts)
    requires
        !facts.viewer,
        !facts.active || facts.covered,
    ensures
        ({
            let seen = PlayFacts { active: true, covered: false, ..facts };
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
/// selected; holds its frame when its window stops being active; and plays
/// without the pointer once play was pressed.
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
                reduced_motion: false,
            };
            let under = PlayFacts { pointed: true, ..idle };
            &&& spec_motion(idle) == Motion::Still
            &&& spec_motion(under) == Motion::Plays
            &&& spec_motion(PlayFacts { selected: true, ..idle }) == Motion::Plays
            &&& spec_motion(PlayFacts { active: false, ..under }) == Motion::Holds
            &&& spec_motion(PlayFacts { covered: true, ..under }) == Motion::Holds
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
            let in_sight = facts.viewer || (facts.active && !facts.covered);
            &&& now is Plays ==> spec_motion(pressed) is Holds
            &&& !(now is Plays) && in_sight ==> spec_motion(pressed) is Plays
            &&& now is Plays ==> spec_motion(again) is Plays
        }),
{
}

/// AM-4. The sentence of D751 in values, for a file that was never read: a
/// picture said to move, a GIF, an APNG and a WebP are tried, and any sticker
/// or custom emoji; a PNG and a picture of another type only when said to
/// move; a JPEG never; and none that is said to stand still.
pub proof fn lemma_am4_tried_in_values()
    ensures
        ({
            let image = |kind: ImageKind, stated: Option<bool>|
                MoveFacts { stated, learned: None, small: false, kind };
            let sticker = |kind: ImageKind, stated: Option<bool>|
                MoveFacts { stated, learned: None, small: true, kind };
            &&& spec_worth_trying(image(ImageKind::Gif, None))
            &&& spec_worth_trying(image(ImageKind::Apng, None))
            &&& spec_worth_trying(image(ImageKind::WebP, None))
            &&& !spec_worth_trying(image(ImageKind::Png, None))
            &&& !spec_worth_trying(image(ImageKind::Other, None))
            &&& !spec_worth_trying(image(ImageKind::Jpeg, None))
            &&& spec_worth_trying(image(ImageKind::Png, Some(true)))
            &&& spec_worth_trying(image(ImageKind::Other, Some(true)))
            &&& !spec_worth_trying(image(ImageKind::Jpeg, Some(true)))
            &&& !spec_worth_trying(image(ImageKind::WebP, Some(false)))
            &&& !spec_worth_trying(image(ImageKind::Gif, Some(false)))
            &&& spec_worth_trying(sticker(ImageKind::Png, None))
            &&& spec_worth_trying(sticker(ImageKind::Other, None))
            &&& !spec_worth_trying(sticker(ImageKind::Jpeg, None))
            &&& !spec_worth_trying(sticker(ImageKind::Png, Some(false)))
        }),
{
}

/// AM-4, AM-5. A badge never promises what a press cannot do: whatever is
/// taken to move is worth trying. A file that was read decides both, whatever
/// was said of it.
pub proof fn lemma_am5_a_badge_can_be_pressed(facts: MoveFacts)
    ensures
        spec_said_to_move(facts) ==> spec_worth_trying(facts),
        facts.learned is Some ==> spec_said_to_move(facts) == spec_worth_trying(facts)
            && spec_worth_trying(facts) == facts.learned->0,
{
}

/// AM-5. D750 in values: a GIF that nobody spoke of has the badge while it
/// stands still, none while it plays, and has it again while it is paused and
/// once it ended; a WebP and a PNG sticker that nobody spoke of have none
/// until their file was read.
pub proof fn lemma_am5_badges_in_values()
    ensures
        ({
            let gif = MoveFacts { stated: None, learned: None, small: false, kind: ImageKind::Gif };
            let webp = MoveFacts { kind: ImageKind::WebP, ..gif };
            let sticker = MoveFacts { small: true, kind: ImageKind::Png, ..gif };
            &&& spec_said_to_move(gif)
            &&& !spec_moving(Motion::Still, false)
            &&& spec_moving(Motion::Plays, false)
            &&& !spec_moving(Motion::Holds, false)
            &&& !spec_moving(Motion::Plays, true)
            &&& !spec_said_to_move(webp)
            &&& !spec_said_to_move(sticker)
            &&& spec_said_to_move(MoveFacts { learned: Some(true), ..webp })
            &&& spec_said_to_move(MoveFacts { learned: Some(true), ..sticker })
            &&& spec_said_to_move(MoveFacts { stated: Some(true), ..webp })
            &&& !spec_said_to_move(MoveFacts { learned: Some(false), ..gif })
            &&& !spec_said_to_move(MoveFacts { stated: Some(false), ..gif })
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
