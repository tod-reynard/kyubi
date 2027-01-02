// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a file claims to be text, by its name and its declared type:
//! TF-1 to TF-4 of component 124 of
//! [verification.md](../../../../docs/verification.md).
//!
//! The sender chooses both, so a claim says only whether kyubi looks. The
//! text's bytes say whether it is text ([`super::text_code`] and
//! [`super::reads_as_text`], after a strict decoding).
#[cfg(verus_only)]
use crate::attachment::ends_in_svg;
use vstd::prelude::*;

verus! {

/// What a file's name and its declared type claim it to be.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum TextClaim {
    /// No text. The file is a card, as before D570.
    Nothing,
    /// A text, shown as its source.
    Text,
    /// A Markdown text, which the viewer can also draw rendered (D571).
    Markdown,
}

/// An ASCII capital as its small letter, and any other character as it is.
pub open spec fn spec_small(c: char) -> char {
    if 'A' <= c && c <= 'Z' {
        ((c as u8) + 0x20) as char
    } else {
        c
    }
}

/// A text with each ASCII capital as its small letter.
pub open spec fn spec_folded(text: Seq<char>) -> Seq<char> {
    Seq::new(text.len(), |i: int| spec_small(text[i]))
}

/// The place of the last full stop of a name, if it has one.
pub closed spec fn spec_last_dot(name: Seq<char>) -> Option<int>
    decreases name.len(),
{
    if name.len() == 0 {
        None
    } else if name.last() == '.' {
        Some(name.len() - 1)
    } else {
        spec_last_dot(name.drop_last())
    }
}

/// TF-1. The extensions of Markdown, in small letters.
pub closed spec fn spec_markdown_extension(ext: Seq<char>) -> bool {
    ||| ext == "md"@
    ||| ext == "markdown"@
    ||| ext == "mdown"@
    ||| ext == "mkd"@
}

/// TF-1. The extensions of text, in small letters.
pub closed spec fn spec_text_extension(ext: Seq<char>) -> bool {
    spec_record_extension(ext) || spec_page_extension(ext) || spec_source_extension(ext)
        || spec_script_extension(ext)
}

/// TF-1. Notes, records, tables and settings.
pub closed spec fn spec_record_extension(ext: Seq<char>) -> bool {
    ||| ext == "txt"@
    ||| ext == "text"@
    ||| ext == "log"@
    ||| ext == "csv"@
    ||| ext == "tsv"@
    ||| ext == "json"@
    ||| ext == "jsonl"@
    ||| ext == "ndjson"@
    ||| ext == "jsonc"@
    ||| ext == "json5"@
    ||| ext == "yaml"@
    ||| ext == "yml"@
    ||| ext == "toml"@
    ||| ext == "ini"@
    ||| ext == "cfg"@
    ||| ext == "conf"@
    ||| ext == "env"@
    ||| ext == "properties"@
    ||| ext == "lock"@
}

/// TF-1. Pages, their styles, documents written as text, and descriptions of
/// data.
pub closed spec fn spec_page_extension(ext: Seq<char>) -> bool {
    ||| ext == "xml"@
    ||| ext == "html"@
    ||| ext == "htm"@
    ||| ext == "svg"@
    ||| ext == "css"@
    ||| ext == "scss"@
    ||| ext == "less"@
    ||| ext == "vue"@
    ||| ext == "tex"@
    ||| ext == "rst"@
    ||| ext == "adoc"@
    ||| ext == "org"@
    ||| ext == "srt"@
    ||| ext == "vtt"@
    ||| ext == "ics"@
    ||| ext == "vcf"@
    ||| ext == "diff"@
    ||| ext == "patch"@
    ||| ext == "graphql"@
    ||| ext == "proto"@
}

/// TF-1. Source text.
pub closed spec fn spec_source_extension(ext: Seq<char>) -> bool {
    ||| ext == "js"@
    ||| ext == "mjs"@
    ||| ext == "cjs"@
    ||| ext == "ts"@
    ||| ext == "tsx"@
    ||| ext == "jsx"@
    ||| ext == "rs"@
    ||| ext == "go"@
    ||| ext == "c"@
    ||| ext == "h"@
    ||| ext == "cc"@
    ||| ext == "cpp"@
    ||| ext == "hpp"@
    ||| ext == "cs"@
    ||| ext == "java"@
    ||| ext == "kt"@
    ||| ext == "swift"@
    ||| ext == "gradle"@
}

/// TF-1. Scripts and what is written for an interpreter.
pub closed spec fn spec_script_extension(ext: Seq<char>) -> bool {
    ||| ext == "py"@
    ||| ext == "rb"@
    ||| ext == "php"@
    ||| ext == "pl"@
    ||| ext == "lua"@
    ||| ext == "r"@
    ||| ext == "sh"@
    ||| ext == "bash"@
    ||| ext == "zsh"@
    ||| ext == "fish"@
    ||| ext == "nu"@
    ||| ext == "ps1"@
    ||| ext == "bat"@
    ||| ext == "cmd"@
    ||| ext == "sql"@
    ||| ext == "cmake"@
    ||| ext == "nix"@
}

/// TF-2. The names without a full stop that are text, in small letters.
pub closed spec fn spec_text_name(name: Seq<char>) -> bool {
    ||| name == "makefile"@
    ||| name == "dockerfile"@
    ||| name == "readme"@
    ||| name == "license"@
    ||| name == "changelog"@
}

/// TF-1, TF-2. What a name claims by itself: by what follows its last full
/// stop, or, where it has none, as a whole; in any ASCII case.
pub closed spec fn spec_name_claim(name: Seq<char>) -> TextClaim {
    match spec_last_dot(name) {
        Some(at) => {
            let ext = spec_folded(name.subrange(at + 1, name.len() as int));
            if spec_markdown_extension(ext) {
                TextClaim::Markdown
            } else if spec_text_extension(ext) {
                TextClaim::Text
            } else {
                TextClaim::Nothing
            }
        },
        None => if spec_text_name(spec_folded(name)) {
            TextClaim::Text
        } else {
            TextClaim::Nothing
        },
    }
}

/// TF-3. What stands before the first semicolon of a declared type, or all of
/// it: the type without its parameters.
pub open spec fn spec_before_parameters(declared: Seq<char>) -> Seq<char>
    decreases declared.len(),
{
    if declared.len() == 0 || declared[0] == ';' {
        Seq::empty()
    } else {
        seq![declared[0]] + spec_before_parameters(declared.drop_first())
    }
}

/// TF-3. A text without the spaces (U+0020) it begins with.
pub open spec fn spec_without_first_spaces(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text[0] == ' ' {
        spec_without_first_spaces(text.drop_first())
    } else {
        text
    }
}

/// TF-3. A text without the spaces (U+0020) it ends in.
pub open spec fn spec_without_last_spaces(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text.last() == ' ' {
        spec_without_last_spaces(text.drop_last())
    } else {
        text
    }
}

/// TF-3. The types outside `text/` that are text, in small letters.
pub closed spec fn spec_text_application(named: Seq<char>) -> bool {
    ||| named == "application/json"@
    ||| named == "application/x-ndjson"@
    ||| named == "application/xml"@
    ||| named == "application/toml"@
    ||| named == "application/yaml"@
    ||| named == "application/x-yaml"@
    ||| named == "application/javascript"@
    ||| named == "application/x-sh"@
    ||| named == "application/sql"@
    ||| named == "image/svg+xml"@
}

/// TF-3. What a declared type claims by itself: its parameters left out, the
/// spaces about it too, and in any ASCII case.
pub closed spec fn spec_type_claim(declared: Seq<char>) -> TextClaim {
    let named = spec_folded(
        spec_without_last_spaces(spec_without_first_spaces(spec_before_parameters(declared))),
    );
    if named == "text/markdown"@ || named == "text/x-markdown"@ {
        TextClaim::Markdown
    } else if "text/"@.is_prefix_of(named) || spec_text_application(named) {
        TextClaim::Text
    } else {
        TextClaim::Nothing
    }
}

/// TF-1 to TF-4. What a file claims to be: what its name claims, and where
/// that is nothing, what its declared type does.
pub closed spec fn spec_text_claim(name: Seq<char>, declared: Seq<char>) -> TextClaim {
    match spec_name_claim(name) {
        TextClaim::Nothing => spec_type_claim(declared),
        TextClaim::Text => TextClaim::Text,
        TextClaim::Markdown => TextClaim::Markdown,
    }
}

/// The characters of a text.
pub(crate) fn characters(text: &str) -> (characters: Vec<char>)
    ensures
        characters@ == text@,
{
    let mut characters: Vec<char> = Vec::new();
    for c in it: text.chars()
        invariant
            it.seq() == text@,
            characters@ == text@.subrange(0, it.index()),
    {
        characters.push(c);
    }
    characters
}

/// An ASCII capital as its small letter, and any other character as it is.
pub(crate) fn small(c: char) -> (r: char)
    ensures
        r == spec_small(c),
{
    match c {
        'A'..='Z' => ((c as u8) + 0x20) as char,
        _ => c,
    }
}

/// The characters from `from` up to `to`, each ASCII capital as its small
/// letter.
pub(crate) fn folded(text: &[char], from: usize, to: usize) -> (folded: String)
    requires
        from <= to <= text@.len(),
    ensures
        folded@ == spec_folded(text@.subrange(from as int, to as int)),
{
    let mut folded = String::new();
    let mut at = from;
    while at < to
        invariant
            from <= at <= to <= text@.len(),
            folded@ =~= spec_folded(text@.subrange(from as int, at as int)),
        decreases to - at,
    {
        folded.push(small(text[at]));
        at += 1;
    }
    folded
}

