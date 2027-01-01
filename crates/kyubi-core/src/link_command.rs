// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The command that Kyubi gives the system for links: its own path, `--open-link` and
//! the link as one argument; and the desktop file around it on Linux.
//!
//! Component 141 of [verification.md](../../../docs/verification.md),
//! properties KL-23 and KL-20, and for KL-22 what a command of Kyubi's is (D712).
//!
//! Each system reads such a text by rules of its own, and what it reads otherwise
//! than it was meant starts another program or takes a link apart. So the contract
//! of [`link_command`] is a reading back: `spec_reads` says what the system makes of
//! a text, by its documentation, and it makes the path, the flag and the link of it.
//! The reader says nothing (`None`) of a text whose reading the documentation leaves
//! open, or that uses a rule Kyubi has no need of.
use crate::link_list::{characters, stands_at};
#[cfg(verus_only)]
use crate::link_list::{lemma_cut_joined, lemma_cut_whole, spec_cut};
#[cfg(verus_only)]
use crate::outside_link::OPEN_LINK;
use vstd::prelude::*;
use vstd::slice::slice_subrange;

verus! {

/// The system that hands links over, and reads what is written for them.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum LinkSystem {
    /// Windows: the default value of `shell\open\command`, a `REG_SZ`.
    Windows,
    /// Linux: what stands after `Exec=` in a desktop file, as it stands there.
    Linux,
}

/// KL-23. One argument that a program gets, as a spec value.
pub ghost enum ArgModel {
    /// This text.
    Text {
        /// The text.
        text: Seq<char>,
    },
    /// The place of the link that was clicked, with nothing else in it. On Linux the
    /// link is put in after the line was cut, so it is this one argument, whatever it
    /// holds. On Windows it is put in before, so it is this one argument only where it
    /// does not end its quotes (`lemma_kl23_what_stands_in_the_links_place`).
    Link,
}

/// KL-23. What the system is to read: the program, the flag and the link.
pub open spec fn spec_meant(path: Seq<char>) -> Seq<ArgModel> {
    seq![ArgModel::Text { text: path }, ArgModel::Text { text: OPEN_LINK@ }, ArgModel::Link]
}

/// KL-23. A control character of ASCII. No path that holds one is written.
pub open spec fn spec_control(c: char) -> bool {
    c < ' ' || c == '\u{7F}'
}

/// KL-23. A letter of ASCII, as the name of a drive is one.
pub open spec fn spec_letter(c: char) -> bool {
    'a' <= c <= 'z' || 'A' <= c <= 'Z'
}

/// KL-23. Whether a path says by itself which file it is, whatever folder and drive the
/// reader is in: on Linux it begins with `/`, and on Windows with a drive and `\`, or
/// with two `\`. Any other is looked for, and another program can be found.
pub closed spec fn spec_absolute(system: LinkSystem, path: Seq<char>) -> bool {
    match system {
        LinkSystem::Windows => {
            ||| path.len() >= 3 && spec_letter(path[0]) && path[1] == ':' && path[2] == '\\'
            ||| path.len() >= 2 && path[0] == '\\' && path[1] == '\\'
        },
        LinkSystem::Linux => path.len() >= 1 && path[0] == '/',
    }
}

/// KL-23. Whether the system has a way to write a path. It is an absolute one. Windows
/// has none for `%`, which it reads as the start of a placeholder wherever it stands,
/// nor for `"`, which no path there holds. A desktop file's program may hold no `=`.
pub closed spec fn spec_quotable(system: LinkSystem, path: Seq<char>) -> bool {
    &&& spec_absolute(system, path)
    &&& !path.contains('\u{7F}')
    &&& forall|k: int| 0 <= k < path.len() ==> ' ' <= #[trigger] path[k]
    &&& match system {
        LinkSystem::Windows => !path.contains('"') && !path.contains('%'),
        LinkSystem::Linux => !path.contains('='),
    }
}

/// KL-23. A character of a path as it is written inside the quotes of an `Exec` key.
/// The quoting puts a backslash before four characters, and the rule for all texts of a
/// desktop file doubles each backslash after that. `%` is doubled.
pub closed spec fn spec_exec_char(c: char) -> Seq<char> {
    if c == '\\' {
        seq!['\\', '\\', '\\', '\\']
    } else if c == '"' || c == '`' || c == '$' {
        seq!['\\', '\\', c]
    } else if c == '%' {
        seq!['%', '%']
    } else {
        seq![c]
    }
}

/// KL-23. A path as it is written inside the quotes of an `Exec` key.
pub closed spec fn spec_exec_path(path: Seq<char>) -> Seq<char>
    decreases path.len(),
{
    if path.len() == 0 {
        Seq::empty()
    } else {
        spec_exec_path(path.drop_last()) + spec_exec_char(path.last())
    }
}

/// KL-23. The text of the command.
pub closed spec fn spec_command(system: LinkSystem, path: Seq<char>) -> Seq<char> {
    match system {
        LinkSystem::Windows => "\""@ + path + "\" --open-link \"%1\""@,
        LinkSystem::Linux => "\""@ + spec_exec_path(path) + "\" --open-link %u"@,
    }
}

/// KL-23. A text of a desktop file with its escapes undone, the first thing that is
/// done with a value. Nothing where an escape is none of the five it has.
pub open spec fn spec_unescaped(value: Seq<char>) -> Option<Seq<char>>
    decreases value.len(),
{
    if value.len() == 0 {
        Some(Seq::empty())
    } else if value[0] != '\\' {
        match spec_unescaped(value.skip(1)) {
            Some(rest) => Some(seq![value[0]] + rest),
            None => None,
        }
    } else if value.len() == 1 {
        None
    } else {
        let stands_for = if value[1] == '\\' {
            Some('\\')
        } else if value[1] == 's' {
            Some(' ')
        } else if value[1] == 'n' {
            Some('\n')
        } else if value[1] == 't' {
            Some('\t')
        } else if value[1] == 'r' {
            Some('\r')
        } else {
            None
        };
        match (stands_for, spec_unescaped(value.skip(2))) {
            (Some(c), Some(rest)) => Some(seq![c] + rest),
            _ => None,
        }
    }
}

/// KL-23. An argument of a command line before its placeholders are looked at.
pub ghost struct Word {
    /// What it holds, its quotes undone.
    pub text: Seq<char>,
    /// Whether it stood in quotes.
    pub quoted: bool,
}

/// KL-23. Where in a command line the reader is.
pub ghost enum Reading {
    /// Between two arguments.
    Between,
    /// In an argument without quotes.
    Plain,
    /// In an argument in quotes.
    Quoted,
    /// In quotes, after a backslash that says how the next character is read.
    Escaped,
    /// Right after the quotes that end an argument.
    Closed,
    /// At a text that this reader says nothing of.
    Lost,
}

/// KL-23. A reader of a command line.
pub ghost struct Reader {
    /// The arguments it has read to their ends.
    pub words: Seq<Word>,
    /// What it has of the one it is in.
    pub text: Seq<char>,
    /// Where it is.
    pub at: Reading,
}

/// KL-23. Whether a character, but for a space, cannot stand in an argument without
/// quotes. For Linux these are the reserved ones of the Desktop Entry Specification;
/// for Windows the two that its rule for quotes is about.
pub open spec fn spec_reserved(system: LinkSystem, c: char) -> bool {
    match system {
        LinkSystem::Windows => c == '"' || c == '\\',
        LinkSystem::Linux => "\"'\\><~|&;$*?#()`"@.contains(c),
    }
}

/// KL-23. The reader after one more character. In both systems an argument in quotes
/// is one argument, and a space ends one without. In a desktop file a backslash in
/// quotes takes the meaning of the next character away, which is one of the four that
/// cannot stand there without one. On
/// Windows it is a character like any other in the first argument, the program; what it
/// means in a later one hangs on what follows, and this reader says nothing of it.
pub open spec fn spec_read_on(system: LinkSystem, reader: Reader, c: char) -> Reader {
    let ended = |quoted: bool| reader.words.push(Word { text: reader.text, quoted });
    let lost = Reader { at: Reading::Lost, ..reader };
    if spec_control(c) {
        lost
    } else {
        match reader.at {
            Reading::Between => if c == ' ' {
                reader
            } else if c == '"' {
                Reader { text: Seq::empty(), at: Reading::Quoted, ..reader }
            } else if spec_reserved(system, c) {
                lost
            } else {
                Reader { text: seq![c], at: Reading::Plain, ..reader }
            },
            Reading::Plain => if c == ' ' {
                Reader { words: ended(false), at: Reading::Between, ..reader }
            } else if spec_reserved(system, c) {
                lost
            } else {
                Reader { text: reader.text.push(c), ..reader }
            },
            Reading::Quoted => if c == '"' {
                Reader { words: ended(true), at: Reading::Closed, ..reader }
            } else if c == '\\' && system is Linux {
                Reader { at: Reading::Escaped, ..reader }
            } else if system is Linux && (c == '`' || c == '$') {
                lost
            } else if c == '\\' && reader.words.len() > 0 {
                lost
            } else {
                Reader { text: reader.text.push(c), ..reader }
            },
            Reading::Escaped => if c == '"' || c == '`' || c == '$' || c == '\\' {
                Reader { text: reader.text.push(c), at: Reading::Quoted, ..reader }
            } else {
                lost
            },
            Reading::Closed => if c == ' ' {
                Reader { at: Reading::Between, ..reader }
            } else {
                lost
            },
            Reading::Lost => reader,
        }
    }
}

/// KL-23. The reader after a whole text.
pub open spec fn spec_reader(system: LinkSystem, line: Seq<char>) -> Reader
    decreases line.len(),
{
    if line.len() == 0 {
        Reader { words: Seq::empty(), text: Seq::empty(), at: Reading::Between }
    } else {
        spec_read_on(system, spec_reader(system, line.drop_last()), line.last())
    }
}

/// KL-23. The arguments that a command line has, before placeholders.
pub open spec fn spec_words(system: LinkSystem, line: Seq<char>) -> Option<Seq<Word>> {
    let reader = spec_reader(system, line);
    match reader.at {
        Reading::Between => Some(reader.words),
        Reading::Closed => Some(reader.words),
        Reading::Plain => Some(reader.words.push(Word { text: reader.text, quoted: false })),
        _ => None,
    }
}

/// KL-23. A text of an `Exec` key with `%%` read as `%`. Nothing where any other `%`
/// stands in it.
pub open spec fn spec_percents(text: Seq<char>) -> Option<Seq<char>>
    decreases text.len(),
{
    if text.len() == 0 {
        Some(Seq::empty())
    } else if text[0] != '%' {
        match spec_percents(text.skip(1)) {
            Some(rest) => Some(seq![text[0]] + rest),
            None => None,
        }
    } else if text.len() > 1 && text[1] == '%' {
        match spec_percents(text.skip(2)) {
            Some(rest) => Some(seq!['%'] + rest),
            None => None,
        }
    } else {
        None
    }
}

/// KL-23. What a program gets for an argument. The link is one argument where its
/// placeholder is alone in it: on Windows `%1` in quotes, since the link is put in
/// before the line is taken apart; in a desktop file `%u` without, since a placeholder
/// in quotes is undefined there and the link is put in after.
pub open spec fn spec_argument(system: LinkSystem, word: Word) -> Option<ArgModel> {
    match system {
        LinkSystem::Windows => if word.quoted && word.text == "%1"@ {
            Some(ArgModel::Link)
        } else if word.text.contains('%') {
            None
        } else {
            Some(ArgModel::Text { text: word.text })
        },
        LinkSystem::Linux => if !word.quoted && word.text == "%u"@ {
            Some(ArgModel::Link)
        } else {
            match spec_percents(word.text) {
                Some(text) => Some(ArgModel::Text { text }),
                None => None,
            }
        },
    }
}

