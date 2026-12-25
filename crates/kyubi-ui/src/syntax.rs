// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Syntax highlighting (D136): the code blocks of a message whose `code`
//! names a language, and the JSON of a source panel.
//!
//! A code block is read by syntect with bat's syntax collection
//! (`two-face`), which knows about two hundred languages by name and by file
//! extension. What syntect matched is named by `TextMate` scopes; this module
//! reduces them to a handful of [`Syntax`] classes, which the views colour
//! from the theme's tokens, so a block follows the theme rather than a
//! syntect theme. A language syntect does not know leaves the block plain.
//! Reading a code block is library work over a wire format (EX-3, EX-5)
//! and decides nothing: the text drawn is the text the sanitizer kept.
//!
//! A text file is read the same way by its name (D570), as far as the core's
//! `line_highlighted` goes and for [`FILE_TIME`] at most.
//!
//! JSON is written out here from a parsed value, indented as `serde_json`'s
//! pretty printer indents it, with each token's class beside it, so the
//! source panel needs no second parse to colour it.

use std::collections::HashMap;
use std::ops::Range;
use std::sync::LazyLock;
use std::time::{Duration, Instant};

use kyubi_core::text_file::line_highlighted;
use serde_json::Value;
use syntect::parsing::{ParseState, Scope, ScopeStack, SyntaxReference, SyntaxSet};
use syntect::util::LinesWithEndings;

/// What a stretch of highlighted text is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Syntax {
    /// A keyword or an operator word.
    Keyword,
    /// A string.
    String,
    /// A number, a boolean, `null` or another constant.
    Constant,
    /// A comment.
    Comment,
    /// A name being defined or called: a function, a type, a tag, an
    /// attribute; and a JSON object's key.
    Name,
    /// A JSON bracket, brace, colon or comma.
    Punctuation,
}

/// The syntax set, read once: deserializing it takes tens of milliseconds,
/// which the first code block pays on the background executor.
static SYNTAXES: LazyLock<SyntaxSet> = LazyLock::new(two_face::syntax::extra_newlines);

/// The largest code block highlighted, in bytes. A larger one is drawn
/// plain: syntect is regex-driven, and a message's text is the sender's.
pub const MAX_HIGHLIGHTED: usize = 32 * 1024;

/// How long the highlighting of one file may take. What follows is plain.
pub const FILE_TIME: Duration = Duration::from_secs(2);

/// The syntax a code block's language names, by name or file extension, in
/// any ASCII case, with the common short names spelled out.
fn find_syntax(language: &str) -> Option<&'static SyntaxReference> {
    let syntaxes = &*SYNTAXES;
    let lower = language.to_ascii_lowercase();
    let alias = match lower.as_str() {
        "text" | "plain" | "plaintext" | "txt" => return None,
        "shell" | "sh" | "zsh" | "console" => "bash",
        "c++" => "cpp",
        "c#" | "csharp" => "cs",
        "jsonc" | "json5" => "json",
        "golang" => "go",
        "kt" | "kts" => "kotlin",
        "py" | "py3" | "python3" => "python",
        "rs" => "rust",
        "ts" => "typescript",
        "js" | "node" => "javascript",
        "yml" => "yaml",
        "md" => "markdown",
        "make" => "Makefile",
        "dockerfile" => "Dockerfile",
        other => other,
    };
    [language, lower.as_str(), alias]
        .into_iter()
        .find_map(|token| syntaxes.find_syntax_by_token(token))
        .filter(|syntax| syntax.name != "Plain Text")
}

/// The syntax of a file by its name: by the whole of it, as `Makefile` has
/// one, or by its extension.
fn file_syntax(name: &str) -> Option<&'static SyntaxReference> {
    let whole = SYNTAXES.find_syntax_by_extension(name);
    let extension = || find_syntax(name.rsplit_once('.')?.1);
    whole
        .or_else(extension)
        .filter(|syntax| syntax.name != "Plain Text")
}