/// The place of the last full stop of a name, if it has one.
pub(crate) fn last_dot(name: &[char]) -> (at: Option<usize>)
    ensures
        at is Some <==> spec_last_dot(name@) is Some,
        at matches Some(at) ==> spec_last_dot(name@) == Some(at as int) && at < name.len(),
{
    let mut left = name.len();
    proof {
        assert(name@.subrange(0, left as int) =~= name@);
    }
    while left > 0
        invariant
            left <= name.len(),
            spec_last_dot(name@) == spec_last_dot(name@.subrange(0, left as int)),
        decreases left,
    {
        proof {
            assert(name@.subrange(0, left as int).drop_last() =~= name@.subrange(0, left - 1));
        }
        left -= 1;
        if name[left] == '.' {
            return Some(left);
        }
    }
    None
}

/// Whether an extension is one of Markdown (TF-1).
fn markdown_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_markdown_extension(ext@),
{
    ext == "md" || ext == "markdown" || ext == "mdown" || ext == "mkd"
}

/// Whether an extension is one of notes, records, tables and settings (TF-1).
fn record_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_record_extension(ext@),
{
    ext == "txt" || ext == "text" || ext == "log" || ext == "csv" || ext == "tsv" || ext == "json"
        || ext == "jsonl" || ext == "ndjson" || ext == "jsonc" || ext == "json5" || ext == "yaml"
        || ext == "yml" || ext == "toml" || ext == "ini" || ext == "cfg" || ext == "conf" || ext
        == "env" || ext == "properties" || ext == "lock"
}

/// Whether an extension is one of pages and of descriptions of data (TF-1).
fn page_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_page_extension(ext@),
{
    ext == "xml" || ext == "html" || ext == "htm" || ext == "svg" || ext == "css" || ext == "scss"
        || ext == "less" || ext == "vue" || ext == "tex" || ext == "rst" || ext == "adoc" || ext
        == "org" || ext == "srt" || ext == "vtt" || ext == "ics" || ext == "vcf" || ext == "diff"
        || ext == "patch" || ext == "graphql" || ext == "proto"
}

/// Whether an extension is one of source text (TF-1).
fn source_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_source_extension(ext@),
{
    ext == "js" || ext == "mjs" || ext == "cjs" || ext == "ts" || ext == "tsx" || ext == "jsx"
        || ext == "rs" || ext == "go" || ext == "c" || ext == "h" || ext == "cc" || ext == "cpp"
        || ext == "hpp" || ext == "cs" || ext == "java" || ext == "kt" || ext == "swift" || ext
        == "gradle"
}

/// Whether an extension is one of scripts (TF-1).
fn script_extension(ext: &str) -> (r: bool)
    ensures
        r == spec_script_extension(ext@),
{
    ext == "py" || ext == "rb" || ext == "php" || ext == "pl" || ext == "lua" || ext == "r" || ext
        == "sh" || ext == "bash" || ext == "zsh" || ext == "fish" || ext == "nu" || ext == "ps1"
        || ext == "bat" || ext == "cmd" || ext == "sql" || ext == "cmake" || ext == "nix"
}

/// What a name claims by itself (TF-1, TF-2).
fn name_claim(name: &[char]) -> (claim: TextClaim)
    ensures
        claim == spec_name_claim(name@),
{
    if let Some(at) = last_dot(name) {
        let ext = folded(name, at + 1, name.len());
        let ext = ext.as_str();
        if markdown_extension(ext) {
            TextClaim::Markdown
        } else if record_extension(ext) || page_extension(ext) || source_extension(ext)
            || script_extension(ext) {
            TextClaim::Text
        } else {
            TextClaim::Nothing
        }
    } else {
        proof {
            assert(name@.subrange(0, name@.len() as int) =~= name@);
        }
        let whole = folded(name, 0, name.len());
        let whole = whole.as_str();
        if whole == "makefile" || whole == "dockerfile" || whole == "readme" || whole == "license"
            || whole == "changelog" {
            TextClaim::Text
        } else {
            TextClaim::Nothing
        }
    }
}

/// The places of a declared type's parts (TF-3): where what it names begins,
/// where that ends, and where its parameters begin, or its end.
pub(crate) fn type_places(declared: &[char]) -> (places: (usize, usize, usize))
    ensures
        ({
            let (from, to, end) = places;
            &&& from <= to <= end <= declared@.len()
            &&& forall|k: int| 0 <= k < end ==> #[trigger] declared@[k] != ';'
            &&& end < declared@.len() ==> declared@[end as int] == ';'
            &&& forall|k: int| 0 <= k < from || to <= k < end ==> #[trigger] declared@[k] == ' '
            &&& from < to ==> declared@[from as int] != ' ' && declared@[to - 1] != ' '
        }),
{
    let mut end: usize = 0;
    while end < declared.len() && declared[end] != ';'
        invariant
            end <= declared@.len(),
            forall|k: int| 0 <= k < end ==> #[trigger] declared@[k] != ';',
        decreases declared@.len() - end,
    {
        end += 1;
    }
    let mut from: usize = 0;
    while from < end && declared[from] == ' '
        invariant
            from <= end <= declared@.len(),
            forall|k: int| 0 <= k < from ==> #[trigger] declared@[k] == ' ',
        decreases end - from,
    {
        from += 1;
    }
    let mut to = end;
    while to > from && declared[to - 1] == ' '
        invariant
            from <= to <= end <= declared@.len(),
            forall|k: int| to <= k < end ==> #[trigger] declared@[k] == ' ',
        decreases to,
    {
        to -= 1;
    }
    (from, to, end)
}

/// What a declared type claims by itself (TF-3).
fn type_claim(declared: &[char]) -> (claim: TextClaim)
    ensures
        claim == spec_type_claim(declared@),
{
    let places = type_places(declared);
    let (from, to) = (places.0, places.1);
    let named = folded(declared, from, to);
    let named = named.as_str();
    let head = folded(
        declared,
        from,
        if to - from > 5 {
            from + 5
        } else {
            to
        },
    );
    proof {
        reveal_strlit("text/");
        lemma_type_parts(declared@, from as int, to as int, places.2 as int);
        assert(head@ == "text/"@ <==> "text/"@.is_prefix_of(named@)) by {
            if to - from >= 5 {
                assert(head@ =~= named@.subrange(0, 5));
            }
        }
    }
    if named == "text/markdown" || named == "text/x-markdown" {
        TextClaim::Markdown
    } else if head.as_str() == "text/" || named == "application/json" || named
        == "application/x-ndjson" || named == "application/xml" || named == "application/toml"
        || named == "application/yaml" || named == "application/x-yaml" || named
        == "application/javascript" || named == "application/x-sh" || named == "application/sql"
        || named == "image/svg+xml" {
        TextClaim::Text
    } else {
        TextClaim::Nothing
    }
}

/// Says whether a file claims to be text. `name` is the file's name as the
/// event gives it, and `declared` the event's `info.mimetype`, or the empty
/// text where it has none.
///
/// - TF-1: a name's extension is what follows its last full stop, wherever
///   that stands, compared in any ASCII case. One on the short list of
///   Markdown is `Markdown`, and one on the list of texts `Text`.
/// - TF-2: a name without a full stop is `Text` when the whole of it is one of
///   five names, in any ASCII case.
/// - TF-3, TF-4: a name that claims nothing leaves it to the declared type:
///   without its parameters and the spaces about it, in any ASCII case,
///   `text/markdown` and `text/x-markdown` are `Markdown`, and any other that
///   begins with `text/` and ten others are `Text`, an SVG's
///   (`image/svg+xml`, D1376) among them.
/// - TF-17: the function has no precondition and never panics.
pub fn text_claim(name: &str, declared: &str) -> (claim: TextClaim)
    ensures
        claim == spec_text_claim(name@, declared@),
{
    match name_claim(characters(name).as_slice()) {
        TextClaim::Nothing => type_claim(characters(declared).as_slice()),
        TextClaim::Text => TextClaim::Text,
        TextClaim::Markdown => TextClaim::Markdown,
    }
}

/// Whether a text is one to ten small ASCII letters and digits.
spec fn spec_letters(ext: Seq<char>) -> bool {
    &&& 1 <= ext.len() <= 10
    &&& forall|k: int|
        0 <= k < ext.len() ==> {
            let c = #[trigger] ext[k];
            ('a' <= c && c <= 'z') || ('0' <= c && c <= '9')
        }
}

/// The extensions of one list are made of small letters and digits (TF-1).
proof fn lemma_record_letters(ext: Seq<char>)
    requires
        spec_record_extension(ext),
    ensures
        spec_letters(ext),
{
    if ext == "txt"@ {
        reveal_strlit("txt");
    } else if ext == "text"@ {
        reveal_strlit("text");
    } else if ext == "log"@ {
        reveal_strlit("log");
    } else if ext == "csv"@ {
        reveal_strlit("csv");
    } else if ext == "tsv"@ {
        reveal_strlit("tsv");
    } else if ext == "json"@ {
        reveal_strlit("json");
    } else if ext == "jsonl"@ {
        reveal_strlit("jsonl");
    } else if ext == "ndjson"@ {
        reveal_strlit("ndjson");
    } else if ext == "jsonc"@ {
        reveal_strlit("jsonc");
    } else if ext == "json5"@ {
        reveal_strlit("json5");
    } else if ext == "yaml"@ {
        reveal_strlit("yaml");
    } else if ext == "yml"@ {
        reveal_strlit("yml");
    } else if ext == "toml"@ {
        reveal_strlit("toml");
    } else if ext == "ini"@ {
        reveal_strlit("ini");
    } else if ext == "cfg"@ {
        reveal_strlit("cfg");
    } else if ext == "conf"@ {
        reveal_strlit("conf");
    } else if ext == "env"@ {
        reveal_strlit("env");
    } else if ext == "properties"@ {
        reveal_strlit("properties");
    } else if ext == "lock"@ {
        reveal_strlit("lock");
    }
}