/// KL-23. What the system makes of a text that is given to it as the command: the
/// program and its arguments. Nothing where its documentation does not say, or where it
/// says that the text is wrong.
pub open spec fn spec_reads(system: LinkSystem, text: Seq<char>) -> Option<Seq<ArgModel>> {
    let line = match system {
        LinkSystem::Windows => Some(text),
        LinkSystem::Linux => spec_unescaped(text),
    };
    match line {
        None => None,
        Some(line) => spec_reads_line(system, line),
    }
}

/// KL-23. What the system makes of a command line: the second half of `spec_reads`, once
/// the escapes of a desktop file are undone.
pub open spec fn spec_reads_line(system: LinkSystem, line: Seq<char>) -> Option<Seq<ArgModel>> {
    match spec_words(system, line) {
        None => None,
        Some(words) => if words.len() == 0 || (system is Linux && words[0].text.contains('='))
            || exists|k: int|
            0 <= k < words.len() && spec_argument(system, #[trigger] words[k]) is None {
            None
        } else {
            Some(Seq::new(words.len(), |k: int| spec_argument(system, words[k])->0))
        },
    }
}

/// KL-22, KL-23. Whether a text is a command as Kyubi writes it for Windows, with any
/// path. Nothing else that Windows reads alike counts, such as one without quotes.
pub closed spec fn spec_is_command(text: Seq<char>) -> bool {
    exists|path: Seq<char>| #[trigger]
        spec_quotable(LinkSystem::Windows, path) && text == spec_command(LinkSystem::Windows, path)
}

/// KL-23. The line that Windows gives a program for a link: the command with the link's
/// text in the place of `%1`.
pub open spec fn spec_launched(path: Seq<char>, link: Seq<char>) -> Seq<char> {
    "\""@ + path + "\" --open-link \""@ + link + "\""@
}

/// KL-23. The text of `kyubi-links.desktop`, around a command.
pub open spec fn spec_desktop_file(command: Seq<char>) -> Seq<char> {
    "[Desktop Entry]\nType=Application\nName=Kyubi\nNoDisplay=true\nExec="@ + command + "\n"@
}

/// Writes the command that opens a link with the program at `path`: the running
/// program's own, or the `AppImage`'s. Nothing where the system has no way to write that
/// path, and then nothing is registered. The shell has no command either for a path
/// that is not UTF-8, which cannot be given here: it does not ask with one in which
/// something was replaced, since that names another file.
///
/// - KL-23: the text reads back, by the rules of the system that gets it, as three
///   arguments: this path, `--open-link` and the place of the link. There is none
///   exactly where the path is not absolute (on Linux it begins with `/`, on Windows
///   with a letter, `:` and `\`, or with two `\`) or holds a control character, for
///   Windows also `"` or `%`, and for a desktop file also `=`.
/// - KL-20: the function has no precondition and never panics.
pub fn link_command(system: LinkSystem, path: &str) -> (command: Option<String>)
    ensures
        command is Some <==> spec_quotable(system, path@),
        command matches Some(text) ==> text@ == spec_command(system, path@),
        // KL-23, a second time.
        command matches Some(text) ==> spec_reads(system, text@) == Some(spec_meant(path@)),
        command is None <==> (match system {
            LinkSystem::Linux => path@.len() == 0 || path@[0] != '/',
            LinkSystem::Windows => path@.len() < 2 || (path@[0] != '\\' || path@[1] != '\\') && (
            path@.len() < 3 || !('a' <= path@[0] <= 'z' || 'A' <= path@[0] <= 'Z') || path@[1]
                != ':' || path@[2] != '\\'),
        }) || exists|k: int|
            0 <= k < path@.len() && {
                let c = #[trigger] path@[k];
                ||| spec_control(c)
                ||| system is Windows && (c == '"' || c == '%')
                ||| system is Linux && c == '='
            },
{
    if !quotable(system, path) {
        return None;
    }
    let mut command = String::new();
    command.push('"');
    proof {
        reveal_strlit("\"");
        assert(command@ =~= "\""@);
    }
    match system {
        LinkSystem::Windows => {
            command.push_str(path);
            command.push_str("\" --open-link \"%1\"");
        },
        LinkSystem::Linux => {
            push_exec_path(&mut command, path);
            command.push_str("\" --open-link %u");
        },
    }
    proof {
        match system {
            LinkSystem::Windows => lemma_windows_reads_back(path@),
            LinkSystem::Linux => lemma_linux_reads_back(path@),
        }
    }
    Some(command)
}

// KL-23. Whether the system has a way to write a path.
fn quotable(system: LinkSystem, path: &str) -> (r: bool)
    ensures
        r == spec_quotable(system, path@),
{
    let path = characters(path);
    let r = absolute(system, &path) && none_refused(system, &path);
    assert(r == spec_quotable(system, path@));
    r
}

// Whether a path is an absolute one.
fn absolute(system: LinkSystem, path: &[char]) -> (absolute: bool)
    ensures
        absolute == spec_absolute(system, path@),
{
    match system {
        LinkSystem::Windows => {
            path.len() >= 3 && path[0].is_ascii_alphabetic() && path[1] == ':' && path[2] == '\\'
                || path.len() >= 2 && path[0] == '\\' && path[1] == '\\'
        },
        LinkSystem::Linux => !path.is_empty() && path[0] == '/',
    }
}

