# Research: lossless YAML editing with yaml-edit (2026-12-01)

> Research record made on 2026-12-01 for
> [Q8](../open-questions.md#settled-by-a-test-or-prototype). It is kept
> as evidence and is not maintained.

## Question

Does `yaml-edit` 0.3.x round-trip a settings file under set and remove,
on nested mappings, flow style and anchors, well enough that kyubi's UI
may edit YAML ([D9](../architecture.md#decision-records))? Do
`serde-saphyr` (the reader) and `yaml-edit` (the editor) agree?

## Answer

No. YAML is read-only in the UI, D9's fallback. yaml-edit 0.3.6 does not
keep a file's formatting when it replaces a value: a replaced block
sequence is re-indented to two spaces in a file indented with four, and
an empty flow mapping set to a mapping becomes a block mapping. The
configuration design requires the indentation unit to be kept
([configuration.md, Placement of new keys](../configuration.md#placement-of-new-keys)),
and D9 rules out a lossy write. kyubi reads YAML with serde-saphyr and
writes none.

## Versions

`yaml-edit` 0.3.6 and `serde-saphyr` 2.2.0, the locked versions, read in
the cargo registry on 2026-12-01. Tests ran on Windows with Rust
1.100.0.

## The deciding inputs

Each row is `MappingEntry::set_value(value, false)` on the entry `l` or
`m` of a document parsed with `Document::from_str`. The tests that pin
these outputs are the `yaml_edit_*` tests in
`crates/kyubi-settings/tests/it/yaml.rs`; a yaml-edit release that
changes any of them fails one, which reopens Q8.

| Before | New value | After |
|---|---|---|
| `l:\n    - "a"\n    - "b"\nz: 1\n` | `YamlValue::Sequence` of `"c"`, `"d"` | `l:\n  - "c"\n  - "d"\nz: 1\n` |
| the same | a `Sequence` node parsed from `- "c"\n- "d"\n` | `l:\n  - "c"\n  - "d"\nz: 1\n` |
| `m: {}\n` | `YamlValue::Mapping` of `k: "v"` | `m:\n  k: "v"\n` |

`Indentation` is defined in `lib.rs` but used by no code in the crate,
and `MappingEntry::new_at_indent` sets the key's column, not the indent
unit. No API that was read makes a replaced block collection keep the
file's indentation.

What yaml-edit keeps, from the same probe: a scalar's trailing comment
on `set` (`a: 1 # c` to `a: 2 # c`), a comment line above a removed key,
`{}` for a nested mapping emptied by `remove`, and CRLF on a new key.

## The spike

A YAML adapter was written with serde-saphyr as the reader and yaml-edit
as the editor, and run under the same property test as JSONC and TOML
(256 cases, one to four edits, configuration.md's lossless definition),
over generated account files with nested block mappings, flow mappings,
flow and block sequences, comments in every position, CRLF, BOM and 2-,
3- and 4-space indentation. The adapter worked around three faults
before the fourth decided:

1. Removals were done by deleting the entry's lines from the text, as
   the JSONC and TOML adapters do, rather than with yaml-edit's
   `remove`. Its own `remove` was not run under the property test.
2. A value written in flow style was replaced with `set_value(.., true)`
   so it stayed flow, because `set_value(.., false)` turned `m: {}` into
   a block mapping (row 3).
3. Removing the last key of a block mapping whose key line holds a
   comment leaves `key: # comment`, which YAML reads as null; the spike
   wrote `{}` after the colon. That needs no library and holds for any
   YAML editor.
4. Replacing a block sequence re-indents it (rows 1 and 2). Seven of
   eight runs of 256 random cases failed on this; the shrunk cases were
   all `composer.spellcheck.languages` written as a block sequence.

The spike's editor was not kept: an editor that reformats is the lossy
write D9 forbids.

## The reader

serde-saphyr 2.2.0 is configured with `strict_booleans = true`, so bare
`on`, `off`, `yes` and `no` read as strings (YAML 1.2 Core), and
`duplicate_keys = PassThrough`, so duplicates reach the normaliser and
are diagnosed like JSONC's. Its default `Budget` is set explicitly.
Anchors, aliases and merge keys are read. Only the first document is
read; a further one is reported with its position. Syntax errors carry
the line and column serde-saphyr reports, converted to a byte offset.
The tests are in `crates/kyubi-settings/tests/it/yaml.rs`.

## Not covered

- Agreement between serde-saphyr and yaml-edit on every scalar and key
  was not tested systematically; with no YAML editor it no longer
  matters.
- The spike generated no anchors or aliases and no block mappings as
  setting values; editing through an alias or a merge key was refused by
  the spike, not tested for round trips.
- In-place edits of a sequence's items (`Sequence::set` and friends)
  were not tried; kyubi replaces a setting's whole value.
- yaml-edit's own `remove` under the property test (fault 1 above).