/// The extensions of one list are made of small letters and digits (TF-1).
proof fn lemma_page_letters(ext: Seq<char>)
    requires
        spec_page_extension(ext),
    ensures
        spec_letters(ext),
{
    if ext == "xml"@ {
        reveal_strlit("xml");
    } else if ext == "html"@ {
        reveal_strlit("html");
    } else if ext == "htm"@ {
        reveal_strlit("htm");
    } else if ext == "svg"@ {
        reveal_strlit("svg");
    } else if ext == "css"@ {
        reveal_strlit("css");
    } else if ext == "scss"@ {
        reveal_strlit("scss");
    } else if ext == "less"@ {
        reveal_strlit("less");
    } else if ext == "vue"@ {
        reveal_strlit("vue");
    } else if ext == "tex"@ {
        reveal_strlit("tex");
    } else if ext == "rst"@ {
        reveal_strlit("rst");
    } else if ext == "adoc"@ {
        reveal_strlit("adoc");
    } else if ext == "org"@ {
        reveal_strlit("org");
    } else if ext == "srt"@ {
        reveal_strlit("srt");
    } else if ext == "vtt"@ {
        reveal_strlit("vtt");
    } else if ext == "ics"@ {
        reveal_strlit("ics");
    } else if ext == "vcf"@ {
        reveal_strlit("vcf");
    } else if ext == "diff"@ {
        reveal_strlit("diff");
    } else if ext == "patch"@ {
        reveal_strlit("patch");
    } else if ext == "graphql"@ {
        reveal_strlit("graphql");
    } else if ext == "proto"@ {
        reveal_strlit("proto");
    }
}

/// The extensions of one list are made of small letters and digits (TF-1).
proof fn lemma_source_letters(ext: Seq<char>)
    requires
        spec_source_extension(ext),
    ensures
        spec_letters(ext),
{
    if ext == "js"@ {
        reveal_strlit("js");
    } else if ext == "mjs"@ {
        reveal_strlit("mjs");
    } else if ext == "cjs"@ {
        reveal_strlit("cjs");
    } else if ext == "ts"@ {
        reveal_strlit("ts");
    } else if ext == "tsx"@ {
        reveal_strlit("tsx");
    } else if ext == "jsx"@ {
        reveal_strlit("jsx");
    } else if ext == "rs"@ {
        reveal_strlit("rs");
    } else if ext == "go"@ {
        reveal_strlit("go");
    } else if ext == "c"@ {
        reveal_strlit("c");
    } else if ext == "h"@ {
        reveal_strlit("h");
    } else if ext == "cc"@ {
        reveal_strlit("cc");
    } else if ext == "cpp"@ {
        reveal_strlit("cpp");
    } else if ext == "hpp"@ {
        reveal_strlit("hpp");
    } else if ext == "cs"@ {
        reveal_strlit("cs");
    } else if ext == "java"@ {
        reveal_strlit("java");
    } else if ext == "kt"@ {
        reveal_strlit("kt");
    } else if ext == "swift"@ {
        reveal_strlit("swift");
    } else if ext == "gradle"@ {
        reveal_strlit("gradle");
    }
}

/// The extensions of one list are made of small letters and digits (TF-1).
proof fn lemma_script_letters(ext: Seq<char>)
    requires
        spec_script_extension(ext),
    ensures
        spec_letters(ext),
{
    if ext == "py"@ {
        reveal_strlit("py");
    } else if ext == "rb"@ {
        reveal_strlit("rb");
    } else if ext == "php"@ {
        reveal_strlit("php");
    } else if ext == "pl"@ {
        reveal_strlit("pl");
    } else if ext == "lua"@ {
        reveal_strlit("lua");
    } else if ext == "r"@ {
        reveal_strlit("r");
    } else if ext == "sh"@ {
        reveal_strlit("sh");
    } else if ext == "bash"@ {
        reveal_strlit("bash");
    } else if ext == "zsh"@ {
        reveal_strlit("zsh");
    } else if ext == "fish"@ {
        reveal_strlit("fish");
    } else if ext == "nu"@ {
        reveal_strlit("nu");
    } else if ext == "ps1"@ {
        reveal_strlit("ps1");
    } else if ext == "bat"@ {
        reveal_strlit("bat");
    } else if ext == "cmd"@ {
        reveal_strlit("cmd");
    } else if ext == "sql"@ {
        reveal_strlit("sql");
    } else if ext == "cmake"@ {
        reveal_strlit("cmake");
    } else if ext == "nix"@ {
        reveal_strlit("nix");
    }
}

/// The extensions of one list are made of small letters and digits (TF-1).
proof fn lemma_markdown_letters(ext: Seq<char>)
    requires
        spec_markdown_extension(ext),
    ensures
        spec_letters(ext),
{
    if ext == "md"@ {
        reveal_strlit("md");
    } else if ext == "markdown"@ {
        reveal_strlit("markdown");
    } else if ext == "mdown"@ {
        reveal_strlit("mdown");
    } else if ext == "mkd"@ {
        reveal_strlit("mkd");
    }
}

/// The whole names are made of small letters (TF-2).
proof fn lemma_name_letters(ext: Seq<char>)
    requires
        spec_text_name(ext),
    ensures
        spec_letters(ext),
{
    if ext == "makefile"@ {
        reveal_strlit("makefile");
    } else if ext == "dockerfile"@ {
        reveal_strlit("dockerfile");
    } else if ext == "readme"@ {
        reveal_strlit("readme");
    } else if ext == "license"@ {
        reveal_strlit("license");
    } else if ext == "changelog"@ {
        reveal_strlit("changelog");
    }
}

/// The search for the last full stop, of a name put together from a stem, a full
/// stop and characters that are none, and of those characters alone (TF-1).
proof fn lemma_last_dot(stem: Seq<char>, ext: Seq<char>)
    requires
        forall|k: int| 0 <= k < ext.len() ==> #[trigger] ext[k] != '.',
    ensures
        spec_last_dot((stem + seq!['.']) + ext) == Some(stem.len() as int),
        spec_last_dot(ext) is None,
    decreases ext.len(),
{
    let name = (stem + seq!['.']) + ext;
    if ext.len() > 0 {
        assert(name.drop_last() =~= (stem + seq!['.']) + ext.drop_last());
        lemma_last_dot(stem, ext.drop_last());
    }
}

/// Folding keeps the last full stop where it is.
proof fn lemma_last_dot_of_folded(name: Seq<char>)
    ensures
        spec_last_dot(spec_folded(name)) == spec_last_dot(name),
        spec_last_dot(name) matches Some(at) ==> 0 <= at < name.len(),
    decreases name.len(),
{
    if name.len() > 0 {
        assert(spec_folded(name).drop_last() =~= spec_folded(name.drop_last()));
        lemma_last_dot_of_folded(name.drop_last());
    }
}

/// A folded text folds to itself.
proof fn lemma_folded_again(text: Seq<char>)
    ensures
        spec_folded(spec_folded(text)) == spec_folded(text),
{
}

/// Folding a type and taking its parameters off may change places.
proof fn lemma_before_parameters_of_folded(declared: Seq<char>)
    ensures
        spec_before_parameters(spec_folded(declared)) == spec_folded(
            spec_before_parameters(declared),
        ),
    decreases declared.len(),
{
    if declared.len() > 0 && declared[0] != ';' {
        let rest = declared.drop_first();
        lemma_before_parameters_of_folded(rest);
        assert(spec_folded(declared).drop_first() =~= spec_folded(rest));
    }
}

/// Folding a text and taking its first spaces off may change places.
proof fn lemma_first_spaces_of_folded(text: Seq<char>)
    ensures
        spec_without_first_spaces(spec_folded(text)) == spec_folded(
            spec_without_first_spaces(text),
        ),
    decreases text.len(),
{
    if text.len() > 0 && text[0] == ' ' {
        lemma_first_spaces_of_folded(text.drop_first());
        assert(spec_folded(text).drop_first() =~= spec_folded(text.drop_first()));
    }
}

/// Folding a text and taking its last spaces off may change places.
proof fn lemma_last_spaces_of_folded(text: Seq<char>)
    ensures
        spec_without_last_spaces(spec_folded(text)) == spec_folded(spec_without_last_spaces(text)),
    decreases text.len(),
{
    if text.len() > 0 && text.last() == ' ' {
        lemma_last_spaces_of_folded(text.drop_last());
        assert(spec_folded(text).drop_last() =~= spec_folded(text.drop_last()));
    }
}

/// A type without its parameters is what stands before `end`, its first
/// semicolon or its end.
proof fn lemma_before_parameters(declared: Seq<char>, end: int)
    requires
        0 <= end <= declared.len(),
        forall|k: int| 0 <= k < end ==> #[trigger] declared[k] != ';',
        end < declared.len() ==> declared[end] == ';',
    ensures
        spec_before_parameters(declared) == declared.subrange(0, end),
    decreases end,
{
    if end > 0 {
        let rest = declared.drop_first();
        lemma_before_parameters(rest, end - 1);
    }
}

/// Spaces before a text are taken off with those it begins with.
proof fn lemma_spaces_before(spaces: Seq<char>, text: Seq<char>)
    requires
        forall|k: int| 0 <= k < spaces.len() ==> #[trigger] spaces[k] == ' ',
    ensures
        spec_without_first_spaces(spaces + text) == spec_without_first_spaces(text),
    decreases spaces.len(),
{
    if spaces.len() > 0 {
        assert((spaces + text).drop_first() =~= spaces.drop_first() + text);
        lemma_spaces_before(spaces.drop_first(), text);
    }
}

/// Spaces after a text are taken off with those it ends in.
proof fn lemma_spaces_after(text: Seq<char>, spaces: Seq<char>)
    requires
        forall|k: int| 0 <= k < spaces.len() ==> #[trigger] spaces[k] == ' ',
    ensures
        spec_without_last_spaces(text + spaces) == spec_without_last_spaces(text),
    decreases spaces.len(),
{
    if spaces.len() > 0 {
        assert((text + spaces).drop_last() =~= text + spaces.drop_last());
        lemma_spaces_after(text, spaces.drop_last());
    }
}