/// The classes of the stretches of `code` in `language`, in order and not
/// overlapping, or nothing when the language is not known or the block is
/// larger than [`MAX_HIGHLIGHTED`]. Text no class names is left out, and so
/// is what is left at `until`, for the blocks of a file (D571).
pub fn highlight(
    language: &str,
    code: &str,
    until: Option<Instant>,
) -> Vec<(Range<usize>, Syntax)> {
    if code.len() > MAX_HIGHLIGHTED {
        return Vec::new();
    }
    find_syntax(language).map_or_else(Vec::new, |syntax| {
        classes(syntax, code, |before, line| {
            in_time(until).then(|| line_highlighted(before, line))
        })
    })
}

/// The classes of the stretches of the file `text`, whose name is `name`, as
/// [`highlight`] gives them: of the lines the core says, until the time is up.
pub fn highlight_file(name: &str, text: &str, until: Instant) -> Vec<(Range<usize>, Syntax)> {
    file_syntax(name).map_or_else(Vec::new, |syntax| {
        classes(syntax, text, |before, line| {
            in_time(Some(until)).then(|| line_highlighted(before, line))
        })
    })
}

/// Whether it is not `until` yet.
fn in_time(until: Option<Instant>) -> bool {
    until.is_none_or(|until| Instant::now() < until)
}

/// The classes of the stretches of `code` in `syntax`. `reads` says of each
/// line, by the bytes before it and its own, whether it is read; with none,
/// neither it nor any after it is.
fn classes(
    syntax: &SyntaxReference,
    code: &str,
    reads: impl Fn(usize, usize) -> Option<bool>,
) -> Vec<(Range<usize>, Syntax)> {
    let syntaxes = &*SYNTAXES;
    let mut state = ParseState::new(syntax);
    let mut scopes = ScopeStack::new();
    let mut classes: HashMap<Scope, Option<Syntax>> = HashMap::new();
    let mut out: Vec<(Range<usize>, Syntax)> = Vec::new();
    let mut push = |range: Range<usize>, scopes: &ScopeStack| {
        if range.is_empty() {
            return;
        }
        // The innermost scope that names a class wins, so a string's
        // quotes are the string's.
        let class = scopes
            .scopes
            .iter()
            .rev()
            .find_map(|scope| *classes.entry(*scope).or_insert_with(|| class_of(*scope)));
        if let Some(class) = class {
            match out.last_mut() {
                Some((last, was)) if last.end == range.start && *was == class => {
                    last.end = range.end;
                }
                _ => out.push((range, class)),
            }
        }
    };
    let mut offset = 0;
    for line in LinesWithEndings::from(code) {
        let Some(read) = reads(offset, line.len()) else {
            break;
        };
        // A line syntect gives up on keeps the scopes it started with.
        if read && let Ok(operations) = state.parse_line(line, syntaxes) {
            let mut at = 0;
            for (index, operation) in operations {
                let index = index.min(line.len());
                push(offset + at..offset + index, &scopes);
                if scopes.apply(&operation).is_err() {
                    break;
                }
                at = index;
            }
            push(offset + at..offset + line.len(), &scopes);
        }
        offset += line.len();
    }
    out
}

/// The class a `TextMate` scope names, or `None` to leave it to an enclosing
/// scope.
fn class_of(scope: Scope) -> Option<Syntax> {
    let name = scope.build_string();
    let is = |prefix: &str| {
        name == prefix
            || name
                .strip_prefix(prefix)
                .is_some_and(|rest| rest.starts_with('.'))
    };
    if is("punctuation.definition.string")
        || is("punctuation.definition.comment")
        || is("meta")
        || is("source")
        || is("text")
        || is("invalid")
    {
        None
    } else if is("comment") {
        Some(Syntax::Comment)
    } else if is("string") || is("constant.character.escape") {
        Some(Syntax::String)
    } else if is("constant") || is("support.constant") || is("entity.name.constant") {
        Some(Syntax::Constant)
    } else if is("keyword.operator") && !is("keyword.operator.word") {
        None
    } else if is("keyword") || is("storage") {
        Some(Syntax::Keyword)
    } else if is("entity.name")
        || is("entity.other.attribute-name")
        || is("support.function")
        || is("support.type")
        || is("support.class")
        || is("variable.function")
    {
        Some(Syntax::Name)
    } else {
        None
    }
}

