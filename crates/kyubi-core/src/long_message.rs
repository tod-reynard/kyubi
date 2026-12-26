// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! What becomes of a long message: whether it goes as a message or as a file,
//! or the user is asked first.
//!
//! Component 135 of [verification.md](../../../docs/verification.md),
//! properties LM-1 to LM-13 (D670). The shell
//!
//! - measures the text and the content it would queue, asks [`event_fits`]
//!   whether that content can be sent at all and [`step`] what to do, and
//!   calls [`step`] again where the user answers with a file or a message.
//!   *Cancel* drops the send that waited, and never comes back to [`step`];
//! - asks [`kept`] and [`keep_in`] what "Remember my choice" writes, and
//!   where;
//! - asks [`file_kind`], or [`extension_ok`] and [`kind_of`], and
//!   [`caption_end`] about the file, and [`event_fits`] whether the file's own
//!   event can be sent.
use vstd::prelude::*;

verus! {

/// LM-1. Whether a count is past a limit: it is greater, and the limit is not
/// 0, which stands for none.
pub closed spec fn spec_over(count: u64, limit: u64) -> bool {
    0 < limit < count
}

/// LM-1. Whether a draft is past the comfort limit: in its characters or in
/// its lines.
pub closed spec fn spec_past(draft: Draft, limits: Limits) -> bool {
    spec_over(draft.chars, limits.chars) || spec_over(draft.lines, limits.lines)
}

/// LM-2 to LM-5. What becomes of a draft. What the user said for this one
/// message decides first; a short one that fits goes as a message; and of the
/// rest the setting decides.
pub closed spec fn spec_step(draft: Draft, limits: Limits, read: ModeRead, choice: Choice) -> Step {
    match choice {
        Choice::File => Step::File,
        Choice::Message => spec_as_message(draft),
        Choice::Unsaid => if draft.fits && !spec_past(draft, limits) {
            Step::Message
        } else {
            match read {
                ModeRead::Value(LongMode::Automatic) => if draft.loses {
                    Step::Ask { message: draft.fits }
                } else {
                    Step::File
                },
                ModeRead::Value(LongMode::Off) => spec_as_message(draft),
                ModeRead::Value(LongMode::Ask) | ModeRead::Failed => Step::Ask {
                    message: draft.fits,
                },
            }
        },
    }
}

/// LM-2 and LM-5. A draft that is to go as a message: it does where it fits,
/// and else the user is asked, without that answer.
pub closed spec fn spec_as_message(draft: Draft) -> Step {
    if draft.fits {
        Step::Message
    } else {
        Step::Ask { message: false }
    }
}

/// LM-7. How many characters base64 without padding writes for `bytes` bytes:
/// four for each three, rounded up.
pub closed spec fn spec_base64(bytes: int) -> int {
    (4 * bytes + 2) / 3
}

/// LM-7. The most an event with this content counts at the server: the content
/// and 4,096 bytes for what the server adds. An encrypted one wraps the content
/// with 512 bytes, writes that as base64, and stands in an envelope of 1,024.
/// So does one in a room of which that is not known.
pub closed spec fn spec_event_bytes(content: int, encryption: Encryption) -> int {
    match encryption {
        Encryption::Encrypted | Encryption::Unknown => spec_base64(content + 512) + 1024 + 4096,
        Encryption::Clear => content + 4096,
    }
}

/// LM-8. What "Remember my choice" writes: a file turns the setting to
/// `automatic`, a message to `off` where it was one of the answers, and going
/// back writes nothing.
pub closed spec fn spec_kept(answer: Choice, message_possible: bool) -> Option<Kept> {
    match answer {
        Choice::File => Some(Kept::Automatic),
        Choice::Message => if message_possible {
            Some(Kept::Off)
        } else {
            None
        },
        Choice::Unsaid => None,
    }
}

/// LM-9. Where a remembered choice is written, by where the value in force
/// comes from: nowhere where the room's plain value would not win over it.
pub closed spec fn spec_keep_in(decides: Decides) -> Option<KeepIn> {
    match decides {
        Decides::Default | Decides::Application | Decides::Profile => Some(KeepIn::Profile),
        Decides::Account => Some(KeepIn::Account),
        Decides::Narrower => Some(KeepIn::Room),
        Decides::Stronger => None,
    }
}

/// LM-9. The place of a scope in the layer order of configuration.md, the
/// later one winning. A space, the room's plain value and a condition of a
/// wider scope count as the room's plain value, and what wins over that as one
/// place behind it.
pub closed spec fn spec_layer_decides(decides: Decides) -> int {
    match decides {
        Decides::Default => 1,
        Decides::Application => 2,
        Decides::Profile => 3,
        Decides::Account => 4,
        Decides::Narrower => 6,
        Decides::Stronger => 7,
    }
}

/// LM-9. The same place, of a scope a choice can be written in.
pub closed spec fn spec_layer_kept(place: KeepIn) -> int {
    match place {
        KeepIn::Profile => 3,
        KeepIn::Account => 4,
        KeepIn::Room => 6,
    }
}

/// LM-10. The kind of the file: what the setting says for a text that was read
/// as Markdown, and plain text for any other.
pub closed spec fn spec_file_kind(read_as_markdown: bool, setting: FileKind) -> FileKind {
    if read_as_markdown {
        setting
    } else {
        FileKind::Text
    }
}

/// LM-10. The kind of a file whose extension the user named: Markdown for
/// `md`, and plain text for any other.
pub closed spec fn spec_kind_of(ext: Seq<char>) -> FileKind {
    if ext =~= seq!['m', 'd'] {
        FileKind::Markdown
    } else {
        FileKind::Text
    }
}

/// LM-11. Whether a character may stand in an extension: `a` to `z` or `0` to
/// `9`.
pub closed spec fn spec_ext_char(c: char) -> bool {
    ('a' <= c && c <= 'z') || ('0' <= c && c <= '9')
}

/// LM-11. Whether an extension is one that `--as` takes: one to eight of those
/// characters.
pub closed spec fn spec_extension(ext: Seq<char>) -> bool {
    &&& 1 <= ext.len() <= 8
    &&& forall|i: int| 0 <= i < ext.len() ==> spec_ext_char(#[trigger] ext[i])
}

/// LM-12. Whether a word ends before place `at`: white space stands there and
/// none before it.
pub closed spec fn spec_word_end(line: Seq<char>, at: int) -> bool {
    &&& 0 < at < line.len()
    &&& vstd::std_specs::char::is_white_space(line[at])
    &&& !vstd::std_specs::char::is_white_space(line[at - 1])
}

/// LM-12. The cut of a line that is too long, looked for backwards from `at`:
/// the first end of a word that is met, and `most` once less than half of
/// `most` would be left.
pub closed spec fn spec_cut_back(line: Seq<char>, most: int, at: int) -> int
    decreases at,
{
    if at <= 0 || 2 * at < most {
        most
    } else if spec_word_end(line, at) {
        at
    } else {
        spec_cut_back(line, most, at - 1)
    }
}

/// LM-12. How many characters of a line its caption has: none where the text
/// hides something.
pub closed spec fn spec_caption_end(line: Seq<char>, most: int, hides: bool) -> int {
    if hides {
        0
    } else if line.len() <= most {
        line.len() as int
    } else {
        spec_cut_back(line, most, most)
    }
}

/// LM-12. The most characters of a text's first line that a caption has.
pub const CAPTION_CHARS: usize = 100;

/// The values of `composer.long_messages.send_as_file`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LongMode {
    /// A long message goes as a file.
    Automatic,
    /// The user is asked.
    Ask,
    /// A long message goes as a message while it can.
    Off,
}

/// What reading `composer.long_messages.send_as_file` for the room gave.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ModeRead {
    /// The setting's resolved value.
    Value(LongMode),
    /// Nothing answered, or the value is none of the setting's three.
    Failed,
}