/// The same of a text that is trimmed at both ends, spaces alone included.
proof fn lemma_spaces_after_trimmed(text: Seq<char>, spaces: Seq<char>)
    requires
        forall|k: int| 0 <= k < spaces.len() ==> #[trigger] spaces[k] == ' ',
    ensures
        spec_without_last_spaces(spec_without_first_spaces(text + spaces))
            == spec_without_last_spaces(spec_without_first_spaces(text)),
    decreases text.len(),
{
    if text.len() == 0 {
        lemma_spaces_before(spaces, text);
    } else if text[0] == ' ' {
        assert((text + spaces).drop_first() =~= text.drop_first() + spaces);
        lemma_spaces_after_trimmed(text.drop_first(), spaces);
    } else {
        lemma_spaces_after(text, spaces);
    }
}

/// What a declared type names, by the places of its parts: spaces up to `from`
/// and from `to` on up to `end`, where its parameters begin.
pub(crate) proof fn lemma_type_parts(declared: Seq<char>, from: int, to: int, end: int)
    requires
        0 <= from <= to <= end <= declared.len(),
        forall|k: int| 0 <= k < end ==> #[trigger] declared[k] != ';',
        end < declared.len() ==> declared[end] == ';',
        forall|k: int| 0 <= k < from || to <= k < end ==> #[trigger] declared[k] == ' ',
        from < to ==> declared[from] != ' ' && declared[to - 1] != ' ',
    ensures
        spec_without_last_spaces(spec_without_first_spaces(spec_before_parameters(declared)))
            == declared.subrange(from, to),
{
    let before = declared.subrange(0, from);
    let named = declared.subrange(from, to);
    let after = declared.subrange(to, end);
    lemma_before_parameters(declared, end);
    assert(declared.subrange(0, end) =~= before + (named + after));
    lemma_spaces_before(before, named + after);
    lemma_spaces_after_trimmed(named, after);
}

/// What a type claims by what it names, in small letters.
spec fn spec_named_claim(named: Seq<char>) -> TextClaim {
    if named == "text/markdown"@ || named == "text/x-markdown"@ {
        TextClaim::Markdown
    } else if "text/"@.is_prefix_of(named) || spec_text_application(named) {
        TextClaim::Text
    } else {
        TextClaim::Nothing
    }
}

/// What a name claims by its extension, in small letters.
spec fn spec_extension_claim(ext: Seq<char>) -> TextClaim {
    if spec_markdown_extension(ext) {
        TextClaim::Markdown
    } else if spec_text_extension(ext) {
        TextClaim::Text
    } else {
        TextClaim::Nothing
    }
}

/// What a name claims by the place of its last full stop.
proof fn lemma_name_parts(name: Seq<char>, at: int, ext: Seq<char>)
    requires
        0 <= at < name.len(),
        name[at] == '.',
        ext.len() == name.len() - at - 1,
        forall|k: int|
            0 <= k < ext.len() ==> name[at + 1 + k] != '.' && #[trigger] ext[k] == spec_small(
                name[at + 1 + k],
            ),
    ensures
        spec_name_claim(name) == spec_extension_claim(ext),
{
    let tail = name.subrange(at + 1, name.len() as int);
    assert forall|k: int| 0 <= k < tail.len() implies #[trigger] tail[k] != '.' by {
        assert(ext[k] == spec_small(name[at + 1 + k]));
    }
    lemma_last_dot(name.subrange(0, at), tail);
    assert(name =~= (name.subrange(0, at) + seq!['.']) + tail);
    assert(spec_folded(tail) =~= ext);
}

/// What a name without a full stop claims.
proof fn lemma_whole_name(name: Seq<char>, whole: Seq<char>)
    requires
        whole.len() == name.len(),
        forall|k: int|
            0 <= k < whole.len() ==> name[k] != '.' && #[trigger] whole[k] == spec_small(name[k]),
    ensures
        spec_name_claim(name) == if spec_text_name(whole) {
            TextClaim::Text
        } else {
            TextClaim::Nothing
        },
{
    assert forall|k: int| 0 <= k < name.len() implies #[trigger] name[k] != '.' by {
        assert(whole[k] == spec_small(name[k]));
    }
    lemma_last_dot(name, name);
    assert(spec_folded(name) =~= whole);
}

/// What a declared type claims, by the places of its parts and what it names in
/// small letters.
proof fn lemma_type_named(declared: Seq<char>, from: int, to: int, end: int, named: Seq<char>)
    requires
        0 <= from <= to <= end <= declared.len(),
        forall|k: int| 0 <= k < end ==> #[trigger] declared[k] != ';',
        end < declared.len() ==> declared[end] == ';',
        forall|k: int| 0 <= k < from || to <= k < end ==> #[trigger] declared[k] == ' ',
        from < to ==> declared[from] != ' ' && declared[to - 1] != ' ',
        named.len() == to - from,
        forall|k: int|
            0 <= k < named.len() ==> #[trigger] named[k] == spec_small(declared[from + k]),
    ensures
        spec_type_claim(declared) == spec_named_claim(named),
{
    lemma_type_parts(declared, from, to, end);
    assert(spec_folded(declared.subrange(from, to)) =~= named);
}

/// TF-1, TF-2 in values: what each name of `lemma_tf4_claims_in_values` claims
/// by itself.
proof fn lemma_names_in_values()
    ensures
        spec_name_claim("notes.md"@) == TextClaim::Markdown,
        spec_name_claim("NOTES.Md"@) == TextClaim::Markdown,
        spec_name_claim("a.tar.md"@) == TextClaim::Markdown,
        spec_name_claim("main.rs"@) == TextClaim::Text,
        spec_name_claim("Log.TXT"@) == TextClaim::Text,
        spec_name_claim("page.html"@) == TextClaim::Text,
        spec_name_claim(".env"@) == TextClaim::Text,
        spec_name_claim(".gitignore"@) == TextClaim::Nothing,
        spec_name_claim("Makefile"@) == TextClaim::Text,
        spec_name_claim("README"@) == TextClaim::Text,
        spec_name_claim("Makefile.am"@) == TextClaim::Nothing,
        spec_name_claim("readme.doc"@) == TextClaim::Nothing,
        spec_name_claim("txt"@) == TextClaim::Nothing,
        spec_name_claim("md"@) == TextClaim::Nothing,
        spec_name_claim("notes.txt "@) == TextClaim::Nothing,
        spec_name_claim("notes.txt."@) == TextClaim::Nothing,
        spec_name_claim("photo.png"@) == TextClaim::Nothing,
        spec_name_claim("report"@) == TextClaim::Nothing,
        spec_name_claim(""@) == TextClaim::Nothing,
{
    reveal_strlit("notes.md");
    reveal_strlit("md");
    lemma_name_parts("notes.md"@, 5, "md"@);
    reveal_strlit("NOTES.Md");
    reveal_strlit("md");
    lemma_name_parts("NOTES.Md"@, 5, "md"@);
    reveal_strlit("a.tar.md");
    reveal_strlit("md");
    lemma_name_parts("a.tar.md"@, 5, "md"@);
    reveal_strlit("main.rs");
    reveal_strlit("rs");
    lemma_name_parts("main.rs"@, 4, "rs"@);
    reveal_strlit("Log.TXT");
    reveal_strlit("txt");
    lemma_name_parts("Log.TXT"@, 3, "txt"@);
    reveal_strlit("page.html");
    reveal_strlit("html");
    lemma_name_parts("page.html"@, 4, "html"@);
    reveal_strlit(".env");
    reveal_strlit("env");
    lemma_name_parts(".env"@, 0, "env"@);
    reveal_strlit(".gitignore");
    reveal_strlit("gitignore");
    lemma_name_parts(".gitignore"@, 0, "gitignore"@);
    reveal_strlit("Makefile");
    reveal_strlit("makefile");
    lemma_whole_name("Makefile"@, "makefile"@);
    reveal_strlit("README");
    reveal_strlit("readme");
    lemma_whole_name("README"@, "readme"@);
    reveal_strlit("Makefile.am");
    reveal_strlit("am");
    lemma_name_parts("Makefile.am"@, 8, "am"@);
    reveal_strlit("readme.doc");
    reveal_strlit("doc");
    lemma_name_parts("readme.doc"@, 6, "doc"@);
    reveal_strlit("txt");
    lemma_whole_name("txt"@, "txt"@);
    reveal_strlit("md");
    lemma_whole_name("md"@, "md"@);
    reveal_strlit("notes.txt ");
    reveal_strlit("txt ");
    lemma_name_parts("notes.txt "@, 5, "txt "@);
    reveal_strlit("notes.txt.");
    reveal_strlit("");
    lemma_name_parts("notes.txt."@, 9, ""@);
    reveal_strlit("photo.png");
    reveal_strlit("png");
    lemma_name_parts("photo.png"@, 5, "png"@);
    reveal_strlit("report");
    lemma_whole_name("report"@, "report"@);
    reveal_strlit("");
    lemma_whole_name(""@, ""@);
}

/// TF-3 in values, part 1 of 4: what each declared type of
/// `lemma_tf4_claims_in_values` claims by itself.
proof fn lemma_types_in_values_1()
    ensures
        spec_type_claim(""@) == TextClaim::Nothing,
        spec_type_claim("image/png"@) == TextClaim::Nothing,
        spec_type_claim("text/plain"@) == TextClaim::Text,
        spec_type_claim("Text/Markdown; charset=utf-8"@) == TextClaim::Markdown,
        spec_type_claim(" text/x-markdown ;variant=GFM"@) == TextClaim::Markdown,
        spec_type_claim("text/markdownish"@) == TextClaim::Text,
        spec_type_claim("text/html;charset=utf-8"@) == TextClaim::Text,
        spec_type_claim("text/"@) == TextClaim::Text,
{
    reveal_strlit("text/");
    reveal_strlit("");
    lemma_type_named(""@, 0, 0, 0, ""@);
    reveal_strlit("image/png");
    lemma_type_named("image/png"@, 0, 9, 9, "image/png"@);
    assert("image/png"@.subrange(0, 5)[0] != "text/"@[0]);
    reveal_strlit("text/plain");
    lemma_type_named("text/plain"@, 0, 10, 10, "text/plain"@);
    reveal_strlit("Text/Markdown; charset=utf-8");
    reveal_strlit("text/markdown");
    lemma_type_named("Text/Markdown; charset=utf-8"@, 0, 13, 13, "text/markdown"@);
    reveal_strlit(" text/x-markdown ;variant=GFM");
    reveal_strlit("text/x-markdown");
    lemma_type_named(" text/x-markdown ;variant=GFM"@, 1, 16, 17, "text/x-markdown"@);
    reveal_strlit("text/markdownish");
    lemma_type_named("text/markdownish"@, 0, 16, 16, "text/markdownish"@);
    reveal_strlit("text/html;charset=utf-8");
    reveal_strlit("text/html");
    lemma_type_named("text/html;charset=utf-8"@, 0, 9, 9, "text/html"@);
    reveal_strlit("text/");
    lemma_type_named("text/"@, 0, 5, 5, "text/"@);
}