// Whether a path holds no character for which it has no command.
fn none_refused(system: LinkSystem, path: &[char]) -> (none: bool)
    ensures
        none <==> forall|k: int|
            0 <= k < path@.len() ==> !spec_refused(system, #[trigger] path@[k]),
{
    let mut at: usize = 0;
    while at < path.len()
        invariant
            at <= path@.len(),
            forall|k: int| 0 <= k < at ==> !spec_refused(system, #[trigger] path@[k]),
        decreases path@.len() - at,
    {
        let c = path[at];
        let refused = c < ' ' || c == '\u{7F}' || match system {
            LinkSystem::Windows => c == '"' || c == '%',
            LinkSystem::Linux => c == '=',
        };
        if refused {
            assert(spec_refused(system, path@[at as int]));
            return false;
        }
        at += 1;
    }
    true
}

// A character for which a path has no command.
spec fn spec_refused(system: LinkSystem, c: char) -> bool {
    ||| spec_control(c)
    ||| system is Windows && (c == '"' || c == '%')
    ||| system is Linux && c == '='
}

// KL-23. Writes a path as it stands inside the quotes of an `Exec` key.
fn push_exec_path(command: &mut String, path: &str)
    ensures
        final(command)@ == old(command)@ + spec_exec_path(path@),
{
    let ghost before = command@;
    for c in it: path.chars()
        invariant
            it.seq() == path@,
            command@ == before + spec_exec_path(path@.take(it.index())),
    {
        proof {
            assert(path@.take(it.index() + 1).drop_last() =~= path@.take(it.index()));
        }
        push_exec_char(command, c);
        assert(command@ =~= before + (spec_exec_path(path@.take(it.index())) + spec_exec_char(c)));
    }
    assert(path@.take(path@.len() as int) =~= path@);
}

fn push_exec_char(command: &mut String, c: char)
    ensures
        final(command)@ == old(command)@ + spec_exec_char(c),
{
    proof {
        reveal_strlit(r"\\\\");
        reveal_strlit(r"\\");
        reveal_strlit("%%");
    }
    match c {
        '\\' => command.push_str(r"\\\\"),
        '"' | '`' | '$' => {
            command.push_str(r"\\");
            command.push(c);
        },
        '%' => command.push_str("%%"),
        _ => command.push(c),
    }
}

/// Says whether a text is a command that a Kyubi wrote for Windows, wherever that Kyubi
/// is. [`crate::link_registration::whose`] asks it of what `Classes\Kyubi.Link` had.
///
/// - KL-22: it is one exactly when it is a `"`, an absolute path that can be quoted
///   there, and then `" --open-link "%1"`. In doubt it is none.
/// - KL-20: the function has no precondition and never panics.
pub fn is_link_command(text: &str) -> (is: bool)
    ensures
        is == spec_is_command(text@),
        // KL-22, a second time: by the characters, and by how Windows reads it.
        is <==> {
            let end = text@.len() - 18;
            &&& end >= 4 && spec_letter(text@[1]) && text@[2] == ':' && text@[3] == '\\' || end >= 3
                && text@[1] == '\\' && text@[2] == '\\'
            &&& text@[0] == '"'
            &&& text@.skip(end) == "\" --open-link \"%1\""@
            &&& forall|k: int|
                1 <= k < end ==> !spec_control(#[trigger] text@[k]) && text@[k] != '"' && text@[k]
                    != '%'
        },
        is ==> exists|path: Seq<char>|
            path.len() > 0 && spec_reads(LinkSystem::Windows, text@) == Some(
                #[trigger] spec_meant(path),
            ),
{
    proof {
        lemma_is_command(text@);
    }
    let text = characters(text);
    let tail = characters("\" --open-link \"%1\"");
    assert(tail@.len() == 18) by {
        reveal_strlit("\" --open-link \"%1\"");
    }
    if text.len() < 20 || text[0] != '"' {
        return false;
    }
    let end = text.len() - 18;
    let path = slice_subrange(&text, 1, end);
    proof {
        assert(text@.subrange(end as int, end + tail@.len()) =~= text@.skip(end as int));
        assert(tail@.len() == 18);
    }
    let is = stands_at(&text, end, &tail) && absolute(LinkSystem::Windows, path) && none_refused(
        LinkSystem::Windows,
        path,
    );
    proof {
        if is {
            assert forall|k: int| 1 <= k < end implies !spec_control(#[trigger] text@[k])
                && text@[k] != '"' && text@[k] != '%' by {
                assert(!spec_refused(LinkSystem::Windows, path@[k - 1]));
            }
        }
        if spec_command_by_characters(text@) {
            assert forall|k: int| 0 <= k < path@.len() implies !spec_refused(
                LinkSystem::Windows,
                #[trigger] path@[k],
            ) by {
                assert(path@[k] == text@[k + 1]);
            }
        }
    }
    is
}

// KL-22. What a command of Kyubi's is by its characters, and how Windows reads it.
proof fn lemma_is_command(text: Seq<char>)
    ensures
        spec_is_command(text) <==> spec_command_by_characters(text),
        spec_is_command(text) ==> exists|path: Seq<char>|
            path.len() > 0 && spec_reads(LinkSystem::Windows, text) == Some(
                #[trigger] spec_meant(path),
            ),
{
    let tail = "\" --open-link \"%1\""@;
    let end = text.len() - 18;
    reveal_strlit("\"");
    reveal_strlit("\" --open-link \"%1\"");
    if spec_is_command(text) {
        let path = choose|path: Seq<char>| #[trigger]
            spec_quotable(LinkSystem::Windows, path) && text == spec_command(
                LinkSystem::Windows,
                path,
            );
        lemma_windows_reads_back(path);
        assert(spec_reads(LinkSystem::Windows, text) == Some(spec_meant(path)));
        assert(text.skip(end) =~= tail);
        assert forall|k: int| 1 <= k < end implies !spec_control(#[trigger] text[k]) && text[k]
            != '"' && text[k] != '%' by {
            assert(text[k] == path[k - 1]);
        }
    }
    if spec_command_by_characters(text) {
        let path = text.subrange(1, end);
        assert forall|k: int| 0 <= k < path.len() implies !spec_refused(
            LinkSystem::Windows,
            #[trigger] path[k],
        ) by {
            assert(path[k] == text[k + 1]);
        }
        assert forall|k: int| end <= k < text.len() implies #[trigger] text[k] == tail[k - end] by {
            assert(text.skip(end)[k - end] == text[k]);
        }
        assert(text =~= spec_command(LinkSystem::Windows, path));
        assert(spec_quotable(LinkSystem::Windows, path));
    }
}

// KL-22. The second of the clauses of `is_link_command`.
spec fn spec_command_by_characters(text: Seq<char>) -> bool {
    let end = text.len() - 18;
    &&& end >= 4 && spec_letter(text[1]) && text[2] == ':' && text[3] == '\\' || end >= 3 && text[1]
        == '\\' && text[2] == '\\'
    &&& text[0] == '"'
    &&& text.skip(end) == "\" --open-link \"%1\""@
    &&& forall|k: int|
        1 <= k < end ==> !spec_control(#[trigger] text[k]) && text[k] != '"' && text[k] != '%'
}

/// Writes the whole text of `kyubi-links.desktop` for the program at `path`. Nothing
/// where its command cannot be written.
///
/// - KL-23: there is one exactly where [`link_command`] gives a command for Linux. It
///   is a fixed text with that command as its `Exec`: the program is called `Kyubi`, no
///   menu shows it (`NoDisplay`), and it names no kind of link or file (`MimeType`), so
///   the file alone gives Kyubi nothing to open.
/// - KL-20: the function has no precondition and never panics.
pub fn link_desktop_file(path: &str) -> (file: Option<String>)
    ensures
        file is Some <==> spec_quotable(LinkSystem::Linux, path@),
        file matches Some(text) ==> text@ == spec_desktop_file(
            spec_command(LinkSystem::Linux, path@),
        ),
        // KL-23, a second time: the lines, of which no path can add one.
        file matches Some(text) ==> {
            let lines = spec_cut(text@, '\n');
            &&& lines.len() == 6
            &&& lines[0] == "[Desktop Entry]"@
            &&& lines[1] == "Type=Application"@
            &&& lines[2] == "Name=Kyubi"@
            &&& lines[3] == "NoDisplay=true"@
            &&& lines[4].take(5) == "Exec="@
            &&& spec_reads(LinkSystem::Linux, lines[4].skip(5)) == Some(spec_meant(path@))
            &&& lines[5] == Seq::<char>::empty()
        },
{
    let command = link_command(LinkSystem::Linux, path)?;
    let mut file = String::new();
    file.push_str("[Desktop Entry]\nType=Application\nName=Kyubi\nNoDisplay=true\nExec=");
    file.push_str(&command);
    file.push('\n');
    proof {
        reveal_strlit("\n");
        assert(file@ =~= spec_desktop_file(command@));
        lemma_desktop_lines(path@);
    }
    Some(file)
}

// KL-23. The six lines of the desktop file.
proof fn lemma_desktop_lines(path: Seq<char>)
    requires
        spec_quotable(LinkSystem::Linux, path),
    ensures
        ({
            let command = spec_command(LinkSystem::Linux, path);
            spec_cut(spec_desktop_file(command), '\n') =~= seq![
                "[Desktop Entry]"@,
                "Type=Application"@,
                "Name=Kyubi"@,
                "NoDisplay=true"@,
                "Exec="@ + command,
                Seq::empty(),
            ] && ("Exec="@ + command).take(5) == "Exec="@ && ("Exec="@ + command).skip(5) == command
        }),
{
    let command = spec_command(LinkSystem::Linux, path);
    let exec = "Exec="@ + command;
    let nothing = Seq::<char>::empty();
    reveal_strlit("[Desktop Entry]\nType=Application\nName=Kyubi\nNoDisplay=true\nExec=");
    reveal_strlit("[Desktop Entry]");
    reveal_strlit("Type=Application");
    reveal_strlit("Name=Kyubi");
    reveal_strlit("NoDisplay=true");
    reveal_strlit("Exec=");
    reveal_strlit("\n");
    reveal_strlit("\"");
    reveal_strlit("\" --open-link %u");
    lemma_exec_path_is_visible(path);
    assert(!exec.contains('\n')) by {
        assert forall|k: int| 0 <= k < exec.len() implies #[trigger] exec[k] != '\n' by {
            if 6 <= k < 6 + spec_exec_path(path).len() {
                assert(exec[k] == spec_exec_path(path)[k - 6]);
            }
        }
    }
    let last = exec.push('\n') + nothing;
    let fourth = "NoDisplay=true"@.push('\n') + last;
    let third = "Name=Kyubi"@.push('\n') + fourth;
    let second = "Type=Application"@.push('\n') + third;
    let first = "[Desktop Entry]"@.push('\n') + second;
    assert(spec_desktop_file(command) =~= first);
    lemma_cut_whole("[Desktop Entry]"@, '\n');
    lemma_cut_whole("Type=Application"@, '\n');
    lemma_cut_whole("Name=Kyubi"@, '\n');
    lemma_cut_whole("NoDisplay=true"@, '\n');
    lemma_cut_whole(exec, '\n');
    lemma_cut_joined("[Desktop Entry]"@, second, '\n');
    lemma_cut_joined("Type=Application"@, third, '\n');
    lemma_cut_joined("Name=Kyubi"@, fourth, '\n');
    lemma_cut_joined("NoDisplay=true"@, last, '\n');
    lemma_cut_joined(exec, nothing, '\n');
    assert(exec.take(5) =~= "Exec="@);
    assert(exec.skip(5) =~= command);
}

// What stands in the quotes of an `Exec` key holds no line's end.
proof fn lemma_exec_path_is_visible(path: Seq<char>)
    requires
        forall|k: int| 0 <= k < path.len() ==> ' ' <= #[trigger] path[k],
    ensures
        forall|k: int|
            0 <= k < spec_exec_path(path).len() ==> ' ' <= #[trigger] spec_exec_path(path)[k],
    decreases path.len(),
{
    if path.len() > 0 {
        let short = path.drop_last();
        assert forall|k: int| 0 <= k < short.len() implies ' ' <= #[trigger] short[k] by {
            assert(short[k] == path[k]);
        }
        lemma_exec_path_is_visible(short);
        assert(' ' <= path[path.len() - 1]);
        let last = spec_exec_char(path.last());
        assert forall|k: int| 0 <= k < last.len() implies ' ' <= #[trigger] last[k] by {
            assert(k == 0 || k == 1 || k == 2 || k == 3);
        }
        let whole = spec_exec_path(path);
        let before = spec_exec_path(short);
        assert forall|k: int| 0 <= k < whole.len() implies ' ' <= #[trigger] whole[k] by {
            if k < before.len() {
                assert(whole[k] == before[k]);
            } else {
                assert(whole[k] == last[k - before.len()]);
            }
        }
    }
}

// How Windows reads the command back (KL-23): the lemma on what stands in the link's
// place, with `%1` there.
proof fn lemma_windows_reads_back(path: Seq<char>)
    requires
        spec_quotable(LinkSystem::Windows, path),
    ensures
        spec_reads(LinkSystem::Windows, spec_command(LinkSystem::Windows, path)) == Some(
            spec_meant(path),
        ),
{
    let command = spec_command(LinkSystem::Windows, path);
    reveal_strlit("%1");
    reveal_strlit("--open-link");
    lemma_kl23_what_stands_in_the_links_place(path, "%1"@);
    let words = spec_words(LinkSystem::Windows, command)->0;
    assert(words[0].text == path && words[1].text == OPEN_LINK@ && words[2].text == "%1"@);
    assert("%1"@[0] == '%');
    lemma_what_was_meant(LinkSystem::Windows, command, words, path);
}

// Three words that stand for the path, the flag and the link are what was meant.
proof fn lemma_what_was_meant(
    system: LinkSystem,
    line: Seq<char>,
    words: Seq<Word>,
    path: Seq<char>,
)
    requires
        words.len() == 3,
        spec_argument(system, words[0]) == Some(ArgModel::Text { text: path }),
        spec_argument(system, words[1]) == Some(ArgModel::Text { text: OPEN_LINK@ }),
        spec_argument(system, words[2]) == Some(ArgModel::Link),
    ensures
        Seq::new(words.len(), |k: int| spec_argument(system, words[k])->0) == spec_meant(path),
        !exists|k: int| 0 <= k < words.len() && spec_argument(system, #[trigger] words[k]) is None,
{
    assert(Seq::new(words.len(), |k: int| spec_argument(system, words[k])->0) =~= spec_meant(path));
}

// A character of a path as the reader of a command line gets it, once the escapes of
// the desktop file are undone.
spec fn spec_quoted_char(c: char) -> Seq<char> {
    if c == '\\' || c == '"' || c == '`' || c == '$' {
        seq!['\\', c]
    } else {
        spec_doubled_char(c)
    }
}

// The same once the quotes are undone, with its placeholders still doubled.
spec fn spec_doubled_char(c: char) -> Seq<char> {
    if c == '%' {
        seq!['%', '%']
    } else {
        seq![c]
    }
}

spec fn spec_quoted_path(path: Seq<char>) -> Seq<char>
    decreases path.len(),
{
    if path.len() == 0 {
        Seq::empty()
    } else {
        spec_quoted_path(path.drop_last()) + spec_quoted_char(path.last())
    }
}

spec fn spec_doubled_path(path: Seq<char>) -> Seq<char>
    decreases path.len(),
{
    if path.len() == 0 {
        Seq::empty()
    } else {
        spec_doubled_path(path.drop_last()) + spec_doubled_char(path.last())
    }
}

// How a desktop file's command reads back (KL-23): the escapes are undone, the line is
// taken apart, and `%%` is read as `%`.
proof fn lemma_linux_reads_back(path: Seq<char>)
    requires
        spec_quotable(LinkSystem::Linux, path),
    ensures
        spec_reads(LinkSystem::Linux, spec_command(LinkSystem::Linux, path)) == Some(
            spec_meant(path),
        ),
{
    let system = LinkSystem::Linux;
    let nothing = Seq::<char>::empty();
    let flag = "--open-link"@;
    let tail = "\" --open-link %u"@;
    reveal_strlit("\"");
    reveal_strlit("--open-link");
    reveal_strlit("%u");
    reveal_strlit("\" --open-link %u");

    // The escapes.
    let quoted = spec_quoted_path(path);
    assert(tail + nothing =~= tail);
    unescaped_as_it_is(tail, nothing);
    unescaped_path(path, tail);
    unescaped_as_it_is("\""@, spec_exec_path(path) + tail);
    let line = "\""@ + (quoted + tail);
    assert(spec_command(system, path) =~= "\""@ + (spec_exec_path(path) + tail));
    assert(spec_unescaped(spec_command(system, path)) == Some(line));

    // The words.
    let l0 = nothing.push('"');
    reads_on(system, nothing, '"');
    reads_path(l0, path);
    let l1 = l0 + quoted;
    let l2 = l1.push('"');
    let l3 = l2.push(' ');
    reads_on(system, l1, '"');
    reads_on(system, l2, ' ');
    plain_characters(system);
    reads_word(system, l3, flag);
    let l4 = l3 + flag;
    let l5 = l4.push(' ');
    reads_on(system, l4, ' ');
    reads_word(system, l5, "%u"@);
    assert(line =~= l5 + "%u"@);
    let words = spec_words(system, line)->0;
    let doubled = spec_doubled_path(path);
    assert(words =~= seq![
        Word { text: doubled, quoted: true },
        Word { text: flag, quoted: false },
        Word { text: "%u"@, quoted: false },
    ]);

    // The arguments.
    percents_of_path(path, nothing);
    assert(doubled + nothing =~= doubled);
    assert(path + nothing =~= path);
    percents_as_they_are(flag, nothing);
    assert(flag + nothing =~= flag);
    assert(flag[0] != "%u"@[0]);
    lemma_what_was_meant(system, line, words, path);
    doubled_without(path, '=');
}

// Undoing the escapes leaves what holds no backslash as it is.
proof fn unescaped_as_it_is(text: Seq<char>, rest: Seq<char>)
    requires
        !text.contains('\\'),
    ensures
        spec_unescaped(text + rest) == match spec_unescaped(rest) {
            Some(rest) => Some(text + rest),
            None => None,
        },
    decreases text.len(),
{
    if text.len() == 0 {
        assert(text + rest =~= rest);
        if let Some(rest) = spec_unescaped(rest) {
            assert(text + rest =~= rest);
        }
    } else {
        let short = text.skip(1);
        assert forall|k: int| 0 <= k < short.len() implies #[trigger] short[k] != '\\' by {
            assert(short[k] == text[k + 1]);
        }
        unescaped_as_it_is(short, rest);
        assert((text + rest).skip(1) =~= short + rest);
        assert(text[0] != '\\');
        if let Some(rest) = spec_unescaped(rest) {
            assert(seq![text[0]] + (short + rest) =~= text + rest);
        }
    }
}

// Two backslashes stand for one.
proof fn unescaped_backslash(rest: Seq<char>)
    ensures
        spec_unescaped(seq!['\\', '\\'] + rest) == match spec_unescaped(rest) {
            Some(rest) => Some(seq!['\\'] + rest),
            None => None,
        },
{
    let text = seq!['\\', '\\'] + rest;
    assert(text[0] == '\\' && text[1] == '\\');
    assert(text.skip(2) =~= rest);
}

// Undoing the escapes of one of the path's characters leaves it as it stands in its quotes.
proof fn unescaped_char(c: char, rest: Seq<char>)
    ensures
        spec_unescaped(spec_exec_char(c) + rest) == match spec_unescaped(rest) {
            Some(rest) => Some(spec_quoted_char(c) + rest),
            None => None,
        },
{
    let next = spec_exec_char(c) + rest;
    let pair = seq!['\\', '\\'];
    if c == '\\' {
        assert(next =~= pair + (pair + rest));
        unescaped_backslash(rest);
        unescaped_backslash(pair + rest);
        if let Some(rest) = spec_unescaped(rest) {
            assert(seq!['\\'] + (seq!['\\'] + rest) =~= spec_quoted_char(c) + rest);
        }
    } else if c == '"' || c == '`' || c == '$' {
        assert(next =~= pair + (seq![c] + rest));
        unescaped_as_it_is(seq![c], rest);
        unescaped_backslash(seq![c] + rest);
        if let Some(rest) = spec_unescaped(rest) {
            assert(seq!['\\'] + (seq![c] + rest) =~= spec_quoted_char(c) + rest);
        }
    } else {
        assert(!spec_exec_char(c).contains('\\'));
        unescaped_as_it_is(spec_exec_char(c), rest);
    }
}

// Undoing the escapes of a path leaves it as it stands in its quotes.
proof fn unescaped_path(path: Seq<char>, rest: Seq<char>)
    ensures
        spec_unescaped(spec_exec_path(path) + rest) == match spec_unescaped(rest) {
            Some(rest) => Some(spec_quoted_path(path) + rest),
            None => None,
        },
    decreases path.len(),
{
    if path.len() == 0 {
        assert(spec_exec_path(path) + rest =~= rest);
        if let Some(rest) = spec_unescaped(rest) {
            assert(spec_quoted_path(path) + rest =~= rest);
        }
    } else {
        let short = path.drop_last();
        let c = path.last();
        let next = spec_exec_char(c) + rest;
        assert(spec_exec_path(path) + rest =~= spec_exec_path(short) + next);
        unescaped_path(short, next);
        unescaped_char(c, rest);
        if let Some(rest) = spec_unescaped(rest) {
            assert(spec_quoted_path(short) + (spec_quoted_char(c) + rest) =~= spec_quoted_path(path)
                + rest);
        }
    }
}

// The reader goes over a line one character at a time.
proof fn reads_on(system: LinkSystem, line: Seq<char>, c: char)
    ensures
        spec_reader(system, line.push(c)) == spec_read_on(system, spec_reader(system, line), c),
{
    assert(line.push(c).drop_last() =~= line);
}

// What the reader makes of a path in its quotes.
proof fn reads_path(line: Seq<char>, path: Seq<char>)
    requires
        spec_reader(LinkSystem::Linux, line) == (Reader {
            words: Seq::empty(),
            text: Seq::empty(),
            at: Reading::Quoted,
        }),
        forall|k: int| 0 <= k < path.len() ==> !spec_control(#[trigger] path[k]),
    ensures
        spec_reader(LinkSystem::Linux, line + spec_quoted_path(path)) == (Reader {
            words: Seq::empty(),
            text: spec_doubled_path(path),
            at: Reading::Quoted,
        }),
    decreases path.len(),
{
    if path.len() == 0 {
        assert(line + spec_quoted_path(path) =~= line);
    } else {
        let short = path.drop_last();
        let c = path.last();
        assert forall|k: int| 0 <= k < short.len() implies !spec_control(#[trigger] short[k]) by {
            assert(short[k] == path[k]);
        }
        reads_path(line, short);
        let before = line + spec_quoted_path(short);
        let first = spec_quoted_char(c)[0];
        reads_on(LinkSystem::Linux, before, first);
        assert(!spec_control(path[path.len() - 1]));
        if spec_quoted_char(c).len() == 2 {
            reads_on(LinkSystem::Linux, before.push(first), c);
            assert(line + spec_quoted_path(path) =~= before.push(first).push(c));
        } else {
            assert(line + spec_quoted_path(path) =~= before.push(c));
        }
        let text = spec_doubled_path(short);
        assert(text.push(c) =~= text + seq![c]);
        assert(text.push('%').push('%') =~= text + seq!['%', '%']);
    }
}

// Whether a character goes to an argument without quotes.
spec fn spec_plain(system: LinkSystem, c: char) -> bool {
    !spec_control(c) && c != ' ' && !spec_reserved(system, c)
}

// What the reader makes of an argument without quotes.
proof fn reads_word(system: LinkSystem, line: Seq<char>, word: Seq<char>)
    requires
        spec_reader(system, line).at is Between,
        word.len() > 0,
        forall|k: int| 0 <= k < word.len() ==> spec_plain(system, #[trigger] word[k]),
    ensures
        spec_reader(system, line + word) == (Reader {
            words: spec_reader(system, line).words,
            text: word,
            at: Reading::Plain,
        }),
    decreases word.len(),
{
    let short = word.drop_last();
    let c = word.last();
    assert(line + word =~= (line + short).push(c));
    assert(spec_plain(system, word[word.len() - 1]));
    reveal_strlit("\"'\\><~|&;$*?#()`");
    assert(c != '"') by {
        assert("\"'\\><~|&;$*?#()`"@[0] == '"');
    }
    reads_on(system, line + short, c);
    if short.len() == 0 {
        assert(line + short =~= line);
        assert(word =~= seq![c]);
    } else {
        assert forall|k: int| 0 <= k < short.len() implies spec_plain(
            system,
            #[trigger] short[k],
        ) by {
            assert(short[k] == word[k]);
        }
        reads_word(system, line, short);
        assert(short.push(c) =~= word);
    }
}

// Characters that go to an argument without quotes on both systems, for the texts here.
proof fn plain_characters(system: LinkSystem)
    ensures
        forall|c: char|
            'a' <= c <= 'z' || '-' <= c <= ':' || c == '%' ==> #[trigger] spec_plain(system, c),
{
    let reserved = "\"'\\><~|&;$*?#()`"@;
    reveal_strlit("\"'\\><~|&;$*?#()`");
    assert forall|c: char|
        'a' <= c <= 'z' || '-' <= c <= ':' || c == '%' implies #[trigger] spec_plain(system, c) by {
        assert forall|k: int| 0 <= k < reserved.len() implies #[trigger] reserved[k] != c by {
            assert(k == 0 || k == 1 || k == 2 || k == 3 || k == 4 || k == 5 || k == 6 || k == 7 || k
                == 8 || k == 9 || k == 10 || k == 11 || k == 12 || k == 13 || k == 14 || k == 15);
        }
    }
}

// Reading `%%` as `%` leaves what holds no `%` as it is.
proof fn percents_as_they_are(text: Seq<char>, rest: Seq<char>)
    requires
        !text.contains('%'),
    ensures
        spec_percents(text + rest) == match spec_percents(rest) {
            Some(rest) => Some(text + rest),
            None => None,
        },
    decreases text.len(),
{
    if text.len() == 0 {
        assert(text + rest =~= rest);
        if let Some(rest) = spec_percents(rest) {
            assert(text + rest =~= rest);
        }
    } else {
        let short = text.skip(1);
        assert forall|k: int| 0 <= k < short.len() implies #[trigger] short[k] != '%' by {
            assert(short[k] == text[k + 1]);
        }
        percents_as_they_are(short, rest);
        assert((text + rest).skip(1) =~= short + rest);
        assert(text[0] != '%');
        if let Some(rest) = spec_percents(rest) {
            assert(seq![text[0]] + (short + rest) =~= text + rest);
        }
    }
}