/// The comfort limit: what a message may have before it counts as long. 0 is
/// no limit.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// The most characters.
    pub chars: u64,
    /// The most lines.
    pub lines: u64,
}

/// What the user said for this one message, by the question's answer or by
/// `/paste`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    /// Nothing yet. For [`kept`] alone it is also the answer *Cancel*: that one
    /// never goes to [`step`], which would decide the message afresh and could
    /// send it.
    Unsaid,
    /// Send it as a message.
    Message,
    /// Send it as a file.
    File,
}

/// What is measured of a message that is about to be sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Draft {
    /// The characters of the text as typed (Unicode scalar values).
    pub chars: u64,
    /// The lines of the text as typed: its line breaks and one.
    pub lines: u64,
    /// Whether the content that would be queued can be sent, by
    /// [`event_fits`].
    pub fits: bool,
    /// Whether a file would lose something: a spoiler that hides, or that the
    /// message is an emote or a notice.
    pub loses: bool,
}

/// What becomes of a message that is about to be sent.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Step {
    /// It goes as a message.
    Message,
    /// It goes as a file.
    File,
    /// The user is asked, and nothing is sent.
    Ask {
        /// Whether *Send as a message* is one of the answers.
        message: bool,
    },
}

/// What is known of a room's encryption.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Encryption {
    /// It is encrypted.
    Encrypted,
    /// It is not.
    Clear,
    /// That is not known. It counts as encrypted.
    Unknown,
}