/// TF-3 in values, part 2 of 4: what each declared type of
/// `lemma_tf4_claims_in_values` claims by itself.
proof fn lemma_types_in_values_2()
    ensures
        spec_type_claim("text"@) == TextClaim::Nothing,
        spec_type_claim("textual/plain"@) == TextClaim::Nothing,
        spec_type_claim("; text/plain"@) == TextClaim::Nothing,
        spec_type_claim("image/svg+xml"@) == TextClaim::Text,
        spec_type_claim(" Image/SVG+xml ;a=b"@) == TextClaim::Text,
        spec_type_claim("image/svg"@) == TextClaim::Nothing,
        spec_type_claim("application/JSON"@) == TextClaim::Text,
        spec_type_claim("application/x-ndjson"@) == TextClaim::Text,
        spec_type_claim("application/xml"@) == TextClaim::Text,
        spec_type_claim("application/toml"@) == TextClaim::Text,
{
    reveal_strlit("text/");
    reveal_strlit("text");
    lemma_type_named("text"@, 0, 4, 4, "text"@);
    reveal_strlit("textual/plain");
    lemma_type_named("textual/plain"@, 0, 13, 13, "textual/plain"@);
    assert("textual/plain"@.subrange(0, 5)[4] != "text/"@[4]);
    reveal_strlit("; text/plain");
    reveal_strlit("");
    lemma_type_named("; text/plain"@, 0, 0, 0, ""@);
    reveal_strlit("image/svg+xml");
    lemma_type_named("image/svg+xml"@, 0, 13, 13, "image/svg+xml"@);
    reveal_strlit(" Image/SVG+xml ;a=b");
    lemma_type_named(" Image/SVG+xml ;a=b"@, 1, 14, 15, "image/svg+xml"@);
    reveal_strlit("image/svg");
    lemma_type_named("image/svg"@, 0, 9, 9, "image/svg"@);
    assert("image/svg"@.subrange(0, 5)[0] != "text/"@[0]);
    reveal_strlit("application/JSON");
    reveal_strlit("application/json");
    lemma_type_named("application/JSON"@, 0, 16, 16, "application/json"@);
    reveal_strlit("application/x-ndjson");
    lemma_type_named("application/x-ndjson"@, 0, 20, 20, "application/x-ndjson"@);
    reveal_strlit("application/xml");
    lemma_type_named("application/xml"@, 0, 15, 15, "application/xml"@);
    reveal_strlit("application/toml");
    lemma_type_named("application/toml"@, 0, 16, 16, "application/toml"@);
}

/// TF-3 in values, part 3 of 4: what each declared type of
/// `lemma_tf4_claims_in_values` claims by itself.
proof fn lemma_types_in_values_3()
    ensures
        spec_type_claim("application/yaml"@) == TextClaim::Text,
        spec_type_claim("application/x-yaml"@) == TextClaim::Text,
        spec_type_claim("application/javascript"@) == TextClaim::Text,
        spec_type_claim("application/x-sh"@) == TextClaim::Text,
        spec_type_claim("application/sql; charset=utf-8"@) == TextClaim::Text,
        spec_type_claim("application/jsonp"@) == TextClaim::Nothing,
        spec_type_claim("application/xhtml+xml"@) == TextClaim::Nothing,
        spec_type_claim("application/pdf"@) == TextClaim::Nothing,
{
    reveal_strlit("text/");
    reveal_strlit("application/yaml");
    lemma_type_named("application/yaml"@, 0, 16, 16, "application/yaml"@);
    reveal_strlit("application/x-yaml");
    lemma_type_named("application/x-yaml"@, 0, 18, 18, "application/x-yaml"@);
    reveal_strlit("application/javascript");
    lemma_type_named("application/javascript"@, 0, 22, 22, "application/javascript"@);
    reveal_strlit("application/x-sh");
    lemma_type_named("application/x-sh"@, 0, 16, 16, "application/x-sh"@);
    reveal_strlit("application/sql; charset=utf-8");
    reveal_strlit("application/sql");
    lemma_type_named("application/sql; charset=utf-8"@, 0, 15, 15, "application/sql"@);
    reveal_strlit("application/jsonp");
    lemma_type_named("application/jsonp"@, 0, 17, 17, "application/jsonp"@);
    assert("application/jsonp"@.subrange(0, 5)[0] != "text/"@[0]);
    reveal_strlit("application/xhtml+xml");
    lemma_type_named("application/xhtml+xml"@, 0, 21, 21, "application/xhtml+xml"@);
    assert("application/xhtml+xml"@.subrange(0, 5)[0] != "text/"@[0]);
    reveal_strlit("application/pdf");
    lemma_type_named("application/pdf"@, 0, 15, 15, "application/pdf"@);
    assert("application/pdf"@.subrange(0, 5)[0] != "text/"@[0]);
}

/// TF-3 in values, part 4 of 4: what each declared type of
/// `lemma_tf4_claims_in_values` claims by itself.
proof fn lemma_types_in_values_4()
    ensures
        spec_type_claim("application/octet-stream"@) == TextClaim::Nothing,
{
    reveal_strlit("text/");
    reveal_strlit("application/octet-stream");
    lemma_type_named("application/octet-stream"@, 0, 24, 24, "application/octet-stream"@);
    assert("application/octet-stream"@.subrange(0, 5)[0] != "text/"@[0]);
}

/// TF-1. The first list of texts, letter by letter.
pub proof fn lemma_tf1_records_in_values()
    ensures
        spec_text_extension(seq!['t', 'x', 't']),
        spec_text_extension(seq!['t', 'e', 'x', 't']),
        spec_text_extension(seq!['l', 'o', 'g']),
        spec_text_extension(seq!['c', 's', 'v']),
        spec_text_extension(seq!['t', 's', 'v']),
        spec_text_extension(seq!['j', 's', 'o', 'n']),
        spec_text_extension(seq!['j', 's', 'o', 'n', 'l']),
        spec_text_extension(seq!['n', 'd', 'j', 's', 'o', 'n']),
        spec_text_extension(seq!['j', 's', 'o', 'n', 'c']),
        spec_text_extension(seq!['j', 's', 'o', 'n', '5']),
        spec_text_extension(seq!['y', 'a', 'm', 'l']),
        spec_text_extension(seq!['y', 'm', 'l']),
        spec_text_extension(seq!['t', 'o', 'm', 'l']),
        spec_text_extension(seq!['i', 'n', 'i']),
        spec_text_extension(seq!['c', 'f', 'g']),
        spec_text_extension(seq!['c', 'o', 'n', 'f']),
        spec_text_extension(seq!['e', 'n', 'v']),
        spec_text_extension(seq!['p', 'r', 'o', 'p', 'e', 'r', 't', 'i', 'e', 's']),
        spec_text_extension(seq!['l', 'o', 'c', 'k']),
{
    reveal_strlit("txt");
    assert(seq!['t', 'x', 't'] =~= "txt"@);
    reveal_strlit("text");
    assert(seq!['t', 'e', 'x', 't'] =~= "text"@);
    reveal_strlit("log");
    assert(seq!['l', 'o', 'g'] =~= "log"@);
    reveal_strlit("csv");
    assert(seq!['c', 's', 'v'] =~= "csv"@);
    reveal_strlit("tsv");
    assert(seq!['t', 's', 'v'] =~= "tsv"@);
    reveal_strlit("json");
    assert(seq!['j', 's', 'o', 'n'] =~= "json"@);
    reveal_strlit("jsonl");
    assert(seq!['j', 's', 'o', 'n', 'l'] =~= "jsonl"@);
    reveal_strlit("ndjson");
    assert(seq!['n', 'd', 'j', 's', 'o', 'n'] =~= "ndjson"@);
    reveal_strlit("jsonc");
    assert(seq!['j', 's', 'o', 'n', 'c'] =~= "jsonc"@);
    reveal_strlit("json5");
    assert(seq!['j', 's', 'o', 'n', '5'] =~= "json5"@);
    reveal_strlit("yaml");
    assert(seq!['y', 'a', 'm', 'l'] =~= "yaml"@);
    reveal_strlit("yml");
    assert(seq!['y', 'm', 'l'] =~= "yml"@);
    reveal_strlit("toml");
    assert(seq!['t', 'o', 'm', 'l'] =~= "toml"@);
    reveal_strlit("ini");
    assert(seq!['i', 'n', 'i'] =~= "ini"@);
    reveal_strlit("cfg");
    assert(seq!['c', 'f', 'g'] =~= "cfg"@);
    reveal_strlit("conf");
    assert(seq!['c', 'o', 'n', 'f'] =~= "conf"@);
    reveal_strlit("env");
    assert(seq!['e', 'n', 'v'] =~= "env"@);
    reveal_strlit("properties");
    assert(seq!['p', 'r', 'o', 'p', 'e', 'r', 't', 'i', 'e', 's'] =~= "properties"@);
    reveal_strlit("lock");
    assert(seq!['l', 'o', 'c', 'k'] =~= "lock"@);
}