// One character of a path, doubled where it is a `%`, reads as itself.
proof fn percents_of_char(c: char, rest: Seq<char>)
    ensures
        spec_percents(spec_doubled_char(c) + rest) == match spec_percents(rest) {
            Some(rest) => Some(seq![c] + rest),
            None => None,
        },
{
    let next = spec_doubled_char(c) + rest;
    assert(next[0] == c);
    assert(next.skip(spec_doubled_char(c).len() as int) =~= rest);
}

// A path with each `%` doubled reads as the path.
proof fn percents_of_path(path: Seq<char>, rest: Seq<char>)
    ensures
        spec_percents(spec_doubled_path(path) + rest) == match spec_percents(rest) {
            Some(rest) => Some(path + rest),
            None => None,
        },
    decreases path.len(),
{
    hide(spec_doubled_char);
    hide(spec_percents);
    if path.len() == 0 {
        assert(spec_doubled_path(path) + rest =~= rest);
        if let Some(rest) = spec_percents(rest) {
            assert(path + rest =~= rest);
        }
    } else {
        let short = path.drop_last();
        let c = path.last();
        let next = spec_doubled_char(c) + rest;
        assert(spec_doubled_path(path) + rest =~= spec_doubled_path(short) + next);
        percents_of_path(short, next);
        percents_of_char(c, rest);
        if let Some(rest) = spec_percents(rest) {
            assert(short + (seq![c] + rest) =~= path + rest);
        }
    }
}

// Doubling brings no character into a path.
proof fn doubled_without(path: Seq<char>, c: char)
    requires
        !path.contains(c),
    ensures
        !spec_doubled_path(path).contains(c),
    decreases path.len(),
{
    if path.len() > 0 {
        let short = path.drop_last();
        assert forall|k: int| 0 <= k < short.len() implies #[trigger] short[k] != c by {
            assert(short[k] == path[k]);
        }
        doubled_without(short, c);
        assert(path[path.len() - 1] != c);
        let doubled = spec_doubled_path(path);
        assert forall|k: int| 0 <= k < doubled.len() implies #[trigger] doubled[k] != c by {
            let before = spec_doubled_path(short);
            if k < before.len() {
                assert(before[k] != c);
            }
        }
    }
}