/// Where the value in force of a setting comes from.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Decides {
    /// The setting's default.
    Default,
    /// All profiles.
    Application,
    /// The profile, or one it extends.
    Profile,
    /// The account.
    Account,
    /// A space, the room's plain value, or a condition of a scope wider than
    /// the room.
    Narrower,
    /// What the room's plain value would not win over: a condition of the
    /// room's own, the session or a policy file. And a setting that could not
    /// be read, of which nobody knows what decides.
    Stronger,
}

/// Where a remembered choice is written.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum KeepIn {
    /// In the window's profile.
    Profile,
    /// In the account.
    Account,
    /// In the room.
    Room,
}

/// The value a remembered choice gives
/// `composer.long_messages.send_as_file`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kept {
    /// `automatic`.
    Automatic,
    /// `off`.
    Off,
}

/// The kinds of file a long message goes as, and the values of
/// `composer.long_messages.file_type`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileKind {
    /// `message.md`, declared `text/markdown`.
    Markdown,
    /// `message.txt`, or `message` with another extension that `/paste --as`
    /// was given, declared `text/plain`.
    Text,
}

/// LM-7. The greatest content of an encrypted event: 65,536 bytes less 4,096
/// for the server's part and 1,024 for the envelope hold the base64 of 45,312
/// bytes, of which 512 are not the content's.
const ENCRYPTED_CONTENT: usize = 44_800;

/// LM-7. The greatest content of an event in clear: 65,536 bytes less 4,096 for
/// the server's part.
const CLEAR_CONTENT: usize = 61_440;

/// LM-1. Whether a count is past a limit, 0 being none.
fn over(count: u64, limit: u64) -> (r: bool)
    ensures
        r == spec_over(count, limit),
{
    limit != 0 && count > limit
}

/// LM-1. Whether a draft is past the comfort limit.
fn past(draft: Draft, limits: Limits) -> (r: bool)
    ensures
        r == spec_past(draft, limits),
{
    over(draft.chars, limits.chars) || over(draft.lines, limits.lines)
}

/// LM-2 and LM-5. What becomes of a draft that is to go as a message.
fn as_message(draft: Draft) -> (r: Step)
    ensures
        r == spec_as_message(draft),
{
    if draft.fits {
        Step::Message
    } else {
        Step::Ask { message: false }
    }
}

/// Says what becomes of a message that is about to be sent. After a question it
/// is asked again only for an answer that sends, [`Choice::File`] or
/// [`Choice::Message`].
///
/// - LM-1: a draft is past the comfort limit when it has more characters, or
///   more lines, than a limit that is not 0.
/// - LM-2: what the user said is done, but a message that cannot be sent is
///   asked about again.
/// - LM-3: unasked, a draft within the comfort limit that fits is a message,
///   whatever the setting.
/// - LM-4: past it, `automatic` sends a file, but asks where the file would
///   lose something; `off` sends the message; `ask` and a setting that cannot
///   be read ask.
/// - LM-5: what does not fit goes as a file under `automatic`, where nothing is
///   lost, and is asked about otherwise.
/// - LM-6: so nothing that does not fit is ever sent as a message, and no
///   question offers it.
/// - LM-13: the function has no precondition and never panics.
pub fn step(draft: Draft, limits: Limits, read: ModeRead, choice: Choice) -> (r: Step)
    ensures
        r == spec_step(draft, limits, read, choice),
        // LM-1 to LM-6. Exactly when it goes as a message.
        r is Message <==> draft.fits && (choice is Message || choice is Unsaid && (read
            == ModeRead::Value(LongMode::Off) || (limits.chars == 0 || draft.chars <= limits.chars)
            && (limits.lines == 0 || draft.lines <= limits.lines))),
        // LM-1 to LM-6. Exactly when it goes as a file.
        r is File <==> choice is File || choice is Unsaid && read == ModeRead::Value(
            LongMode::Automatic,
        ) && !draft.loses && (!draft.fits || limits.chars != 0 && draft.chars > limits.chars
            || limits.lines != 0 && draft.lines > limits.lines),
        // LM-6. A question offers the message exactly where it can be sent.
        r matches Step::Ask { message } ==> message == draft.fits,
{
    match choice {
        Choice::File => Step::File,
        Choice::Message => as_message(draft),
        Choice::Unsaid => if draft.fits && !past(draft, limits) {
            Step::Message
        } else {
            match read {
                ModeRead::Value(LongMode::Automatic) => if draft.loses {
                    Step::Ask { message: draft.fits }
                } else {
                    Step::File
                },
                ModeRead::Value(LongMode::Off) => as_message(draft),
                ModeRead::Value(LongMode::Ask) | ModeRead::Failed => Step::Ask {
                    message: draft.fits,
                },
            }
        },
    }
}