/// TF-1. The second list of texts, letter by letter.
pub proof fn lemma_tf1_pages_in_values()
    ensures
        spec_text_extension(seq!['x', 'm', 'l']),
        spec_text_extension(seq!['h', 't', 'm', 'l']),
        spec_text_extension(seq!['h', 't', 'm']),
        spec_text_extension(seq!['s', 'v', 'g']),
        spec_text_extension(seq!['c', 's', 's']),
        spec_text_extension(seq!['s', 'c', 's', 's']),
        spec_text_extension(seq!['l', 'e', 's', 's']),
        spec_text_extension(seq!['v', 'u', 'e']),
        spec_text_extension(seq!['t', 'e', 'x']),
        spec_text_extension(seq!['r', 's', 't']),
        spec_text_extension(seq!['a', 'd', 'o', 'c']),
        spec_text_extension(seq!['o', 'r', 'g']),
        spec_text_extension(seq!['s', 'r', 't']),
        spec_text_extension(seq!['v', 't', 't']),
        spec_text_extension(seq!['i', 'c', 's']),
        spec_text_extension(seq!['v', 'c', 'f']),
        spec_text_extension(seq!['d', 'i', 'f', 'f']),
        spec_text_extension(seq!['p', 'a', 't', 'c', 'h']),
        spec_text_extension(seq!['g', 'r', 'a', 'p', 'h', 'q', 'l']),
        spec_text_extension(seq!['p', 'r', 'o', 't', 'o']),
{
    reveal_strlit("xml");
    assert(seq!['x', 'm', 'l'] =~= "xml"@);
    reveal_strlit("html");
    assert(seq!['h', 't', 'm', 'l'] =~= "html"@);
    reveal_strlit("htm");
    assert(seq!['h', 't', 'm'] =~= "htm"@);
    reveal_strlit("svg");
    assert(seq!['s', 'v', 'g'] =~= "svg"@);
    reveal_strlit("css");
    assert(seq!['c', 's', 's'] =~= "css"@);
    reveal_strlit("scss");
    assert(seq!['s', 'c', 's', 's'] =~= "scss"@);
    reveal_strlit("less");
    assert(seq!['l', 'e', 's', 's'] =~= "less"@);
    reveal_strlit("vue");
    assert(seq!['v', 'u', 'e'] =~= "vue"@);
    reveal_strlit("tex");
    assert(seq!['t', 'e', 'x'] =~= "tex"@);
    reveal_strlit("rst");
    assert(seq!['r', 's', 't'] =~= "rst"@);
    reveal_strlit("adoc");
    assert(seq!['a', 'd', 'o', 'c'] =~= "adoc"@);
    reveal_strlit("org");
    assert(seq!['o', 'r', 'g'] =~= "org"@);
    reveal_strlit("srt");
    assert(seq!['s', 'r', 't'] =~= "srt"@);
    reveal_strlit("vtt");
    assert(seq!['v', 't', 't'] =~= "vtt"@);
    reveal_strlit("ics");
    assert(seq!['i', 'c', 's'] =~= "ics"@);
    reveal_strlit("vcf");
    assert(seq!['v', 'c', 'f'] =~= "vcf"@);
    reveal_strlit("diff");
    assert(seq!['d', 'i', 'f', 'f'] =~= "diff"@);
    reveal_strlit("patch");
    assert(seq!['p', 'a', 't', 'c', 'h'] =~= "patch"@);
    reveal_strlit("graphql");
    assert(seq!['g', 'r', 'a', 'p', 'h', 'q', 'l'] =~= "graphql"@);
    reveal_strlit("proto");
    assert(seq!['p', 'r', 'o', 't', 'o'] =~= "proto"@);
}

/// TF-1. The third list of texts, letter by letter.
pub proof fn lemma_tf1_sources_in_values()
    ensures
        spec_text_extension(seq!['j', 's']),
        spec_text_extension(seq!['m', 'j', 's']),
        spec_text_extension(seq!['c', 'j', 's']),
        spec_text_extension(seq!['t', 's']),
        spec_text_extension(seq!['t', 's', 'x']),
        spec_text_extension(seq!['j', 's', 'x']),
        spec_text_extension(seq!['r', 's']),
        spec_text_extension(seq!['g', 'o']),
        spec_text_extension(seq!['c']),
        spec_text_extension(seq!['h']),
        spec_text_extension(seq!['c', 'c']),
        spec_text_extension(seq!['c', 'p', 'p']),
        spec_text_extension(seq!['h', 'p', 'p']),
        spec_text_extension(seq!['c', 's']),
        spec_text_extension(seq!['j', 'a', 'v', 'a']),
        spec_text_extension(seq!['k', 't']),
        spec_text_extension(seq!['s', 'w', 'i', 'f', 't']),
        spec_text_extension(seq!['g', 'r', 'a', 'd', 'l', 'e']),
{
    reveal_strlit("js");
    assert(seq!['j', 's'] =~= "js"@);
    reveal_strlit("mjs");
    assert(seq!['m', 'j', 's'] =~= "mjs"@);
    reveal_strlit("cjs");
    assert(seq!['c', 'j', 's'] =~= "cjs"@);
    reveal_strlit("ts");
    assert(seq!['t', 's'] =~= "ts"@);
    reveal_strlit("tsx");
    assert(seq!['t', 's', 'x'] =~= "tsx"@);
    reveal_strlit("jsx");
    assert(seq!['j', 's', 'x'] =~= "jsx"@);
    reveal_strlit("rs");
    assert(seq!['r', 's'] =~= "rs"@);
    reveal_strlit("go");
    assert(seq!['g', 'o'] =~= "go"@);
    reveal_strlit("c");
    assert(seq!['c'] =~= "c"@);
    reveal_strlit("h");
    assert(seq!['h'] =~= "h"@);
    reveal_strlit("cc");
    assert(seq!['c', 'c'] =~= "cc"@);
    reveal_strlit("cpp");
    assert(seq!['c', 'p', 'p'] =~= "cpp"@);
    reveal_strlit("hpp");
    assert(seq!['h', 'p', 'p'] =~= "hpp"@);
    reveal_strlit("cs");
    assert(seq!['c', 's'] =~= "cs"@);
    reveal_strlit("java");
    assert(seq!['j', 'a', 'v', 'a'] =~= "java"@);
    reveal_strlit("kt");
    assert(seq!['k', 't'] =~= "kt"@);
    reveal_strlit("swift");
    assert(seq!['s', 'w', 'i', 'f', 't'] =~= "swift"@);
    reveal_strlit("gradle");
    assert(seq!['g', 'r', 'a', 'd', 'l', 'e'] =~= "gradle"@);
}

/// TF-1. The fourth list of texts, letter by letter.
pub proof fn lemma_tf1_scripts_in_values()
    ensures
        spec_text_extension(seq!['p', 'y']),
        spec_text_extension(seq!['r', 'b']),
        spec_text_extension(seq!['p', 'h', 'p']),
        spec_text_extension(seq!['p', 'l']),
        spec_text_extension(seq!['l', 'u', 'a']),
        spec_text_extension(seq!['r']),
        spec_text_extension(seq!['s', 'h']),
        spec_text_extension(seq!['b', 'a', 's', 'h']),
        spec_text_extension(seq!['z', 's', 'h']),
        spec_text_extension(seq!['f', 'i', 's', 'h']),
        spec_text_extension(seq!['n', 'u']),
        spec_text_extension(seq!['p', 's', '1']),
        spec_text_extension(seq!['b', 'a', 't']),
        spec_text_extension(seq!['c', 'm', 'd']),
        spec_text_extension(seq!['s', 'q', 'l']),
        spec_text_extension(seq!['c', 'm', 'a', 'k', 'e']),
        spec_text_extension(seq!['n', 'i', 'x']),
{
    reveal_strlit("py");
    assert(seq!['p', 'y'] =~= "py"@);
    reveal_strlit("rb");
    assert(seq!['r', 'b'] =~= "rb"@);
    reveal_strlit("php");
    assert(seq!['p', 'h', 'p'] =~= "php"@);
    reveal_strlit("pl");
    assert(seq!['p', 'l'] =~= "pl"@);
    reveal_strlit("lua");
    assert(seq!['l', 'u', 'a'] =~= "lua"@);
    reveal_strlit("r");
    assert(seq!['r'] =~= "r"@);
    reveal_strlit("sh");
    assert(seq!['s', 'h'] =~= "sh"@);
    reveal_strlit("bash");
    assert(seq!['b', 'a', 's', 'h'] =~= "bash"@);
    reveal_strlit("zsh");
    assert(seq!['z', 's', 'h'] =~= "zsh"@);
    reveal_strlit("fish");
    assert(seq!['f', 'i', 's', 'h'] =~= "fish"@);
    reveal_strlit("nu");
    assert(seq!['n', 'u'] =~= "nu"@);
    reveal_strlit("ps1");
    assert(seq!['p', 's', '1'] =~= "ps1"@);
    reveal_strlit("bat");
    assert(seq!['b', 'a', 't'] =~= "bat"@);
    reveal_strlit("cmd");
    assert(seq!['c', 'm', 'd'] =~= "cmd"@);
    reveal_strlit("sql");
    assert(seq!['s', 'q', 'l'] =~= "sql"@);
    reveal_strlit("cmake");
    assert(seq!['c', 'm', 'a', 'k', 'e'] =~= "cmake"@);
    reveal_strlit("nix");
    assert(seq!['n', 'i', 'x'] =~= "nix"@);
}