/// JSON text as `serde_json`'s pretty printer writes it, two spaces a
/// level, with each token's class: object keys are names, strings strings,
/// numbers, booleans and `null` constants, and brackets, braces, colons and
/// commas punctuation.
pub fn pretty_json(value: &Value) -> (String, Vec<(Range<usize>, Syntax)>) {
    // Each frame is a container being written: its items and the place of
    // the next one; the stack's height is its depth. The walk is
    // iterative, so a deeply nested event costs no stack.
    enum Frame<'a> {
        Object(Vec<(&'a String, &'a Value)>, usize),
        Array(&'a [Value], usize),
    }
    let mut out = String::new();
    let mut classes = Vec::new();
    let mut mark = |out: &mut String, text: &str, class: Syntax| {
        let start = out.len();
        out.push_str(text);
        classes.push((start..out.len(), class));
    };
    let indent = |out: &mut String, depth: usize| {
        out.push('\n');
        for _ in 0..depth {
            out.push_str("  ");
        }
    };
    let mut stack: Vec<Frame<'_>> = Vec::new();
    let mut next = Some(value);
    loop {
        if let Some(value) = next.take() {
            match value {
                Value::Object(map) if !map.is_empty() => {
                    mark(&mut out, "{", Syntax::Punctuation);
                    stack.push(Frame::Object(map.iter().collect(), 0));
                }
                Value::Array(items) if !items.is_empty() => {
                    mark(&mut out, "[", Syntax::Punctuation);
                    stack.push(Frame::Array(items, 0));
                }
                Value::Object(_) => mark(&mut out, "{}", Syntax::Punctuation),
                Value::Array(_) => mark(&mut out, "[]", Syntax::Punctuation),
                Value::String(_) => mark(&mut out, &value.to_string(), Syntax::String),
                Value::Number(_) | Value::Bool(_) | Value::Null => {
                    mark(&mut out, &value.to_string(), Syntax::Constant);
                }
            }
        }
        let depth = stack.len();
        let Some(frame) = stack.last_mut() else {
            break;
        };
        match frame {
            Frame::Object(entries, at) => {
                if let Some((key, item)) = entries.get(*at) {
                    if *at > 0 {
                        mark(&mut out, ",", Syntax::Punctuation);
                    }
                    *at += 1;
                    indent(&mut out, depth);
                    mark(
                        &mut out,
                        &Value::String((**key).clone()).to_string(),
                        Syntax::Name,
                    );
                    mark(&mut out, ":", Syntax::Punctuation);
                    out.push(' ');
                    next = Some(*item);
                } else {
                    stack.pop();
                    indent(&mut out, depth - 1);
                    mark(&mut out, "}", Syntax::Punctuation);
                }
            }
            Frame::Array(items, at) => {
                if let Some(item) = items.get(*at) {
                    if *at > 0 {
                        mark(&mut out, ",", Syntax::Punctuation);
                    }
                    *at += 1;
                    indent(&mut out, depth);
                    next = Some(item);
                } else {
                    stack.pop();
                    indent(&mut out, depth - 1);
                    mark(&mut out, "]", Syntax::Punctuation);
                }
            }
        }
    }
    (out, classes)
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::{FILE_TIME, Syntax, highlight_file, pretty_json};

    fn highlight(language: &str, code: &str) -> Vec<(std::ops::Range<usize>, Syntax)> {
        super::highlight(language, code, None)
    }

    fn classes(language: &str, code: &str) -> Vec<(String, Syntax)> {
        highlight(language, code)
            .into_iter()
            .filter_map(|(range, class)| Some((code.get(range)?.to_owned(), class)))
            .collect()
    }

    #[test]
    fn a_known_language_is_highlighted() {
        let found = classes("rust", "fn main() { let x = \"hi\"; // note\n}\n");
        assert!(
            found.contains(&("fn".to_owned(), Syntax::Keyword)),
            "{found:?}"
        );
        assert!(
            found.contains(&("\"hi\"".to_owned(), Syntax::String)),
            "{found:?}"
        );
        assert!(
            found.contains(&("// note\n".to_owned(), Syntax::Comment)),
            "{found:?}"
        );
    }

    #[test]
    fn short_names_and_case_find_their_language() {
        for (language, code) in [
            ("PY", "def f(): return 1\n"),
            ("ts", "const x: number = 1;\n"),
            ("sh", "echo \"x\"\n"),
        ] {
            assert_ne!(highlight(language, code).len(), 0, "{language}");
        }
    }

    #[test]
    fn an_unknown_language_or_plain_text_stays_plain() {
        assert_eq!(highlight("no-such-language", "fn x() {}").len(), 0);
        assert_eq!(highlight("text", "fn x() {}").len(), 0);
    }

    #[test]
    fn a_block_too_large_stays_plain() {
        let code = "let x = 1;\n".repeat(super::MAX_HIGHLIGHTED / 8);
        assert_eq!(highlight("rust", &code).len(), 0);
    }

    #[test]
    fn a_file_is_highlighted_by_its_name() {
        let until = Instant::now() + 10 * FILE_TIME;
        for (name, text) in [
            ("fox.rs", "fn main() {}\n"),
            ("FOX.RS", "fn main() {}\n"),
            ("a.b.py", "def f(): return 1\n"),
            ("Makefile", "all:\n\techo \"fox\"\n"),
            ("notes.md", "# Fox\n"),
        ] {
            assert_ne!(highlight_file(name, text, until), [], "{name}");
        }
        for name in ["fox.txt", "fox", "", "."] {
            assert_eq!(highlight_file(name, "fn main() {}\n", until), [], "{name}");
        }
    }

    /// A line too long is left plain and the ones after it are not, and
    /// nothing is read once the time is up.
    #[test]
    fn a_files_long_lines_and_the_rest_after_its_time_stay_plain() {
        let until = Instant::now() + 10 * FILE_TIME;
        let long = format!("let x = \"{}\";\n", "y".repeat(3000));
        let text = format!("{long}let y = 1;\n");
        let classes = highlight_file("fox.rs", &text, until);
        assert_eq!(classes.first().map(|(r, _)| r.start), Some(long.len()));
        assert_eq!(highlight_file("fox.rs", &text, Instant::now()), []);
    }

    #[test]
    fn json_is_written_as_serde_json_writes_it() {
        let value: serde_json::Value =
            serde_json::from_str(r#"{"a":[1,true,null,"s",{}],"b":{"c":"d"},"e":[]}"#)
                .expect("valid JSON");
        let (text, _) = pretty_json(&value);
        assert_eq!(
            text,
            serde_json::to_string_pretty(&value).expect("a value serializes")
        );
    }

    #[test]
    fn json_tokens_carry_their_classes() {
        let value = serde_json::json!({"key": ["v", 2, false]});
        let (text, classes) = pretty_json(&value);
        let of = |class| {
            classes
                .iter()
                .filter(|(_, c)| *c == class)
                .filter_map(|(r, _)| text.get(r.clone()))
                .collect::<Vec<_>>()
        };
        assert_eq!(of(Syntax::Name), ["\"key\""]);
        assert_eq!(of(Syntax::String), ["\"v\""]);
        assert_eq!(of(Syntax::Constant), ["2", "false"]);
    }

    #[test]
    fn deep_json_costs_no_stack() {
        let depth = 1_000;
        let mut value = serde_json::Value::Null;
        for _ in 0..depth {
            value = serde_json::Value::Array(vec![value]);
        }
        let (text, _) = pretty_json(&value);
        assert!(text.starts_with('['));
        assert_eq!(text.matches('[').count(), depth);
    }
}