/// Says whether an event with a content of `content` bytes, as JSON, stays
/// within the 65,536 bytes a whole event may have.
///
/// - LM-7: counted are the content, 4,096 bytes for what the server adds, and
///   where it is encrypted its growth: 512 bytes around it, base64, and 1,024
///   for the envelope. A room of which that is not known counts as encrypted.
/// - LM-13: the function has no precondition and never panics, whatever
///   `content` is.
pub fn event_fits(content: usize, encryption: Encryption) -> (r: bool)
    ensures
        r == (spec_event_bytes(content as int, encryption) <= 65536),
        // LM-7. The greatest content of each kind of room.
        encryption is Encrypted ==> r == (content <= 44800),
        encryption is Clear ==> r == (content <= 61440),
        // LM-7. Not known is no less than encrypted.
        encryption is Unknown ==> r == (content <= 44800),
{
    match encryption {
        Encryption::Encrypted | Encryption::Unknown => content <= ENCRYPTED_CONTENT,
        Encryption::Clear => content <= CLEAR_CONTENT,
    }
}

/// Says where a remembered choice is written, by where the value in force comes
/// from, or None where no place would do: the question then has no *Remember my
/// choice*.
///
/// - LM-9: in the profile where that is the default, all profiles or the
///   profile; in the account where it is the account; in the room where it is
///   narrower and the room's plain value wins over it; and nowhere where that
///   would not.
/// - LM-13: the function has no precondition and never panics.
pub fn keep_in(decides: Decides) -> (r: Option<KeepIn>)
    ensures
        r == spec_keep_in(decides),
        // LM-9. Each place, exactly, and none.
        r == Some(KeepIn::Profile) <==> decides is Default || decides is Application
            || decides is Profile,
        r == Some(KeepIn::Account) <==> decides is Account,
        r == Some(KeepIn::Room) <==> decides is Narrower,
        r is None <==> decides is Stronger,
{
    match decides {
        Decides::Default | Decides::Application | Decides::Profile => Some(KeepIn::Profile),
        Decides::Account => Some(KeepIn::Account),
        Decides::Narrower => Some(KeepIn::Room),
        Decides::Stronger => None,
    }
}

/// Says what "Remember my choice" writes for an answer of the question, or
/// None for nothing. `message_possible` says whether *Send as a message* was
/// one of the answers, and [`Choice::Unsaid`] is *Cancel*.
///
/// - LM-8: *as a file* writes `automatic`, *as a message* `off`, and going back
///   nothing. Where no message could be sent, only the file is remembered.
/// - LM-13: the function has no precondition and never panics.
pub fn kept(answer: Choice, message_possible: bool) -> (r: Option<Kept>)
    ensures
        r == spec_kept(answer, message_possible),
        // LM-8. Each value, exactly.
        r == Some(Kept::Automatic) <==> answer is File,
        r == Some(Kept::Off) <==> answer is Message && message_possible,
{
    match answer {
        Choice::File => Some(Kept::Automatic),
        Choice::Message if message_possible => Some(Kept::Off),
        Choice::Message | Choice::Unsaid => None,
    }
}

/// Says which kind of file a long message goes as. `read_as_markdown` says
/// whether its text was read as Markdown, `setting` is
/// `composer.long_messages.file_type`.
///
/// - LM-10: Markdown exactly where the text was read so and the setting does
///   not ask for plain text.
/// - LM-13: the function has no precondition and never panics.
pub fn file_kind(read_as_markdown: bool, setting: FileKind) -> (r: FileKind)
    ensures
        r == spec_file_kind(read_as_markdown, setting),
        // LM-10. The same from the answer's side.
        r is Markdown <==> read_as_markdown && setting is Markdown,
{
    if read_as_markdown {
        setting
    } else {
        FileKind::Text
    }
}

/// Says which kind of file `/paste --as` makes, by the extension it was given,
/// without its dot, once [`extension_ok`] has taken it.
///
/// - LM-10: Markdown exactly for `md`.
/// - LM-13: the function has no precondition and never panics.
pub fn kind_of(ext: &[char]) -> (r: FileKind)
    ensures
        r == spec_kind_of(ext@),
        // LM-10. The two letters, by their codes.
        r is Markdown <==> ext@.len() == 2 && ext@[0] as u32 == 0x6D && ext@[1] as u32 == 0x64,
{
    if ext.len() == 2 && ext[0] == 'm' && ext[1] == 'd' {
        FileKind::Markdown
    } else {
        FileKind::Text
    }
}

