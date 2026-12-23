// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! Whether a file claims to be text, by its name and its declared type:
//! TF-1 to TF-4 of component 124 of
//! [verification.md](../../../../docs/verification.md).
//!
//! The sender chooses both, so a claim says only whether kyubi looks. The
//! text's bytes say whether it is text ([`super::text_code`] and
//! [`super::reads_as_text`], after a strict decoding).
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
pub closed spec fn spec_small(c: char) -> char {
    if 'A' <= c && c <= 'Z' {
        ((c as u8) + 0x20) as char
    } else {
        c
    }
}

/// A text with each ASCII capital as its small letter.
pub closed spec fn spec_folded(text: Seq<char>) -> Seq<char> {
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
pub closed spec fn spec_before_parameters(declared: Seq<char>) -> Seq<char>
    decreases declared.len(),
{
    if declared.len() == 0 || declared[0] == ';' {
        Seq::empty()
    } else {
        seq![declared[0]] + spec_before_parameters(declared.drop_first())
    }
}

/// TF-3. A text without the spaces (U+0020) it begins with.
pub closed spec fn spec_without_first_spaces(text: Seq<char>) -> Seq<char>
    decreases text.len(),
{
    if text.len() > 0 && text[0] == ' ' {
        spec_without_first_spaces(text.drop_first())
    } else {
        text
    }
}

/// TF-3. A text without the spaces (U+0020) it ends in.
pub closed spec fn spec_without_last_spaces(text: Seq<char>) -> Seq<char>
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
///   begins with `text/` and nine others are `Text`.
/// - TF-17: the function has no precondition and never panics.
pub fn text_claim(name: &str, declared: &str) -> (claim: TextClaim)
    ensures
        claim == spec_text_claim(name@, declared@),
{
    // A stub (D71): the verus-prover writes the body. It claims nothing.
    let _ = name;
    let _ = declared;
    TextClaim::Nothing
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
}

/// TF-1 to TF-3. The ASCII case of neither text counts.
pub proof fn lemma_tf4_no_case_counts(name: Seq<char>, declared: Seq<char>)
    ensures
        spec_text_claim(spec_folded(name), spec_folded(declared)) == spec_text_claim(
            name,
            declared,
        ),
{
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
            &&& claim("report", "image/svg+xml") == TextClaim::Nothing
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
}

} // verus!
