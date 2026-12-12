// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The reading pipeline the settings targets share: one scope file's text,
//! as `kyubi_settings::store::Settings::read_file` takes it
//! (configuration.md, Pipeline). The text is parsed in the target's format
//! (`store::parse`, EX-5), then read as each of the four kinds of scope file
//! against that kind's compiled schema (`read::read`), and every value the
//! reader keeps is converted into the core's value as the store does before
//! it builds a layer (`convert::to_core`, `convert::conditions`).
//!
//! The registry holds the groups `kyubi-settings` declares; module groups
//! (kyubi-feature-api and the feature crates) are not linked in, so their
//! keys read as unknown. The assertions:
//! - nothing panics;
//! - every span the parser and the reader give lies within the text, starts
//!   no later than it ends, and falls on character boundaries;
//! - every value the reader keeps is a setting the registry knows, and
//!   converts to the core's value (the store turns a failure into an error
//!   for the whole settings load, not a diagnostic).

use std::ops::Range;
use std::sync::LazyLock;

use kyubi_settings::read::{FileKind, ReadContext, ReadFile, canonical_tree, read};
use kyubi_settings::schema::{FileFormat, SchemaFile, scope_schema};
use kyubi_settings::store::parse;
use kyubi_settings::tree::{Node, NodeValue, line_col};
use kyubi_settings::{Registry, convert};

/// The registry and the four compiled scope schemas, built once.
struct Pipeline {
    registry: Registry,
    validators: Vec<(FileKind, jsonschema::Validator)>,
}

static PIPELINE: LazyLock<Pipeline> = LazyLock::new(|| {
    let Ok(registry) = Registry::collect() else {
        panic!("the linked setting groups make a registry");
    };
    assert!(
        registry.settings().next().is_some(),
        "the registry is empty: the setting groups were not linked in"
    );
    let validators = [
        (FileKind::Application, SchemaFile::Application),
        (FileKind::Profile, SchemaFile::Profile),
        (FileKind::Account, SchemaFile::Account),
        (FileKind::Policy, SchemaFile::Policy),
    ]
    .into_iter()
    .map(|(kind, file)| {
        let Ok(schema) = scope_schema(&registry, file, &convert::file_permits) else {
            panic!("the registry gives every scope a schema");
        };
        let Ok(validator) = jsonschema::validator_for(&schema) else {
            panic!("every scope schema compiles");
        };
        (kind, validator)
    })
    .collect();
    Pipeline {
        registry,
        validators,
    }
});

/// Runs one file's bytes through the pipeline in `format`.
pub fn run(data: &[u8], format: FileFormat) {
    let pipeline = &*PIPELINE;
    // The store reports a file that is not UTF-8 and reads nothing of it.
    let Ok(text) = std::str::from_utf8(data) else {
        return;
    };
    let (root, further) = match parse(text, format) {
        Ok(parsed) => parsed,
        Err(e) => {
            span_ok(text, &e.range, "a syntax error");
            let _ = line_col(text, e.range.start);
            return;
        }
    };
    if let Some(e) = &further {
        span_ok(text, &e.range, "a further YAML document");
        let _ = line_col(text, e.range.start);
    }
    node_ok(text, &root);
    let cx_for = |validator| ReadContext {
        registry: &pipeline.registry,
        permits: &convert::file_permits,
        validator,
    };
    for (kind, validator) in &pipeline.validators {
        let file = read(&root, text, *kind, &cx_for(validator));
        read_ok(text, &file, &pipeline.registry);
        let _ = canonical_tree(&file, *kind);
    }
}

fn span_ok(text: &str, span: &Range<usize>, what: &str) {
    assert!(span.start <= span.end, "{what} ends before it starts");
    assert!(span.end <= text.len(), "{what} reaches past the text");
    assert!(
        text.is_char_boundary(span.start) && text.is_char_boundary(span.end),
        "{what} splits a character"
    );
}

fn node_ok(text: &str, node: &Node) {
    span_ok(text, &node.span, "a value's span");
    match &node.value {
        NodeValue::Array(items) => {
            for item in items {
                node_ok(text, item);
            }
        }
        NodeValue::Object(entries) => {
            for entry in entries {
                span_ok(text, &entry.key_span, "a key's span");
                node_ok(text, &entry.value);
            }
        }
        NodeValue::Null | NodeValue::Bool(_) | NodeValue::Number(_) | NodeValue::String(_) => {}
    }
}

fn read_ok(text: &str, file: &ReadFile, registry: &Registry) {
    for diagnostic in &file.diagnostics {
        span_ok(text, &diagnostic.range, "a diagnostic's range");
    }
    for occurrences in file.occurrences.values() {
        for occurrence in occurrences {
            span_ok(text, &occurrence.key_span, "an occurrence's key");
            span_ok(text, &occurrence.value_span, "an occurrence's value");
        }
    }
    for (section, values) in &file.sections {
        if let Some(names) = &section.condition {
            // A block of names the core does not know never applies; the
            // store skips it.
            if convert::conditions(names).is_none() {
                continue;
            }
        }
        for (key, value) in values {
            let Some(meta) = registry.get(key) else {
                panic!("the reader kept a key the registry does not know");
            };
            assert!(
                convert::to_core(meta, value).is_ok(),
                "the reader kept a value the core cannot take"
            );
        }
    }
}