/// Says whether `/paste --as` takes this extension, given without its dot.
///
/// - LM-11: it has one to eight characters, each `a` to `z` or `0` to `9`.
/// - LM-13: the function has no precondition and never panics.
pub fn extension_ok(ext: &[char]) -> (r: bool)
    ensures
        r == spec_extension(ext@),
        // LM-11. What is refused, by the characters' codes.
        !r <==> ext@.len() == 0 || ext@.len() > 8 || exists|i: int|
            0 <= i < ext@.len() && {
                let c = #[trigger] ext@[i] as u32;
                c < 0x30 || 0x39 < c < 0x61 || 0x7A < c
            },
{
    if ext.is_empty() || ext.len() > 8 {
        return false;
    }
    let mut i = 0;
    while i < ext.len()
        invariant
            i <= ext@.len(),
            forall|j: int| 0 <= j < i ==> spec_ext_char(#[trigger] ext@[j]),
        decreases ext@.len() - i,
    {
        if !matches!(ext[i], 'a'..='z' | '0'..='9') {
            return false;
        }
        i += 1;
    }
    true
}

/// Says how many characters of `line`, the first line of a text, its caption
/// has when it may have `most`, which is [`CAPTION_CHARS`] for a long message.
/// `hides` says whether the text, in this line or another, hides something.
///
/// - LM-12: none where the text hides something. Else the whole line where it
///   is no longer than that. Else it is cut where the last word ends that
///   leaves at least half of `most`, so that no white space stands before the
///   cut, and at `most` where no word ends there.
/// - LM-13: the function has no precondition and never panics; its answer is
///   never past the line's end nor over `most`.
pub fn caption_end(line: &[char], most: usize, hides: bool) -> (end: usize)
    ensures
        end == spec_caption_end(line@, most as int, hides),
        // LM-12. A text that hides something gives nothing away, however short
        // its first line is.
        hides ==> end == 0,
        // LM-12, LM-13. Never past the end, and never too long.
        end <= line@.len() && end <= most,
        // LM-12. A line that is short enough is not cut.
        !hides && line@.len() <= most ==> end == line@.len(),
        // LM-12. A cut leaves at least half, and one before `most` stands
        // between a word and the white space after it.
        !hides && line@.len() > most ==> most <= 2 * end,
        !hides && line@.len() > most && end < most ==> vstd::std_specs::char::is_white_space(
            line@[end as int],
        ) && !vstd::std_specs::char::is_white_space(line@[end - 1]),
        // LM-12. Where a word ends in that half, the cut is at the end of one,
        // and no later word ends there.
        !hides && line@.len() > most ==> forall|k: int|
            0 < k <= most && most <= 2 * k && vstd::std_specs::char::is_white_space(
                #[trigger] line@[k],
            ) && !vstd::std_specs::char::is_white_space(line@[k - 1]) ==> {
                &&& k <= end
                &&& vstd::std_specs::char::is_white_space(line@[end as int])
                &&& !vstd::std_specs::char::is_white_space(line@[end - 1])
            },
{
    if hides {
        return 0;
    }
    if line.len() <= most {
        return line.len();
    }
    proof {
        lemma_the_cut_is_the_last_end(line@, most as int, most as int);
    }
    let mut at = most;
    while at > 0 && at >= most - at
        invariant
            !hides,
            at <= most < line@.len(),
            spec_cut_back(line@, most as int, at as int) == spec_cut_back(
                line@,
                most as int,
                most as int,
            ),
        decreases at,
    {
        if line[at].is_whitespace() && !line[at - 1].is_whitespace() {
            proof {
                lemma_the_cut_is_the_last_end(line@, most as int, most as int);
            }
            return at;
        }
        at -= 1;
    }
    most
}

/// LM-12. What [`spec_cut_back`] finds from `at`: a cut that leaves at least
/// half of `most`, the end of a word where it is before `most`, and the last
/// one of those up to `at`.
proof fn lemma_the_cut_is_the_last_end(line: Seq<char>, most: int, at: int)
    requires
        0 <= at <= most < line.len(),
    ensures
        ({
            let end = spec_cut_back(line, most, at);
            &&& 0 <= end <= most
            &&& most <= 2 * end
            &&& end < most ==> spec_word_end(line, end)
            &&& forall|k: int|
                0 < k <= at && most <= 2 * k && vstd::std_specs::char::is_white_space(
                    #[trigger] line[k],
                ) && !vstd::std_specs::char::is_white_space(line[k - 1]) ==> k <= end
                    && spec_word_end(line, end)
        }),
    decreases at,
{
    if at > 0 && 2 * at >= most && !spec_word_end(line, at) {
        lemma_the_cut_is_the_last_end(line, most, at - 1);
    }
}

/// LM-1 to LM-5, in values, with D670's limits of 4,000 characters and 100
/// lines: a draft at both limits, one past each, one past neither where there
/// is no limit, and one that does not fit though it is short.
pub proof fn lemma_lm4_the_defaults_in_values()
    ensures
        ({
            let limits = Limits { chars: 4000, lines: 100 };
            let none = Limits { chars: 0, lines: 0 };
            let at = Draft { chars: 4000, lines: 100, fits: true, loses: false };
            let wide = Draft { chars: 4001, lines: 1, fits: true, loses: false };
            let tall = Draft { chars: 300, lines: 101, fits: true, loses: false };
            let hiding = Draft { chars: 4001, lines: 1, fits: true, loses: true };
            let huge = Draft { chars: 60000, lines: 900, fits: false, loses: false };
            let huge_hiding = Draft { chars: 60000, lines: 900, fits: false, loses: true };
            let automatic = ModeRead::Value(LongMode::Automatic);
            let ask = ModeRead::Value(LongMode::Ask);
            let off = ModeRead::Value(LongMode::Off);
            &&& spec_step(at, limits, automatic, Choice::Unsaid) == Step::Message
            &&& spec_step(at, limits, ask, Choice::Unsaid) == Step::Message
            &&& spec_step(at, limits, ModeRead::Failed, Choice::Unsaid) == Step::Message
            &&& spec_step(wide, limits, automatic, Choice::Unsaid) == Step::File
            &&& spec_step(tall, limits, automatic, Choice::Unsaid) == Step::File
            &&& spec_step(wide, limits, ask, Choice::Unsaid) == Step::Ask { message: true }
            &&& spec_step(tall, limits, ask, Choice::Unsaid) == Step::Ask { message: true }
            &&& spec_step(tall, limits, ModeRead::Failed, Choice::Unsaid) == Step::Ask {
                message: true,
            }
            &&& spec_step(wide, limits, off, Choice::Unsaid) == Step::Message
            &&& spec_step(hiding, limits, automatic, Choice::Unsaid) == Step::Ask { message: true }
            &&& spec_step(hiding, limits, automatic, Choice::File) == Step::File
            &&& spec_step(at, limits, off, Choice::File) == Step::File
            &&& spec_step(wide, none, automatic, Choice::Unsaid) == Step::Message
            &&& spec_step(wide, Limits { chars: 0, lines: 100 }, ask, Choice::Unsaid)
                == Step::Message
            &&& spec_step(tall, Limits { chars: 4000, lines: 0 }, ask, Choice::Unsaid)
                == Step::Message
            &&& spec_step(huge, limits, automatic, Choice::Unsaid) == Step::File
            &&& spec_step(huge, none, automatic, Choice::Unsaid) == Step::File
            &&& spec_step(huge, limits, ask, Choice::Unsaid) == Step::Ask { message: false }
            &&& spec_step(huge, none, off, Choice::Unsaid) == Step::Ask { message: false }
            &&& spec_step(huge, limits, ModeRead::Failed, Choice::Unsaid) == Step::Ask {
                message: false,
            }
            &&& spec_step(huge_hiding, limits, automatic, Choice::Unsaid) == Step::Ask {
                message: false,
            }
            &&& spec_step(huge, limits, off, Choice::Message) == Step::Ask { message: false }
        }),
{
}

/// LM-2 and LM-6. A question ends: whatever was read and asked, the answer *as
/// a file* gives the file at once, and *as a message* the message wherever the
/// question offered it. *Cancel* is no such answer and never comes here.
pub proof fn lemma_lm2_an_answer_is_not_asked_about_again(
    draft: Draft,
    limits: Limits,
    read: ModeRead,
    later: ModeRead,
)
    ensures
        spec_step(draft, limits, later, Choice::File) == Step::File,
        spec_step(draft, limits, read, Choice::Unsaid) == (Step::Ask { message: true })
            ==> spec_step(draft, limits, later, Choice::Message) == Step::Message,
{
}

/// LM-4. A setting that cannot be read does what `ask` does, for every draft,
/// so it never sends what is long unasked.
pub proof fn lemma_lm4_unread_asks(draft: Draft, limits: Limits, choice: Choice)
    ensures
        spec_step(draft, limits, ModeRead::Failed, choice) == spec_step(
            draft,
            limits,
            ModeRead::Value(LongMode::Ask),
            choice,
        ),
        choice is Unsaid && spec_past(draft, limits) ==> spec_step(
            draft,
            limits,
            ModeRead::Failed,
            choice,
        ) is Ask,
{
}

/// LM-7. Base64 in values, by RFC 4648 without its padding, and the event's
/// size at each limit and one byte past it. What fits in an encrypted room fits
/// in any, so counting an unknown room as encrypted errs on the safe side.
pub proof fn lemma_lm7_sizes_in_values(content: int)
    requires
        0 <= content,
    ensures
        spec_base64(0) == 0,
        spec_base64(1) == 2,
        spec_base64(2) == 3,
        spec_base64(3) == 4,
        spec_base64(4) == 6,
        spec_event_bytes(0, Encryption::Clear) == 4096,
        spec_event_bytes(61440, Encryption::Clear) == 65536,
        spec_event_bytes(0, Encryption::Encrypted) == 5803,
        spec_event_bytes(44800, Encryption::Encrypted) == 65536,
        spec_event_bytes(44801, Encryption::Encrypted) == 65538,
        spec_event_bytes(44800, Encryption::Unknown) == 65536,
        spec_event_bytes(44801, Encryption::Unknown) == 65538,
        spec_event_bytes(content, Encryption::Clear) < spec_event_bytes(
            content,
            Encryption::Encrypted,
        ),
        spec_event_bytes(content, Encryption::Clear) < spec_event_bytes(
            content,
            Encryption::Unknown,
        ),
{
}

/// LM-8. What is remembered is what the user will see: once it is the
/// setting's value, a message like the one the question was about goes unasked
/// the way that was chosen, unless a file would lose something.
pub proof fn lemma_lm8_what_is_kept_is_done_next_time(draft: Draft, limits: Limits)
    requires
        spec_step(draft, limits, ModeRead::Value(LongMode::Ask), Choice::Unsaid) is Ask,
    ensures
        spec_kept(Choice::File, draft.fits) == Some(Kept::Automatic),
        !draft.loses ==> spec_step(
            draft,
            limits,
            ModeRead::Value(LongMode::Automatic),
            Choice::Unsaid,
        ) == Step::File,
        spec_kept(Choice::Message, draft.fits) == Some(Kept::Off) <==> spec_step(
            draft,
            limits,
            ModeRead::Value(LongMode::Off),
            Choice::Unsaid,
        ) == Step::Message,
{
}

/// LM-9. The choice is written in the widest of the three places that is not
/// overruled by the value in force: no earlier in the layer order than where
/// that comes from, and no wider place is. It is written nowhere only where
/// each of the three is overruled.
pub proof fn lemma_lm9_the_widest_place_that_wins(decides: Decides, other: KeepIn)
    ensures
        match spec_keep_in(decides) {
            Some(place) => {
                &&& spec_layer_decides(decides) <= spec_layer_kept(place)
                &&& spec_layer_decides(decides) <= spec_layer_kept(other) ==> spec_layer_kept(place)
                    <= spec_layer_kept(other)
            },
            None => spec_layer_kept(other) < spec_layer_decides(decides),
        },
{
}

/// LM-10, in values: `md` is Markdown, and `txt`, `rs`, `markdown`, `mdx`, `m`,
/// the capitals `MD` and no extension at all are plain text.
pub proof fn lemma_lm10_kinds_in_values()
    ensures
        spec_kind_of(seq!['m', 'd']) == FileKind::Markdown,
        spec_kind_of(seq!['t', 'x', 't']) == FileKind::Text,
        spec_kind_of(seq!['r', 's']) == FileKind::Text,
        spec_kind_of(seq!['m', 'a', 'r', 'k', 'd', 'o', 'w', 'n']) == FileKind::Text,
        spec_kind_of(seq!['m', 'd', 'x']) == FileKind::Text,
        spec_kind_of(seq!['m']) == FileKind::Text,
        spec_kind_of(seq!['M', 'D']) == FileKind::Text,
        spec_kind_of(Seq::<char>::empty()) == FileKind::Text,
{
    assert(seq!['r', 's'][0] != 'm');
    assert(seq!['M', 'D'][0] != 'm');
}

/// LM-11, in values: extensions D670 names and others of its form, and what is
/// refused: none, a dot, a path, a capital, a letter with an accent, a hyphen,
/// and nine letters.
pub proof fn lemma_lm11_extensions_in_values()
    ensures
        spec_extension(seq!['m', 'd']),
        spec_extension(seq!['r', 's']),
        spec_extension(seq!['7', 'z']),
        spec_extension(seq!['a', 'z', '0', '9', 'l', 'o', 'g', 's']),
        !spec_extension(Seq::<char>::empty()),
        !spec_extension(seq!['.', 'r', 's']),
        !spec_extension(seq!['a', '/', 'b']),
        !spec_extension(seq!['R', 'S']),
        !spec_extension(seq!['\u{E9}']),
        !spec_extension(seq!['a', '-', 'b']),
        !spec_extension(seq!['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i']),
{
    assert(!spec_ext_char(seq!['.', 'r', 's'][0]));
    assert(!spec_ext_char(seq!['a', '/', 'b'][1]));
    assert(!spec_ext_char(seq!['R', 'S'][0]));
    assert(!spec_ext_char(seq!['\u{E9}'][0]));
    assert(!spec_ext_char(seq!['a', '-', 'b'][1]));
}

/// LM-12, in values, for captions of at most ten characters: "hello big
/// world" is cut before its second space; a space after five characters leaves
/// half and is taken, one after four does not; a run of spaces is left out
/// whole; a word that ends exactly at ten characters stays; one word is cut
/// within; and a line of ten characters is kept, its last space too. Where the
/// text hides something nothing is left of a short line or a long one. And
/// D670's most: 100 characters.
pub proof fn lemma_lm12_captions_in_values()
    ensures
        CAPTION_CHARS == 100,
        spec_caption_end(
            seq!['h', 'e', 'l', 'l', 'o', ' ', 'b', 'i', 'g', ' ', 'w', 'o', 'r', 'l', 'd'],
            10,
            false,
        ) == 9,
        spec_caption_end(
            seq!['h', 'e', 'l', 'l', 'o', ' ', 'b', 'i', 'g', 'g', 'e', 's', 't'],
            10,
            false,
        ) == 5,
        spec_caption_end(
            seq!['h', 'e', 'l', 'l', ' ', 'b', 'i', 'g', 'g', 'e', 's', 't'],
            10,
            false,
        ) == 10,
        spec_caption_end(
            seq!['h', 'e', 'l', 'l', 'o', 's', ' ', '\u{3000}', '\u{9}', ' ', ' ', 'w'],
            10,
            false,
        ) == 6,
        spec_caption_end(
            seq!['a', 'b', 'c', ' ', 'e', 'f', 'g', 'h', 'i', 'j', ' ', 'k'],
            10,
            false,
        ) == 10,
        spec_caption_end(seq!['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k'], 10, false)
            == 10,
        spec_caption_end(seq!['a', 'b', 'c', 'd', 'e', 'f', ' ', 'h', 'i', ' '], 10, false) == 10,
        spec_caption_end(Seq::<char>::empty(), 10, false) == 0,
        spec_caption_end(seq!['a', ' ', 'b'], 0, false) == 0,
        spec_caption_end(seq!['a', 'b', 'c'], 10, true) == 0,
        spec_caption_end(
            seq!['h', 'e', 'l', 'l', 'o', ' ', 'b', 'i', 'g', 'g', 'e', 's', 't'],
            10,
            true,
        ) == 0,
{
    assert(spec_caption_end(
        seq!['h', 'e', 'l', 'l', 'o', ' ', 'b', 'i', 'g', ' ', 'w', 'o', 'r', 'l', 'd'],
        10,
        false,
    ) == 9) by (compute);
    assert(spec_caption_end(
        seq!['h', 'e', 'l', 'l', 'o', ' ', 'b', 'i', 'g', 'g', 'e', 's', 't'],
        10,
        false,
    ) == 5) by (compute);
    assert(spec_caption_end(
        seq!['h', 'e', 'l', 'l', ' ', 'b', 'i', 'g', 'g', 'e', 's', 't'],
        10,
        false,
    ) == 10) by (compute);
    assert(spec_caption_end(
        seq!['h', 'e', 'l', 'l', 'o', 's', ' ', '\u{3000}', '\u{9}', ' ', ' ', 'w'],
        10,
        false,
    ) == 6) by (compute);
    assert(spec_caption_end(
        seq!['a', 'b', 'c', ' ', 'e', 'f', 'g', 'h', 'i', 'j', ' ', 'k'],
        10,
        false,
    ) == 10) by (compute);
    assert(spec_caption_end(seq!['a', 'b', 'c', 'd', 'e', 'f', 'g', 'h', 'i', 'j', 'k'], 10, false)
        == 10) by (compute);
}

} // verus!