/// TF-1, TF-2. Markdown's extensions and the whole names, letter by letter,
/// and what is on neither list: archives, programs, documents, media, keys
/// and near misses, a capital that was not folded, and no letter at all.
pub proof fn lemma_tf1_the_other_lists_in_values()
    ensures
        spec_markdown_extension(seq!['m', 'd']),
        spec_markdown_extension(seq!['m', 'a', 'r', 'k', 'd', 'o', 'w', 'n']),
        spec_markdown_extension(seq!['m', 'd', 'o', 'w', 'n']),
        spec_markdown_extension(seq!['m', 'k', 'd']),
        spec_text_name(seq!['m', 'a', 'k', 'e', 'f', 'i', 'l', 'e']),
        spec_text_name(seq!['d', 'o', 'c', 'k', 'e', 'r', 'f', 'i', 'l', 'e']),
        spec_text_name(seq!['r', 'e', 'a', 'd', 'm', 'e']),
        spec_text_name(seq!['l', 'i', 'c', 'e', 'n', 's', 'e']),
        spec_text_name(seq!['c', 'h', 'a', 'n', 'g', 'e', 'l', 'o', 'g']),
        !spec_text_extension(seq!['p', 'd', 'f']) && !spec_markdown_extension(seq!['p', 'd', 'f']),
        !spec_text_extension(seq!['d', 'o', 'c']) && !spec_markdown_extension(seq!['d', 'o', 'c']),
        !spec_text_extension(seq!['d', 'o', 'c', 'x']) && !spec_markdown_extension(
            seq!['d', 'o', 'c', 'x'],
        ),
        !spec_text_extension(seq!['o', 'd', 't']) && !spec_markdown_extension(seq!['o', 'd', 't']),
        !spec_text_extension(seq!['r', 't', 'f']) && !spec_markdown_extension(seq!['r', 't', 'f']),
        !spec_text_extension(seq!['e', 'p', 'u', 'b']) && !spec_markdown_extension(
            seq!['e', 'p', 'u', 'b'],
        ),
        !spec_text_extension(seq!['e', 'x', 'e']) && !spec_markdown_extension(seq!['e', 'x', 'e']),
        !spec_text_extension(seq!['d', 'l', 'l']) && !spec_markdown_extension(seq!['d', 'l', 'l']),
        !spec_text_extension(seq!['s', 'o']) && !spec_markdown_extension(seq!['s', 'o']),
        !spec_text_extension(seq!['b', 'i', 'n']) && !spec_markdown_extension(seq!['b', 'i', 'n']),
        !spec_text_extension(seq!['z', 'i', 'p']) && !spec_markdown_extension(seq!['z', 'i', 'p']),
        !spec_text_extension(seq!['g', 'z']) && !spec_markdown_extension(seq!['g', 'z']),
        !spec_text_extension(seq!['p', 'n', 'g']) && !spec_markdown_extension(seq!['p', 'n', 'g']),
        !spec_text_extension(seq!['j', 'p', 'g']) && !spec_markdown_extension(seq!['j', 'p', 'g']),
        !spec_text_extension(seq!['g', 'i', 'f']) && !spec_markdown_extension(seq!['g', 'i', 'f']),
        !spec_text_extension(seq!['m', 'p', '3']) && !spec_markdown_extension(seq!['m', 'p', '3']),
        !spec_text_extension(seq!['m', 'p', '4']) && !spec_markdown_extension(seq!['m', 'p', '4']),
        !spec_text_extension(seq!['m', 'k', 'v']) && !spec_markdown_extension(seq!['m', 'k', 'v']),
        !spec_text_extension(seq!['i', 'c', 's', '2']) && !spec_markdown_extension(
            seq!['i', 'c', 's', '2'],
        ),
        !spec_text_extension(seq!['t', 'e', 'x', 't', 's']) && !spec_markdown_extension(
            seq!['t', 'e', 'x', 't', 's'],
        ),
        !spec_text_extension(seq!['t', 'x']) && !spec_markdown_extension(seq!['t', 'x']),
        !spec_text_extension(seq!['t', 'x', 't', 'x']) && !spec_markdown_extension(
            seq!['t', 'x', 't', 'x'],
        ),
        !spec_text_extension(seq!['k', 'e', 'y']) && !spec_markdown_extension(seq!['k', 'e', 'y']),
        !spec_text_extension(seq!['p', 'e', 'm']) && !spec_markdown_extension(seq!['p', 'e', 'm']),
        !spec_text_extension(seq!['T', 'X', 'T']),
        !spec_markdown_extension(seq!['M', 'D']),
        !spec_text_extension(Seq::<char>::empty()),
        !spec_markdown_extension(Seq::<char>::empty()),
        !spec_text_name(Seq::<char>::empty()),
{
    reveal_strlit("md");
    assert(seq!['m', 'd'] =~= "md"@);
    reveal_strlit("markdown");
    assert(seq!['m', 'a', 'r', 'k', 'd', 'o', 'w', 'n'] =~= "markdown"@);
    reveal_strlit("mdown");
    assert(seq!['m', 'd', 'o', 'w', 'n'] =~= "mdown"@);
    reveal_strlit("mkd");
    assert(seq!['m', 'k', 'd'] =~= "mkd"@);
    reveal_strlit("makefile");
    assert(seq!['m', 'a', 'k', 'e', 'f', 'i', 'l', 'e'] =~= "makefile"@);
    reveal_strlit("dockerfile");
    assert(seq!['d', 'o', 'c', 'k', 'e', 'r', 'f', 'i', 'l', 'e'] =~= "dockerfile"@);
    reveal_strlit("readme");
    assert(seq!['r', 'e', 'a', 'd', 'm', 'e'] =~= "readme"@);
    reveal_strlit("license");
    assert(seq!['l', 'i', 'c', 'e', 'n', 's', 'e'] =~= "license"@);
    reveal_strlit("changelog");
    assert(seq!['c', 'h', 'a', 'n', 'g', 'e', 'l', 'o', 'g'] =~= "changelog"@);
    reveal_strlit("pdf");
    assert(seq!['p', 'd', 'f'] =~= "pdf"@);
    reveal_strlit("doc");
    assert(seq!['d', 'o', 'c'] =~= "doc"@);
    reveal_strlit("docx");
    assert(seq!['d', 'o', 'c', 'x'] =~= "docx"@);
    reveal_strlit("odt");
    assert(seq!['o', 'd', 't'] =~= "odt"@);
    reveal_strlit("rtf");
    assert(seq!['r', 't', 'f'] =~= "rtf"@);
    reveal_strlit("epub");
    assert(seq!['e', 'p', 'u', 'b'] =~= "epub"@);
    reveal_strlit("exe");
    assert(seq!['e', 'x', 'e'] =~= "exe"@);
    reveal_strlit("dll");
    assert(seq!['d', 'l', 'l'] =~= "dll"@);
    reveal_strlit("so");
    assert(seq!['s', 'o'] =~= "so"@);
    reveal_strlit("bin");
    assert(seq!['b', 'i', 'n'] =~= "bin"@);
    reveal_strlit("zip");
    assert(seq!['z', 'i', 'p'] =~= "zip"@);
    reveal_strlit("gz");
    assert(seq!['g', 'z'] =~= "gz"@);
    reveal_strlit("png");
    assert(seq!['p', 'n', 'g'] =~= "png"@);
    reveal_strlit("jpg");
    assert(seq!['j', 'p', 'g'] =~= "jpg"@);
    reveal_strlit("gif");
    assert(seq!['g', 'i', 'f'] =~= "gif"@);
    reveal_strlit("mp3");
    assert(seq!['m', 'p', '3'] =~= "mp3"@);
    reveal_strlit("mp4");
    assert(seq!['m', 'p', '4'] =~= "mp4"@);
    reveal_strlit("mkv");
    assert(seq!['m', 'k', 'v'] =~= "mkv"@);
    reveal_strlit("ics2");
    assert(seq!['i', 'c', 's', '2'] =~= "ics2"@);
    reveal_strlit("texts");
    assert(seq!['t', 'e', 'x', 't', 's'] =~= "texts"@);
    reveal_strlit("tx");
    assert(seq!['t', 'x'] =~= "tx"@);
    reveal_strlit("txtx");
    assert(seq!['t', 'x', 't', 'x'] =~= "txtx"@);
    reveal_strlit("key");
    assert(seq!['k', 'e', 'y'] =~= "key"@);
    reveal_strlit("pem");
    assert(seq!['p', 'e', 'm'] =~= "pem"@);
    reveal_strlit("TXT");
    assert(seq!['T', 'X', 'T'] =~= "TXT"@);
    reveal_strlit("MD");
    assert(seq!['M', 'D'] =~= "MD"@);
    reveal_strlit("");
    assert(Seq::<char>::empty() =~= ""@);
}

/// TF-1, TF-2. What the lists hold: small ASCII letters and digits alone, one
/// to ten of them, and nothing that is on both lists.
pub proof fn lemma_tf1_the_lists_are_well_formed(ext: Seq<char>)
    ensures
        spec_text_extension(ext) || spec_markdown_extension(ext) || spec_text_name(ext) ==> {
            &&& 1 <= ext.len() <= 10
            &&& forall|k: int|
                0 <= k < ext.len() ==> {
                    let c = #[trigger] ext[k];
                    ('a' <= c && c <= 'z') || ('0' <= c && c <= '9')
                }
        },
        !(spec_text_extension(ext) && spec_markdown_extension(ext)),
{
    if spec_markdown_extension(ext) {
        lemma_markdown_letters(ext);
    } else if spec_text_name(ext) {
        lemma_name_letters(ext);
    } else if spec_record_extension(ext) {
        lemma_record_letters(ext);
    } else if spec_page_extension(ext) {
        lemma_page_letters(ext);
    } else if spec_source_extension(ext) {
        lemma_source_letters(ext);
    } else if spec_script_extension(ext) {
        lemma_script_letters(ext);
    }
}

/// TF-1, TF-2. What a name claims, said of how it is put together: whatever
/// stands before the last full stop, nothing included, counts for nothing;
/// and a name without a full stop is asked about as a whole.
pub proof fn lemma_tf1_what_follows_the_last_full_stop(stem: Seq<char>, ext: Seq<char>)
    ensures
        (forall|k: int| 0 <= k < ext.len() ==> #[trigger] ext[k] != '.') ==> {
            &&& spec_name_claim((stem + seq!['.']) + ext) == if spec_markdown_extension(
                spec_folded(ext),
            ) {
                TextClaim::Markdown
            } else if spec_text_extension(spec_folded(ext)) {
                TextClaim::Text
            } else {
                TextClaim::Nothing
            }
            &&& spec_name_claim(ext) == if spec_text_name(spec_folded(ext)) {
                TextClaim::Text
            } else {
                TextClaim::Nothing
            }
        },
{
    if forall|k: int| 0 <= k < ext.len() ==> #[trigger] ext[k] != '.' {
        lemma_last_dot(stem, ext);
        let name = (stem + seq!['.']) + ext;
        assert(name.subrange(stem.len() as int + 1, name.len() as int) =~= ext);
    }
}