/// KL-23. Whatever text Windows puts in the place of the link, the program's first two
/// arguments are its path and `--open-link`. A text with a `"` ends its quotes and can
/// come as several arguments, but as none before the flag, so KL-14 opens one link of
/// it or refuses the start. A text that holds neither `"` nor `\` nor a control
/// character is one argument, and the last.
///
/// The line is read from the left, and what follows takes back none of the arguments
/// that were read to their ends. So the first is said of those that are read so far,
/// also where this reader stops at a text that it says nothing of.
pub proof fn lemma_kl23_what_stands_in_the_links_place(path: Seq<char>, link: Seq<char>)
    requires
        spec_quotable(LinkSystem::Windows, path),
    ensures
        spec_launched(path, "%1"@) == spec_command(LinkSystem::Windows, path),
        ({
            let words = spec_reader(LinkSystem::Windows, spec_launched(path, link)).words;
            &&& words.len() >= 2
            &&& words[0].text == path
            &&& words[1].text == OPEN_LINK@
        }),
        (forall|k: int|
            0 <= k < link.len() ==> !spec_control(#[trigger] link[k]) && link[k] != '"' && link[k]
                != '\\') ==> spec_words(LinkSystem::Windows, spec_launched(path, link)) == Some(
            seq![
                Word { text: path, quoted: true },
                Word { text: OPEN_LINK@, quoted: false },
                Word { text: link, quoted: true },
            ],
        ),
{
    let quote = "\""@;
    let flag = "\" --open-link \""@;
    let none = Seq::<char>::empty();
    reveal_strlit("\"");
    reveal_strlit("\" --open-link \"");
    reveal_strlit("--open-link");
    reveal_strlit("%1");
    reveal_strlit("\" --open-link \"%1\"");
    assert(spec_launched(path, "%1"@) =~= spec_command(LinkSystem::Windows, path));

    // Up to the end of the path, inside its quotes.
    assert(quote =~= none.push('"'));
    reader_reads_on(none, '"');
    reader_in_quotes(quote, path);
    // The end of the quotes, the flag, and the quotes that open the link's place.
    let l0 = quote + path;
    let l1 = l0.push('"');
    let l2 = l1.push(' ');
    let l3 = l2.push('-');
    let l4 = l3.push('-');
    let l5 = l4.push('o');
    let l6 = l5.push('p');
    let l7 = l6.push('e');
    let l8 = l7.push('n');
    let l9 = l8.push('-');
    let l10 = l9.push('l');
    let l11 = l10.push('i');
    let l12 = l11.push('n');
    let l13 = l12.push('k');
    let l14 = l13.push(' ');
    let l15 = l14.push('"');
    reader_reads_on(l0, '"');
    reader_reads_on(l1, ' ');
    reader_reads_on(l2, '-');
    reader_reads_on(l3, '-');
    reader_reads_on(l4, 'o');
    reader_reads_on(l5, 'p');
    reader_reads_on(l6, 'e');
    reader_reads_on(l7, 'n');
    reader_reads_on(l8, '-');
    reader_reads_on(l9, 'l');
    reader_reads_on(l10, 'i');
    reader_reads_on(l11, 'n');
    reader_reads_on(l12, 'k');
    reader_reads_on(l13, ' ');
    reader_reads_on(l14, '"');
    assert(l15 =~= quote + path + flag);
    let before = spec_reader(LinkSystem::Windows, l15);
    assert(none + path =~= path);
    assert(before.words[1].text =~= OPEN_LINK@);
    assert(before.words =~= seq![
        Word { text: path, quoted: true },
        Word { text: OPEN_LINK@, quoted: false },
    ]);
    // Whatever follows takes none of the two back.
    assert(spec_launched(path, link) =~= l15 + (link + quote));
    reader_takes_nothing_back(l15, link + quote);
    if forall|k: int|
        0 <= k < link.len() ==> !spec_control(#[trigger] link[k]) && link[k] != '"' && link[k]
            != '\\' {
        reader_in_quotes(l15, link);
        assert(spec_launched(path, link) =~= (l15 + link).push('"'));
        reader_reads_on(l15 + link, '"');
        assert(none + link =~= link);
        assert(spec_reader(LinkSystem::Windows, spec_launched(path, link)).words =~= seq![
            Word { text: path, quoted: true },
            Word { text: OPEN_LINK@, quoted: false },
            Word { text: link, quoted: true },
        ]);
    }
}

/// The reader goes over a line one character at a time.
proof fn reader_reads_on(line: Seq<char>, c: char)
    ensures
        spec_reader(LinkSystem::Windows, line.push(c)) == spec_read_on(
            LinkSystem::Windows,
            spec_reader(LinkSystem::Windows, line),
            c,
        ),
{
    assert(line.push(c).drop_last() =~= line);
}

/// In quotes, characters that do not end them go to the argument.
proof fn reader_in_quotes(line: Seq<char>, text: Seq<char>)
    requires
        spec_reader(LinkSystem::Windows, line).at is Quoted,
        forall|k: int|
            0 <= k < text.len() ==> !spec_control(#[trigger] text[k]) && text[k] != '"' && (text[k]
                != '\\' || spec_reader(LinkSystem::Windows, line).words.len() == 0),
    ensures
        ({
            let before = spec_reader(LinkSystem::Windows, line);
            spec_reader(LinkSystem::Windows, line + text) == Reader {
                text: before.text + text,
                ..before
            }
        }),
    decreases text.len(),
{
    let before = spec_reader(LinkSystem::Windows, line);
    if text.len() == 0 {
        assert(line + text =~= line);
        assert(before.text + text =~= before.text);
    } else {
        let short = text.drop_last();
        reader_in_quotes(line, short);
        assert(line + text =~= (line + short).push(text.last()));
        reader_reads_on(line + short, text.last());
        assert((before.text + short).push(text.last()) =~= before.text + text);
    }
}

/// What follows in a line takes back none of the arguments that were read.
proof fn reader_takes_nothing_back(line: Seq<char>, more: Seq<char>)
    ensures
        ({
            let before = spec_reader(LinkSystem::Windows, line).words;
            let after = spec_reader(LinkSystem::Windows, line + more).words;
            before.len() <= after.len() && forall|k: int|
                0 <= k < before.len() ==> #[trigger] after[k] == before[k]
        }),
    decreases more.len(),
{
    if more.len() == 0 {
        assert(line + more =~= line);
    } else {
        reader_takes_nothing_back(line, more.drop_last());
        assert(line + more =~= (line + more.drop_last()).push(more.last()));
        reader_reads_on(line + more.drop_last(), more.last());
    }
}

/// KL-23, in values: how four paths are written, among them one with all that a desktop
/// file writes in another way, and what cannot be written, such as a path that is not
/// absolute on the system.
pub proof fn lemma_kl23_commands_in_values()
    ensures
        spec_command(LinkSystem::Windows, r"C:\Users\A B\Kyubi\kyubi.exe"@)
            == r#""C:\Users\A B\Kyubi\kyubi.exe" --open-link "%1""#@,
        spec_command(LinkSystem::Linux, "/home/a b/kyubi"@)
            == r#""/home/a b/kyubi" --open-link %u"#@,
        spec_command(LinkSystem::Linux, "/50%/Kyubi.AppImage"@)
            == r#""/50%%/Kyubi.AppImage" --open-link %u"#@,
        spec_command(LinkSystem::Linux, r#"/$a`b"c\d"#@)
            == r#""/\\$a\\`b\\"c\\\\d" --open-link %u"#@,
        !spec_quotable(LinkSystem::Windows, r"C:\100%\kyubi.exe"@),
        !spec_quotable(LinkSystem::Windows, r#"C:\a" b\kyubi.exe"#@),
        spec_quotable(LinkSystem::Windows, r"C:\a=b\kyubi.exe"@),
        !spec_quotable(LinkSystem::Linux, "/a=b/kyubi"@),
        !spec_quotable(LinkSystem::Linux, "/a\nb/kyubi"@),
        !spec_quotable(LinkSystem::Windows, ""@),
        !spec_quotable(LinkSystem::Linux, ""@),
        spec_quotable(LinkSystem::Windows, r"\\nas\kyubi.exe"@),
        !spec_quotable(LinkSystem::Windows, "kyubi.exe"@),
        !spec_quotable(LinkSystem::Windows, "C:kyubi.exe"@),
        !spec_quotable(LinkSystem::Windows, r"\kyubi.exe"@),
        !spec_quotable(LinkSystem::Windows, r"1:\kyubi.exe"@),
        !spec_quotable(LinkSystem::Windows, "/home/kyubi"@),
        !spec_quotable(LinkSystem::Linux, "kyubi"@),
        !spec_quotable(LinkSystem::Linux, "./kyubi"@),
        !spec_quotable(LinkSystem::Linux, r"C:\kyubi.exe"@),
        spec_desktop_file(spec_command(LinkSystem::Linux, "/home/a b/kyubi"@))
            == "[Desktop Entry]\nType=Application\nName=Kyubi\nNoDisplay=true\nExec=\"/home/a b/kyubi\" --open-link %u\n"@,
{
    reveal_strlit("\"");
    reveal_strlit("\" --open-link \"%1\"");
    reveal_strlit("\" --open-link %u");
    windows_command_in_values();
    linux_command_in_values();
    linux_percent_in_values();
    linux_escapes_in_values();
    reveal_strlit(r"C:\100%\kyubi.exe");
    assert(r"C:\100%\kyubi.exe"@[6] == '%');
    reveal_strlit(r#"C:\a" b\kyubi.exe"#);
    assert(r#"C:\a" b\kyubi.exe"#@[4] == '"');
    assert(spec_quotable(LinkSystem::Windows, r"C:\a=b\kyubi.exe"@)) by {
        let path = r"C:\a=b\kyubi.exe"@;
        reveal_strlit(r"C:\a=b\kyubi.exe");
        assert forall|k: int| 0 <= k < path.len() implies !spec_refused(
            LinkSystem::Windows,
            #[trigger] path[k],
        ) by {
            assert(k == 0 || k == 1 || k == 2 || k == 3 || k == 4 || k == 5 || k == 6 || k == 7 || k
                == 8 || k == 9 || k == 10 || k == 11 || k == 12 || k == 13 || k == 14 || k == 15);
        }
    }
    reveal_strlit("/a=b/kyubi");
    assert("/a=b/kyubi"@[2] == '=');
    reveal_strlit("/a\nb/kyubi");
    assert("/a\nb/kyubi"@[2] == '\n');
    reveal_strlit("");
    paths_in_values();
    let file =
        "[Desktop Entry]\nType=Application\nName=Kyubi\nNoDisplay=true\nExec=\"/home/a b/kyubi\" --open-link %u\n"@;
    assert(spec_desktop_file(r#""/home/a b/kyubi" --open-link %u"#@) =~= file) by {
        reveal_strlit("[Desktop Entry]\nType=Application\nName=Kyubi\nNoDisplay=true\nExec=");
        reveal_strlit(r#""/home/a b/kyubi" --open-link %u"#);
        reveal_strlit("\n");
        reveal_strlit(
            "[Desktop Entry]\nType=Application\nName=Kyubi\nNoDisplay=true\nExec=\"/home/a b/kyubi\" --open-link %u\n",
        );
    }
}

proof fn paths_in_values()
    ensures
        spec_quotable(LinkSystem::Windows, r"\\nas\kyubi.exe"@),
        !spec_absolute(LinkSystem::Windows, "kyubi.exe"@),
        !spec_absolute(LinkSystem::Windows, "C:kyubi.exe"@),
        !spec_absolute(LinkSystem::Windows, r"\kyubi.exe"@),
        !spec_absolute(LinkSystem::Windows, r"1:\kyubi.exe"@),
        !spec_absolute(LinkSystem::Windows, "/home/kyubi"@),
        !spec_absolute(LinkSystem::Linux, "kyubi"@),
        !spec_absolute(LinkSystem::Linux, "./kyubi"@),
        !spec_absolute(LinkSystem::Linux, r"C:\kyubi.exe"@),
{
    let path = r"\\nas\kyubi.exe"@;
    reveal_strlit(r"\\nas\kyubi.exe");
    reveal_strlit("kyubi.exe");
    reveal_strlit("C:kyubi.exe");
    reveal_strlit(r"\kyubi.exe");
    reveal_strlit(r"1:\kyubi.exe");
    reveal_strlit("/home/kyubi");
    reveal_strlit("kyubi");
    reveal_strlit("./kyubi");
    reveal_strlit(r"C:\kyubi.exe");
    assert forall|k: int| 0 <= k < path.len() implies !spec_refused(
        LinkSystem::Windows,
        #[trigger] path[k],
    ) by {
        assert(k == 0 || k == 1 || k == 2 || k == 3 || k == 4 || k == 5 || k == 6 || k == 7 || k
            == 8 || k == 9 || k == 10 || k == 11 || k == 12 || k == 13 || k == 14);
    }
}

/// KL-22, in values: what counts as a command that a Kyubi wrote for Windows. Not one
/// with another flag, with something behind the link, with the link without quotes, with
/// a path without quotes, an empty one or one that is not absolute, with another program
/// before Kyubi's, or with a placeholder in its path.
pub proof fn lemma_kl22_commands_of_kyubi_in_values()
    ensures
        spec_is_command(r#""C:\Users\A B\Kyubi\kyubi.exe" --open-link "%1""#@),
        spec_is_command(r#""D:\kyubi.exe" --open-link "%1""#@),
        !spec_is_command(r#""C:\other.exe" --url "%1""#@),
        !spec_is_command(r#""C:\kyubi.exe" --open-link "%1" --automation"#@),
        !spec_is_command(r#""C:\kyubi.exe" --open-link %1"#@),
        !spec_is_command(r#"C:\kyubi.exe --open-link "%1""#@),
        !spec_is_command(r#""" --open-link "%1""#@),
        !spec_is_command(r#""C:\a.exe" "C:\kyubi.exe" --open-link "%1""#@),
        !spec_is_command(r#""%TEMP%\kyubi.exe" --open-link "%1""#@),
        !spec_is_command(r#""kyubi.exe" --open-link "%1""#@),
        !spec_is_command(""@),
{
    let tail = "\" --open-link \"%1\""@;
    reveal_strlit("\"");
    reveal_strlit("\" --open-link \"%1\"");
    assert(spec_is_command(r#""C:\Users\A B\Kyubi\kyubi.exe" --open-link "%1""#@)) by {
        reveal_strlit(r"C:\Users\A B\Kyubi\kyubi.exe");
        lemma_a_command(r"C:\Users\A B\Kyubi\kyubi.exe"@);
        lemma_kl23_commands_in_values();
    }
    assert(spec_is_command(r#""D:\kyubi.exe" --open-link "%1""#@)) by {
        reveal_strlit(r"D:\kyubi.exe");
        reveal_strlit(r#""D:\kyubi.exe" --open-link "%1""#);
        lemma_a_command(r"D:\kyubi.exe"@);
        assert(spec_command(LinkSystem::Windows, r"D:\kyubi.exe"@)
            =~= r#""D:\kyubi.exe" --open-link "%1""#@);
    }
    // Each of the others differs from a command at one place.
    let other = r#""C:\other.exe" --url "%1""#@;
    reveal_strlit(r#""C:\other.exe" --url "%1""#);
    lemma_no_command(other, 7);
    let more = r#""C:\kyubi.exe" --open-link "%1" --automation"#@;
    reveal_strlit(r#""C:\kyubi.exe" --open-link "%1" --automation"#);
    lemma_no_command(more, 13);
    let unquoted = r#""C:\kyubi.exe" --open-link %1"#@;
    reveal_strlit(r#""C:\kyubi.exe" --open-link %1"#);
    lemma_no_command(unquoted, 11);
    let bare = r#"C:\kyubi.exe --open-link "%1""#@;
    reveal_strlit(r#"C:\kyubi.exe --open-link "%1""#);
    lemma_no_command(bare, 0);
    let empty = r#""" --open-link "%1""#@;
    reveal_strlit(r#""" --open-link "%1""#);
    lemma_is_command(empty);
    let two = r#""C:\a.exe" "C:\kyubi.exe" --open-link "%1""#@;
    reveal_strlit(r#""C:\a.exe" "C:\kyubi.exe" --open-link "%1""#);
    lemma_no_command(two, 9);
    let holder = r#""%TEMP%\kyubi.exe" --open-link "%1""#@;
    reveal_strlit(r#""%TEMP%\kyubi.exe" --open-link "%1""#);
    lemma_no_command(holder, 1);
    let found = r#""kyubi.exe" --open-link "%1""#@;
    reveal_strlit(r#""kyubi.exe" --open-link "%1""#);
    lemma_is_command(found);
    reveal_strlit("");
    lemma_is_command(""@);
}

proof fn windows_command_in_values()
    ensures
        spec_command(LinkSystem::Windows, r"C:\Users\A B\Kyubi\kyubi.exe"@)
            == r#""C:\Users\A B\Kyubi\kyubi.exe" --open-link "%1""#@,
{
    reveal_strlit("\"");
    reveal_strlit("\" --open-link \"%1\"");
    reveal_strlit(r"C:\Users\A B\Kyubi\kyubi.exe");
    reveal_strlit(r#""C:\Users\A B\Kyubi\kyubi.exe" --open-link "%1""#);
    assert(spec_command(LinkSystem::Windows, r"C:\Users\A B\Kyubi\kyubi.exe"@)
        =~= r#""C:\Users\A B\Kyubi\kyubi.exe" --open-link "%1""#@);
}

proof fn linux_command_in_values()
    ensures
        spec_command(LinkSystem::Linux, "/home/a b/kyubi"@)
            == r#""/home/a b/kyubi" --open-link %u"#@,
{
    reveal_strlit("\"");
    reveal_strlit("\" --open-link %u");
    reveal_strlit("/home/a b/kyubi");
    reveal_strlit(r#""/home/a b/kyubi" --open-link %u"#);
    assert(spec_all_simple("/home/a b/kyubi"@)) by {
        reveal_with_fuel(spec_all_simple, 16);
    }
    exec_path_as_it_is(Seq::empty(), "/home/a b/kyubi"@);
    assert(Seq::empty() + "/home/a b/kyubi"@ =~= "/home/a b/kyubi"@);
    assert(spec_command(LinkSystem::Linux, "/home/a b/kyubi"@)
        =~= r#""/home/a b/kyubi" --open-link %u"#@);
}

proof fn linux_percent_in_values()
    ensures
        spec_command(LinkSystem::Linux, "/50%/Kyubi.AppImage"@)
            == r#""/50%%/Kyubi.AppImage" --open-link %u"#@,
{
    reveal_strlit("\"");
    reveal_strlit("\" --open-link %u");
    reveal_strlit("/50%/Kyubi.AppImage");
    reveal_strlit(r#""/50%%/Kyubi.AppImage" --open-link %u"#);
    reveal_strlit("/50");
    reveal_strlit("/Kyubi.AppImage");
    assert(spec_all_simple("/50"@)) by {
        reveal_with_fuel(spec_all_simple, 4);
    }
    assert(spec_all_simple("/Kyubi.AppImage"@)) by {
        reveal_with_fuel(spec_all_simple, 16);
    }
    let start = "/50"@.push('%');
    exec_path_as_it_is(Seq::empty(), "/50"@);
    assert(Seq::empty() + "/50"@ =~= "/50"@);
    assert(start.drop_last() =~= "/50"@);
    exec_path_as_it_is(start, "/Kyubi.AppImage"@);
    assert("/50%/Kyubi.AppImage"@ =~= start + "/Kyubi.AppImage"@);
    assert(spec_command(LinkSystem::Linux, "/50%/Kyubi.AppImage"@)
        =~= r#""/50%%/Kyubi.AppImage" --open-link %u"#@);
}

proof fn linux_escapes_in_values()
    ensures
        spec_command(LinkSystem::Linux, r#"/$a`b"c\d"#@)
            == r#""/\\$a\\`b\\"c\\\\d" --open-link %u"#@,
{
    reveal_strlit("\"");
    reveal_strlit("\" --open-link %u");
    reveal_strlit(r#"/$a`b"c\d"#);
    reveal_strlit(r#""/\\$a\\`b\\"c\\\\d" --open-link %u"#);
    reveal_with_fuel(spec_exec_path, 10);
    assert(spec_command(LinkSystem::Linux, r#"/$a`b"c\d"#@)
        =~= r#""/\\$a\\`b\\"c\\\\d" --open-link %u"#@);
}

// A character that every reader here takes as it is, in quotes at least.
spec fn spec_simple(c: char) -> bool {
    ' ' <= c <= 'z' && c != '"' && c != '$' && c != '%' && c != '=' && c != '\\' && c != '`'
}

// Whether a text holds only such characters.
spec fn spec_all_simple(text: Seq<char>) -> bool
    decreases text.len(),
{
    text.len() == 0 || spec_simple(text.last()) && spec_all_simple(text.drop_last())
}

proof fn lemma_all_simple(text: Seq<char>)
    requires
        spec_all_simple(text),
    ensures
        forall|k: int| 0 <= k < text.len() ==> spec_simple(#[trigger] text[k]),
    decreases text.len(),
{
    if text.len() > 0 {
        let short = text.drop_last();
        lemma_all_simple(short);
        assert forall|k: int| 0 <= k < text.len() implies spec_simple(#[trigger] text[k]) by {
            if k < short.len() {
                assert(text[k] == short[k]);
            }
        }
    }
}

// Such characters are written in an `Exec` key as they are.
proof fn exec_path_as_it_is(before: Seq<char>, text: Seq<char>)
    requires
        spec_all_simple(text),
    ensures
        spec_exec_path(before + text) == spec_exec_path(before) + text,
    decreases text.len(),
{
    if text.len() == 0 {
        assert(before + text =~= before);
        assert(spec_exec_path(before) + text =~= spec_exec_path(before));
    } else {
        exec_path_as_it_is(before, text.drop_last());
        assert((before + text).drop_last() =~= before + text.drop_last());
        assert(spec_exec_path(before + text) =~= spec_exec_path(before) + text);
    }
}

// A path of letters, `:`, `\`, `.` and spaces has a command.
proof fn lemma_a_command(path: Seq<char>)
    requires
        spec_absolute(LinkSystem::Windows, path),
        forall|k: int|
            0 <= k < path.len() ==> !spec_refused(LinkSystem::Windows, #[trigger] path[k]),
    ensures
        spec_is_command(spec_command(LinkSystem::Windows, path)),
{
    assert(spec_quotable(LinkSystem::Windows, path));
}

// A text is no command where one of its characters is none that a command has there.
proof fn lemma_no_command(text: Seq<char>, at: int)
    requires
        0 <= at < text.len(),
        ({
            let end = text.len() - 18;
            ||| at == 0 && text[at] != '"'
            ||| 1 <= at < end && (text[at] == '"' || text[at] == '%')
            ||| end <= at && text[at] != "\" --open-link \"%1\""@[at - end]
        }),
    ensures
        !spec_is_command(text),
{
    lemma_is_command(text);
    let end = text.len() - 18;
    if end > 1 && end <= at {
        assert(text.skip(end)[at - end] == text[at]);
    }
}

/// KL-23, in values: what the systems make of texts that Kyubi does not write. Without
/// quotes a space takes the path apart; with the wrong kind of quotes around its
/// placeholder the link is not surely one argument; and what the documentation calls
/// undefined or wrong is not read.
pub proof fn lemma_kl23_readings_in_values()
    ensures
        ({
            let text = |text: Seq<char>| ArgModel::Text { text };
            &&& spec_reads(LinkSystem::Linux, "/a b --open-link %u"@) == Some(
                seq![text("/a"@), text("b"@), text("--open-link"@), ArgModel::Link],
            )
            &&& spec_reads(LinkSystem::Windows, r#""C:\a b" "%1" x"#@) == Some(
                seq![text(r"C:\a b"@), ArgModel::Link, text("x"@)],
            )
            &&& spec_reads(LinkSystem::Windows, r#""C:\a" --open-link %1"#@) is None
            &&& spec_reads(LinkSystem::Linux, r#""/a" --open-link "%u""#@) is None
            &&& spec_reads(LinkSystem::Linux, r#""/a%b" --open-link %u"#@) is None
            &&& spec_reads(LinkSystem::Linux, r#""/a$b" --open-link %u"#@) is None
            &&& spec_reads(LinkSystem::Linux, r#""/a\$b" --open-link %u"#@) is None
            &&& spec_reads(LinkSystem::Linux, r#""/a\\b" --open-link %u"#@) is None
            &&& spec_reads(LinkSystem::Linux, r#""/a"b --open-link %u"#@) is None
            &&& spec_reads(LinkSystem::Linux, r#""/a --open-link %u"#@) is None
            &&& spec_reads(LinkSystem::Linux, ""@) is None
        }),
{
    linux_without_quotes();
    windows_reads_these();
    linux_quotes_a_placeholder();
    linux_loses_its_way();
    linux_finds_no_end();
}

// The reader in quotes takes simple characters as they are, on both systems.
proof fn reads_quoted(system: LinkSystem, line: Seq<char>, text: Seq<char>)
    requires
        spec_reader(system, line).at is Quoted,
        spec_all_simple(text),
    ensures
        spec_reader(system, line + text) == (Reader {
            text: spec_reader(system, line).text + text,
            ..spec_reader(system, line)
        }),
    decreases text.len(),
{
    let before = spec_reader(system, line);
    if text.len() == 0 {
        assert(line + text =~= line);
        assert(before.text + text =~= before.text);
    } else {
        let short = text.drop_last();
        reads_quoted(system, line, short);
        assert(line + text =~= (line + short).push(text.last()));
        reads_on(system, line + short, text.last());
        assert((before.text + short).push(text.last()) =~= before.text + text);
    }
}

// Where the reader has nothing to say of a line, it has nothing of a longer one.
proof fn reads_no_more(system: LinkSystem, line: Seq<char>, more: Seq<char>)
    requires
        spec_reader(system, line).at is Lost,
    ensures
        spec_reader(system, line + more).at is Lost,
        spec_words(system, line + more) is None,
    decreases more.len(),
{
    if more.len() == 0 {
        assert(line + more =~= line);
    } else {
        reads_no_more(system, line, more.drop_last());
        assert(line + more =~= (line + more.drop_last()).push(more.last()));
        reads_on(system, line + more.drop_last(), more.last());
    }
}

// Whether a text is one argument without quotes on both systems: small letters, digits,
// `-`, `.`, `/` and `:`, or one placeholder.
spec fn spec_a_word(text: Seq<char>) -> bool {
    text.len() > 0 && spec_all_word(text)
}

spec fn spec_all_word(text: Seq<char>) -> bool
    decreases text.len(),
{
    text.len() == 0 || ('a' <= text.last() <= 'z' || '-' <= text.last() <= ':' || text.last()
        == '%') && spec_all_word(text.drop_last())
}

proof fn lemma_all_word(system: LinkSystem, text: Seq<char>)
    requires
        spec_all_word(text),
    ensures
        forall|k: int| 0 <= k < text.len() ==> spec_plain(system, #[trigger] text[k]),
    decreases text.len(),
{
    if text.len() > 0 {
        let short = text.drop_last();
        lemma_all_word(system, short);
        plain_characters(system);
        assert forall|k: int| 0 <= k < text.len() implies spec_plain(
            system,
            #[trigger] text[k],
        ) by {
            if k < short.len() {
                assert(text[k] == short[k]);
            }
        }
    }
}

// The reader after one more argument without quotes, and after the space behind it.
proof fn reads_one_more(system: LinkSystem, line: Seq<char>, word: Seq<char>)
    requires
        spec_reader(system, line).at is Between,
        spec_a_word(word),
    ensures
        ({
            let words = spec_reader(system, line).words.push(Word { text: word, quoted: false });
            &&& spec_words(system, line + word) == Some(words)
            &&& spec_reader(system, (line + word).push(' ')).words == words
            &&& spec_reader(system, (line + word).push(' ')).at is Between
        }),
{
    lemma_all_word(system, word);
    reads_word(system, line, word);
    reads_on(system, line + word, ' ');
}

// The reader after one more argument in quotes, and after the space behind it.
proof fn reads_one_more_in_quotes(system: LinkSystem, line: Seq<char>, word: Seq<char>)
    requires
        spec_reader(system, line).at is Between,
        spec_all_simple(word),
    ensures
        ({
            let words = spec_reader(system, line).words.push(Word { text: word, quoted: true });
            let quoted = (line.push('"') + word).push('"');
            &&& spec_words(system, quoted) == Some(words)
            &&& spec_reader(system, quoted) == (Reader { words, text: word, at: Reading::Closed })
            &&& spec_reader(system, quoted.push(' ')).words == words
            &&& spec_reader(system, quoted.push(' ')).at is Between
        }),
{
    reads_on(system, line, '"');
    reads_quoted(system, line.push('"'), word);
    assert(Seq::<char>::empty() + word =~= word);
    reads_on(system, line.push('"') + word, '"');
    reads_on(system, (line.push('"') + word).push('"'), ' ');
}

// What a desktop file has without a backslash is the line itself.
proof fn unescaped_simple(text: Seq<char>)
    requires
        !text.contains('\\'),
    ensures
        spec_unescaped(text) == Some(text),
{
    let nothing = Seq::<char>::empty();
    unescaped_as_it_is(text, nothing);
    assert(text + nothing =~= text);
}

proof fn percents_simple(text: Seq<char>)
    requires
        spec_all_simple(text),
    ensures
        spec_percents(text) == Some(text),
{
    let nothing = Seq::<char>::empty();
    lemma_all_simple(text);
    percents_as_they_are(text, nothing);
    assert(text + nothing =~= text);
}

proof fn linux_without_quotes()
    ensures
        spec_reads(LinkSystem::Linux, "/a b --open-link %u"@) == Some(
            seq![
                ArgModel::Text { text: "/a"@ },
                ArgModel::Text { text: "b"@ },
                ArgModel::Text { text: "--open-link"@ },
                ArgModel::Link,
            ],
        ),
{
    let system = LinkSystem::Linux;
    let nothing = Seq::<char>::empty();
    let line = "/a b --open-link %u"@;
    reveal_strlit("/a b --open-link %u");
    reveal_strlit("/a");
    reveal_strlit("b");
    reveal_strlit("--open-link");
    reveal_strlit("%u");
    assert(spec_a_word("/a"@) && spec_all_simple("/a"@)) by {
        reveal_with_fuel(spec_all_word, 3);
        reveal_with_fuel(spec_all_simple, 3);
    }
    assert(spec_a_word("b"@) && spec_all_simple("b"@)) by {
        reveal_with_fuel(spec_all_word, 2);
        reveal_with_fuel(spec_all_simple, 2);
    }
    lemma_the_flag_is_simple();
    let l1 = (nothing + "/a"@).push(' ');
    let l2 = (l1 + "b"@).push(' ');
    let l3 = (l2 + "--open-link"@).push(' ');
    reads_one_more(system, nothing, "/a"@);
    reads_one_more(system, l1, "b"@);
    reads_one_more(system, l2, "--open-link"@);
    reads_one_more(system, l3, "%u"@);
    assert(line =~= l3 + "%u"@);
    assert(!line.contains('\\')) by {
        lemma_all_simple("/a"@);
        lemma_all_simple("b"@);
        lemma_all_simple("--open-link"@);
        assert forall|k: int| 0 <= k < line.len() implies #[trigger] line[k] != '\\' by {
            if k < 2 {
                assert(line[k] == "/a"@[k]);
            } else if 5 <= k < 16 {
                assert(line[k] == "--open-link"@[k - 5]);
            }
        }
    }
    unescaped_simple(line);
    percents_simple("/a"@);
    percents_simple("b"@);
    percents_simple("--open-link"@);
    let words = spec_words(system, line)->0;
    assert(words.len() == 4);
    assert(words[0].text == "/a"@ && words[1].text == "b"@ && words[2].text == "--open-link"@
        && words[3].text == "%u"@);
    assert(!words[0].text.contains('=')) by {
        lemma_all_simple("/a"@);
    }
    let read = Seq::new(words.len(), |k: int| spec_argument(system, words[k])->0);
    assert(read =~= seq![
        ArgModel::Text { text: "/a"@ },
        ArgModel::Text { text: "b"@ },
        ArgModel::Text { text: "--open-link"@ },
        ArgModel::Link,
    ]);
}

proof fn lemma_the_flag_is_simple()
    ensures
        spec_a_word("--open-link"@) && spec_all_simple("--open-link"@) && spec_a_word("%u"@),
        "--open-link"@.len() == 11,
        "%u"@.len() == 2,
{
    reveal_strlit("--open-link");
    reveal_strlit("%u");
    reveal_with_fuel(spec_all_word, 12);
    reveal_with_fuel(spec_all_simple, 12);
}

proof fn windows_reads_these()
    ensures
        spec_reads(LinkSystem::Windows, r#""C:\a b" "%1" x"#@) == Some(
            seq![
                ArgModel::Text { text: r"C:\a b"@ },
                ArgModel::Link,
                ArgModel::Text { text: "x"@ },
            ],
        ),
        spec_unread(LinkSystem::Windows, r#""C:\a" --open-link %1"#@, 2),
{
    let system = LinkSystem::Windows;
    let nothing = Seq::<char>::empty();
    reveal_strlit("%1");
    assert(spec_a_word("%1"@)) by {
        reveal_with_fuel(spec_all_word, 3);
    }
    {
        let line = r#""C:\a b" "%1" x"#@;
        let path = r"C:\a b"@;
        reveal_strlit(r#""C:\a b" "%1" x"#);
        reveal_strlit(r"C:\a b");
        reveal_strlit("x");
        assert(spec_a_word("x"@)) by {
            reveal_with_fuel(spec_all_word, 2);
        }
        let l0 = nothing.push('"');
        let l1 = l0 + path;
        let l2 = l1.push('"').push(' ');
        let l3 = l2.push('"');
        let l4 = l3.push('%').push('1');
        let l5 = l4.push('"').push(' ');
        reads_on(system, nothing, '"');
        windows_path_in_quotes(l0, path);
        reads_on(system, l1, '"');
        reads_on(system, l1.push('"'), ' ');
        reads_on(system, l2, '"');
        reads_on(system, l3, '%');
        reads_on(system, l3.push('%'), '1');
        reads_on(system, l4, '"');
        reads_on(system, l4.push('"'), ' ');
        reads_one_more(system, l5, "x"@);
        assert(line =~= l5 + "x"@);
        assert(nothing.push('%').push('1') =~= "%1"@);
        let words = spec_words(system, line)->0;
        assert(words.len() == 3);
        assert(words[0].text == path && words[1].text == "%1"@ && words[2].text == "x"@);
        assert(path[0] != "%1"@[0]);
        assert(!path.contains('%'));
        assert(!"x"@.contains('%'));
        let read = Seq::new(words.len(), |k: int| spec_argument(system, words[k])->0);
        assert(read =~= seq![
            ArgModel::Text { text: path },
            ArgModel::Link,
            ArgModel::Text { text: "x"@ },
        ]);
    }
    {
        let line = r#""C:\a" --open-link %1"#@;
        let path = r"C:\a"@;
        reveal_strlit(r#""C:\a" --open-link %1"#);
        reveal_strlit(r"C:\a");
        reveal_strlit("--open-link");
        lemma_the_flag_is_simple();
        let l0 = nothing.push('"');
        let l1 = l0 + path;
        let l2 = l1.push('"').push(' ');
        let l3 = (l2 + "--open-link"@).push(' ');
        reads_on(system, nothing, '"');
        windows_path_in_quotes(l0, path);
        reads_on(system, l1, '"');
        reads_on(system, l1.push('"'), ' ');
        reads_one_more(system, l2, "--open-link"@);
        reads_one_more(system, l3, "%1"@);
        assert(line =~= l3 + "%1"@);
        let words = spec_words(system, line)->0;
        assert(words[2] == Word { text: "%1"@, quoted: false });
        assert("%1"@[0] == '%');
        assert(spec_unread(system, line, 2));
    }
}

// The program of a Windows line, in its quotes, for the two short paths above.
proof fn windows_path_in_quotes(line: Seq<char>, path: Seq<char>)
    requires
        spec_reader(LinkSystem::Windows, line) == (Reader {
            words: Seq::empty(),
            text: Seq::empty(),
            at: Reading::Quoted,
        }),
        4 <= path.len() <= 6,
        forall|k: int| 0 <= k < path.len() ==> !spec_control(#[trigger] path[k]) && path[k] != '"',
    ensures
        spec_reader(LinkSystem::Windows, line + path) == (Reader {
            words: Seq::empty(),
            text: path,
            at: Reading::Quoted,
        }),
{
    reader_in_quotes(line, path);
    assert(Seq::<char>::empty() + path =~= path);
}

// Whether a line holds no escape and is taken apart, but its argument at `k` is none that
// `spec_argument` gives a meaning. `spec_reads` says nothing of such a line.
spec fn spec_unread(system: LinkSystem, line: Seq<char>, k: int) -> bool {
    &&& system is Linux ==> spec_unescaped(line) == Some(line)
    &&& spec_words(system, line) matches Some(words) && 0 <= k < words.len() && spec_argument(
        system,
        words[k],
    ) is None
}

proof fn linux_quotes_a_placeholder()
    ensures
        spec_unread(LinkSystem::Linux, r#""/a" --open-link "%u""#@, 2),
        spec_unread(LinkSystem::Linux, r#""/a%b" --open-link %u"#@, 0),
{
    let system = LinkSystem::Linux;
    let nothing = Seq::<char>::empty();
    reveal_strlit("/a");
    reveal_strlit("--open-link");
    reveal_strlit("%u");
    lemma_the_flag_is_simple();
    assert(spec_all_simple("/a"@)) by {
        reveal_with_fuel(spec_all_simple, 3);
    }
    lemma_all_simple("/a"@);
    lemma_all_simple("--open-link"@);
    {
        let line = r#""/a" --open-link "%u""#@;
        reveal_strlit(r#""/a" --open-link "%u""#);
        let l1 = (nothing.push('"') + "/a"@).push('"').push(' ');
        let l2 = (l1 + "--open-link"@).push(' ');
        let l3 = l2.push('"').push('%').push('u');
        reads_one_more_in_quotes(system, nothing, "/a"@);
        reads_one_more(system, l1, "--open-link"@);
        reads_on(system, l2, '"');
        reads_on(system, l2.push('"'), '%');
        reads_on(system, l2.push('"').push('%'), 'u');
        reads_on(system, l3, '"');
        assert(line =~= l3.push('"'));
        assert forall|k: int| 0 <= k < line.len() implies #[trigger] line[k] != '\\' by {
            if 1 <= k < 3 {
                assert(line[k] == "/a"@[k - 1]);
            } else if 5 <= k < 16 {
                assert(line[k] == "--open-link"@[k - 5]);
            }
        }
        unescaped_simple(line);
        let words = spec_words(system, line)->0;
        assert(words[2].quoted && words[2].text[0] == '%' && words[2].text[1] == 'u');
        assert(spec_unread(system, line, 2));
    }
    {
        let line = r#""/a%b" --open-link %u"#@;
        reveal_strlit(r#""/a%b" --open-link %u"#);
        let l0 = nothing.push('"') + "/a"@;
        let l1 = l0.push('%').push('b').push('"').push(' ');
        let l2 = (l1 + "--open-link"@).push(' ');
        reads_on(system, nothing, '"');
        reads_quoted(system, nothing.push('"'), "/a"@);
        reads_on(system, l0, '%');
        reads_on(system, l0.push('%'), 'b');
        reads_on(system, l0.push('%').push('b'), '"');
        reads_on(system, l0.push('%').push('b').push('"'), ' ');
        reads_one_more(system, l1, "--open-link"@);
        reads_one_more(system, l2, "%u"@);
        assert(line =~= l2 + "%u"@);
        assert forall|k: int| 0 <= k < line.len() implies #[trigger] line[k] != '\\' by {
            if 1 <= k < 3 {
                assert(line[k] == "/a"@[k - 1]);
            } else if 7 <= k < 18 {
                assert(line[k] == "--open-link"@[k - 7]);
            }
        }
        unescaped_simple(line);
        let words = spec_words(system, line)->0;
        let rest = seq!['%', 'b'];
        assert(words[0].text =~= "/a"@ + rest);
        percents_as_they_are("/a"@, rest);
        assert(rest[0] == '%' && rest[1] == 'b');
        assert(spec_unread(system, line, 0));
    }
}

proof fn linux_loses_its_way()
    ensures
        spec_reads(LinkSystem::Linux, r#""/a$b" --open-link %u"#@) is None,
        spec_reads(LinkSystem::Linux, r#""/a\$b" --open-link %u"#@) is None,
        spec_reads(LinkSystem::Linux, r#""/a\\b" --open-link %u"#@) is None,
        spec_reads(LinkSystem::Linux, r#""/a"b --open-link %u"#@) is None,
{
    let system = LinkSystem::Linux;
    let nothing = Seq::<char>::empty();
    let rest = r#"b" --open-link %u"#@;
    let bare = "b --open-link %u"@;
    reveal_strlit(r#"b" --open-link %u"#);
    reveal_strlit("b --open-link %u");
    reveal_strlit("/a");
    assert(spec_all_simple("/a"@)) by {
        reveal_with_fuel(spec_all_simple, 3);
    }
    lemma_all_simple("/a"@);
    let start = nothing.push('"') + "/a"@;
    assert(!start.contains('\\'));
    lemma_no_backslash();
    reads_on(system, nothing, '"');
    reads_quoted(system, nothing.push('"'), "/a"@);

    reveal_strlit(r#""/a$b" --open-link %u"#);
    let line = start.push('$') + rest;
    assert(r#""/a$b" --open-link %u"#@ =~= line);
    reads_on(system, start, '$');
    reads_no_more(system, start.push('$'), rest);
    assert(!start.push('$').contains('\\'));
    unescaped_simple(rest);
    unescaped_as_it_is(start.push('$'), rest);

    reveal_strlit(r#""/a\$b" --open-link %u"#);
    let after = seq!['\\', '$'] + rest;
    assert(r#""/a\$b" --open-link %u"#@ =~= start + after);
    unescaped_as_it_is(start, after);
    assert(after[0] == '\\' && after[1] == '$');

    reveal_strlit(r#""/a\\b" --open-link %u"#);
    assert(r#""/a\\b" --open-link %u"#@ =~= start + (seq!['\\', '\\'] + rest));
    unescaped_backslash(rest);
    unescaped_as_it_is(start, seq!['\\', '\\'] + rest);
    let line = start + (seq!['\\'] + rest);
    reads_on(system, start, '\\');
    reads_on(system, start.push('\\'), 'b');
    assert(line =~= start.push('\\').push('b') + rest.skip(1));
    reads_no_more(system, start.push('\\').push('b'), rest.skip(1));

    reveal_strlit(r#""/a"b --open-link %u"#);
    let line = start.push('"') + bare;
    assert(r#""/a"b --open-link %u"#@ =~= line);
    reads_on(system, start, '"');
    reads_on(system, start.push('"'), 'b');
    assert(line =~= start.push('"').push('b') + bare.skip(1));
    reads_no_more(system, start.push('"').push('b'), bare.skip(1));
    assert(!start.push('"').contains('\\'));
    unescaped_simple(bare);
    unescaped_as_it_is(start.push('"'), bare);
}

// Neither end of the lines above holds a backslash.
proof fn lemma_no_backslash()
    ensures
        !r#"b" --open-link %u"#@.contains('\\'),
        !"b --open-link %u"@.contains('\\'),
        !" --open-link %u"@.contains('\\'),
{
    let end = " --open-link %u"@;
    reveal_strlit(" --open-link %u");
    reveal_strlit("--open-link");
    lemma_the_flag_is_simple();
    lemma_all_simple("--open-link"@);
    assert forall|k: int| 0 <= k < end.len() implies #[trigger] end[k] != '\\' by {
        if 1 <= k < 12 {
            assert(end[k] == "--open-link"@[k - 1]);
        }
    }
    let rest = r#"b" --open-link %u"#@;
    reveal_strlit(r#"b" --open-link %u"#);
    assert forall|k: int| 0 <= k < rest.len() implies #[trigger] rest[k] != '\\' by {
        if 2 <= k {
            assert(rest =~= seq!['b', '"'] + end);
            assert(rest[k] == end[k - 2]);
        }
    }
    let bare = "b --open-link %u"@;
    reveal_strlit("b --open-link %u");
    assert forall|k: int| 0 <= k < bare.len() implies #[trigger] bare[k] != '\\' by {
        if 1 <= k {
            assert(bare =~= seq!['b'] + end);
            assert(bare[k] == end[k - 1]);
        }
    }
}

proof fn linux_finds_no_end()
    ensures
        spec_reads(LinkSystem::Linux, r#""/a --open-link %u"#@) is None,
        spec_reads(LinkSystem::Linux, ""@) is None,
{
    let system = LinkSystem::Linux;
    let nothing = Seq::<char>::empty();
    let start = nothing.push('"');
    let path = "/a --open-link "@;
    let line = r#""/a --open-link %u"#@;
    reveal_strlit(r#""/a --open-link %u"#);
    reveal_strlit("/a --open-link ");
    reveal_strlit("");
    assert(""@ =~= nothing);
    assert(spec_all_simple(path)) by {
        reveal_with_fuel(spec_all_simple, 16);
    }
    lemma_all_simple(path);
    reads_on(system, nothing, '"');
    reads_quoted(system, start, path);
    let l1 = start + path;
    reads_on(system, l1, '%');
    reads_on(system, l1.push('%'), 'u');
    assert(line =~= l1.push('%').push('u'));
    assert forall|k: int| 0 <= k < line.len() implies #[trigger] line[k] != '\\' by {
        if 1 <= k < 16 {
            assert(line[k] == path[k - 1]);
        }
    }
    unescaped_simple(line);
}

} // verus!