/// TF-3. Neither the parameters of a declared type nor the spaces about it
/// count: `named` between spaces, and with anything after a semicolon, claims
/// what it claims alone.
pub proof fn lemma_tf3_parameters_and_spaces_count_for_nothing(
    before: Seq<char>,
    named: Seq<char>,
    after: Seq<char>,
    parameters: Seq<char>,
)
    ensures
        ({
            &&& forall|k: int| 0 <= k < before.len() ==> #[trigger] before[k] == ' '
            &&& forall|k: int| 0 <= k < after.len() ==> #[trigger] after[k] == ' '
            &&& forall|k: int| 0 <= k < named.len() ==> #[trigger] named[k] != ';'
        }) ==> {
            &&& spec_type_claim((before + named) + after) == spec_type_claim(named)
            &&& spec_type_claim(((before + named) + after + seq![';']) + parameters)
                == spec_type_claim(named)
        },
{
    let whole = (before + named) + after;
    if {
        &&& forall|k: int| 0 <= k < before.len() ==> #[trigger] before[k] == ' '
        &&& forall|k: int| 0 <= k < after.len() ==> #[trigger] after[k] == ' '
        &&& forall|k: int| 0 <= k < named.len() ==> #[trigger] named[k] != ';'
    } {
        let more = (whole + seq![';']) + parameters;
        lemma_before_parameters(whole, whole.len() as int);
        lemma_before_parameters(more, whole.len() as int);
        lemma_before_parameters(named, named.len() as int);
        assert(whole.subrange(0, whole.len() as int) =~= whole);
        assert(more.subrange(0, whole.len() as int) =~= whole);
        assert(named.subrange(0, named.len() as int) =~= named);
        assert(whole =~= before + (named + after));
        lemma_spaces_before(before, named + after);
        lemma_spaces_after_trimmed(named, after);
    }
}

/// TF-4. The name goes first: where it claims something, the declared type
/// changes nothing, and where it claims nothing, the answer is that of the
/// type beside any other such name.
pub proof fn lemma_tf4_the_name_goes_first(
    name: Seq<char>,
    other: Seq<char>,
    declared: Seq<char>,
    another: Seq<char>,
)
    ensures
        ({
            let none = Seq::<char>::empty();
            &&& !(spec_text_claim(name, none) is Nothing) ==> spec_text_claim(name, declared)
                == spec_text_claim(name, another)
            &&& spec_text_claim(name, none) is Nothing && spec_text_claim(other, none) is Nothing
                ==> spec_text_claim(name, declared) == spec_text_claim(other, declared)
            &&& spec_text_claim(none, none) is Nothing
        }),
{
    let none = Seq::<char>::empty();
    reveal_strlit("");
    reveal_strlit("text/");
    assert(none =~= ""@);
    lemma_whole_name(none, none);
    lemma_type_named(none, 0, 0, 0, none);
}

/// A name's extension is `svg`, in any ASCII case, exactly when the name ends in
/// it and its full stop, by places (for SG-7 of component 232).
pub(crate) proof fn lemma_svg_name(name: Seq<char>)
    ensures
        ends_in_svg(name) <==> (spec_last_dot(name) matches Some(at) && spec_folded(
            name.subrange(at + 1, name.len() as int),
        ) == "svg"@),
{
    reveal_strlit("svg");
    if ends_in_svg(name) {
        let stem = name.subrange(0, name.len() - 4);
        let ext = name.subrange(name.len() - 3, name.len() as int);
        assert(name =~= (stem + seq!['.']) + ext);
        lemma_last_dot(stem, ext);
        assert(spec_folded(ext) =~= "svg"@);
    }
    if let Some(at) = spec_last_dot(name) {
        lemma_last_dot_is_one(name);
        let ext = name.subrange(at + 1, name.len() as int);
        if spec_folded(ext) == "svg"@ {
            assert(spec_folded(ext).len() == 3);
            assert(spec_folded(ext)[0] == spec_small(name[at + 1]));
            assert(spec_folded(ext)[1] == spec_small(name[at + 2]));
            assert(spec_folded(ext)[2] == spec_small(name[at + 3]));
        }
    }
}

/// At the place of the last full stop stands one.
proof fn lemma_last_dot_is_one(name: Seq<char>)
    ensures
        spec_last_dot(name) matches Some(at) ==> 0 <= at < name.len() && name[at] == '.',
    decreases name.len(),
{
    if name.len() > 0 {
        lemma_last_dot_is_one(name.drop_last());
    }
}

/// TF-1, TF-3. What claims to be a drawing (SG-7 of component 232), by its name or
/// its declared type, claims to be a text, so its source can be shown.
pub(crate) proof fn lemma_a_drawing_is_a_text(name: Seq<char>, declared: Seq<char>)
    requires
        ends_in_svg(name) || spec_folded(
            spec_without_last_spaces(spec_without_first_spaces(spec_before_parameters(declared))),
        ) == "image/svg+xml"@,
    ensures
        !(spec_text_claim(name, declared) is Nothing),
{
    if ends_in_svg(name) {
        lemma_svg_name(name);
    }
}

/// TF-1 to TF-3. The ASCII case of neither text counts.
pub proof fn lemma_tf4_no_case_counts(name: Seq<char>, declared: Seq<char>)
    ensures
        spec_text_claim(spec_folded(name), spec_folded(declared)) == spec_text_claim(
            name,
            declared,
        ),
{
    let folded = spec_folded(name);
    lemma_last_dot_of_folded(name);
    lemma_folded_again(name);
    if let Some(at) = spec_last_dot(name) {
        let ext = name.subrange(at + 1, name.len() as int);
        assert(folded.subrange(at + 1, folded.len() as int) =~= spec_folded(ext));
        lemma_folded_again(ext);
    }
    let before = spec_before_parameters(declared);
    let begun = spec_without_first_spaces(before);
    lemma_before_parameters_of_folded(declared);
    lemma_first_spaces_of_folded(before);
    lemma_last_spaces_of_folded(begun);
    lemma_folded_again(spec_without_last_spaces(begun));
}

/// TF-1 to TF-4 in values: whole names and types, through the whole rule.
pub proof fn lemma_tf4_claims_in_values()
    ensures
        ({
            let claim = |name: &str, declared: &str| spec_text_claim(name@, declared@);
            // By extension, in any case, whatever is declared.
            &&& claim("notes.md", "") == TextClaim::Markdown
            &&& claim("NOTES.Md", "text/plain") == TextClaim::Markdown
            &&& claim("a.tar.md", "application/pdf") == TextClaim::Markdown
            &&& claim("main.rs", "application/octet-stream") == TextClaim::Text
            &&& claim("Log.TXT", "text/markdown") == TextClaim::Text
            &&& claim("page.html", "")
                == TextClaim::Text
            // A first full stop is a full stop.
            &&& claim(".env", "") == TextClaim::Text
            &&& claim(".gitignore", "")
                == TextClaim::Nothing
            // The whole name, where it has no full stop.
            &&& claim("Makefile", "") == TextClaim::Text
            &&& claim("README", "application/octet-stream") == TextClaim::Text
            &&& claim("Makefile.am", "") == TextClaim::Nothing
            &&& claim("readme.doc", "") == TextClaim::Nothing
            &&& claim("txt", "") == TextClaim::Nothing
            &&& claim("md", "")
                == TextClaim::Nothing
            // Nothing is trimmed from a name.
            &&& claim("notes.txt ", "") == TextClaim::Nothing
            &&& claim("notes.txt.", "") == TextClaim::Nothing
            &&& claim("photo.png", "image/png")
                == TextClaim::Nothing
            // By the declared type, where the name says nothing.
            &&& claim("photo.png", "text/plain") == TextClaim::Text
            &&& claim("report", "Text/Markdown; charset=utf-8") == TextClaim::Markdown
            &&& claim("report", " text/x-markdown ;variant=GFM") == TextClaim::Markdown
            &&& claim("report", "text/markdownish") == TextClaim::Text
            &&& claim("report", "text/html;charset=utf-8") == TextClaim::Text
            &&& claim("report", "text/") == TextClaim::Text
            &&& claim("report", "text") == TextClaim::Nothing
            &&& claim("report", "textual/plain") == TextClaim::Nothing
            &&& claim("report", "; text/plain") == TextClaim::Nothing
            &&& claim("report", "image/svg+xml") == TextClaim::Text
            &&& claim("report", " Image/SVG+xml ;a=b") == TextClaim::Text
            &&& claim("report", "image/svg") == TextClaim::Nothing
            &&& claim("report", "application/JSON") == TextClaim::Text
            &&& claim("report", "application/x-ndjson") == TextClaim::Text
            &&& claim("report", "application/xml") == TextClaim::Text
            &&& claim("report", "application/toml") == TextClaim::Text
            &&& claim("report", "application/yaml") == TextClaim::Text
            &&& claim("report", "application/x-yaml") == TextClaim::Text
            &&& claim("report", "application/javascript") == TextClaim::Text
            &&& claim("report", "application/x-sh") == TextClaim::Text
            &&& claim("report", "application/sql; charset=utf-8") == TextClaim::Text
            &&& claim("report", "application/jsonp") == TextClaim::Nothing
            &&& claim("report", "application/xhtml+xml") == TextClaim::Nothing
            &&& claim("report", "application/pdf") == TextClaim::Nothing
            &&& claim("report", "application/octet-stream") == TextClaim::Nothing
            &&& claim("", "") == TextClaim::Nothing
        }),
{
    lemma_names_in_values();
    lemma_types_in_values_1();
    lemma_types_in_values_2();
    lemma_types_in_values_3();
    lemma_types_in_values_4();
}

} // verus!
