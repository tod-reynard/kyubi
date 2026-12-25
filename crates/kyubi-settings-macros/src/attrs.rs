// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Parsing and compile-time checks of the `#[setting(...)]` attributes
//! ([configuration.md, Setting metadata](../../docs/configuration.md#setting-metadata)).

use proc_macro2::Span;
use syn::punctuated::Punctuated;
use syn::{Attribute, Expr, ExprLit, Lit, LitStr, Meta, Token};

/// The settable scopes, from broad to narrow, and the two that only
/// `nonempty_scopes` may name besides them.
pub(crate) const SETTABLE_SCOPES: [&str; 5] =
    ["application", "profile", "account", "space", "room"];
const ALL_SCOPES: [&str; 8] = [
    "default",
    "application",
    "profile",
    "account",
    "space",
    "room",
    "session",
    "policy",
];
const TAGS: [&str; 7] = [
    "privacy",
    "security",
    "network",
    "third-party",
    "experimental",
    "accessibility",
    "homeserver",
];

/// `#[setting(...)]` on the struct.
pub(crate) struct GroupAttrs {
    pub(crate) group: LitStr,
    pub(crate) order: Option<u32>,
    pub(crate) feature: Option<LitStr>,
}

/// A safety order declared on a field.
pub(crate) enum Safe {
    /// `safe = false` or `safe = true`: the safe value of a bool.
    Bool(bool),
    /// `safe = "lower"` or `safe = "higher"`: a bounded integer.
    Lower,
    Higher,
    /// `safe = "subset"`: an allow-list set, safe end empty.
    Subset,
    /// `safe = "superset"`: a block-list set.
    Superset,
    /// `safe = "variants"`: the field's enum type derives `SafeOrder`.
    Variants,
}

/// `#[setting(...)]` on a field, checked.
pub(crate) struct FieldAttrs {
    pub(crate) max_scope: String,
    pub(crate) merge: String,
    pub(crate) safe: Option<Safe>,
    pub(crate) effect: String,
    pub(crate) session: bool,
    pub(crate) restricted: bool,
    /// `identifies = true` or `false`: whether a value can say who the user
    /// is, or name a room or a person.
    pub(crate) identifies: Option<bool>,
    /// `unlisted`: the interface keeps the value, and the settings editor
    /// has no row for it.
    pub(crate) unlisted: bool,
    pub(crate) nonempty_scopes: Option<Vec<String>>,
    pub(crate) sync: String,
    pub(crate) storage: String,
    pub(crate) tags: Vec<String>,
    pub(crate) keywords: Vec<String>,
    pub(crate) order: Option<u32>,
    pub(crate) renamed_to: Option<String>,
}

fn is_setting(attr: &Attribute) -> bool {
    attr.path().is_ident("setting")
}

fn lit_str_list(input: syn::parse::ParseStream<'_>) -> syn::Result<Vec<LitStr>> {
    let content;
    syn::bracketed!(content in input);
    let list = Punctuated::<LitStr, Token![,]>::parse_terminated(&content)?;
    Ok(list.into_iter().collect())
}

fn one_of(lit: &LitStr, allowed: &[&str], what: &str) -> syn::Result<String> {
    let value = lit.value();
    if allowed.contains(&value.as_str()) {
        Ok(value)
    } else {
        Err(syn::Error::new(
            lit.span(),
            format!("{what} must be one of: {}", allowed.join(", ")),
        ))
    }
}

pub(crate) fn group_attrs(attrs: &[Attribute], span: Span) -> syn::Result<GroupAttrs> {
    let mut group = None;
    let mut order = None;
    let mut feature = None;
    for attr in attrs.iter().filter(|a| is_setting(a)) {
        attr.parse_nested_meta(|meta| {
            if meta.path.is_ident("group") {
                group = Some(meta.value()?.parse::<LitStr>()?);
            } else if meta.path.is_ident("order") {
                order = Some(meta.value()?.parse::<syn::LitInt>()?.base10_parse()?);
            } else if meta.path.is_ident("feature") {
                feature = Some(meta.value()?.parse::<LitStr>()?);
            } else {
                return Err(meta.error("unknown key: expected group, order or feature"));
            }
            Ok(())
        })?;
    }
    let group = group.ok_or_else(|| {
        syn::Error::new(
            span,
            "#[setting(group = \"...\")] is required on the struct",
        )
    })?;
    check_group_name(&group)?;
    Ok(GroupAttrs {
        group,
        order,
        feature,
    })
}

/// A group prefix is one or more lowercase `snake_case` segments joined by dots
/// and is not a reserved top-level key.
fn check_group_name(group: &LitStr) -> syn::Result<()> {
    let value = group.value();
    let reserved = ["extends", "rooms", "spaces", "settings_parent", "$schema"];
    let first = value.split('.').next().unwrap_or_default();
    if reserved.contains(&first) {
        return Err(syn::Error::new(
            group.span(),
            "a group may not be named after a reserved top-level key",
        ));
    }
    if value.split('.').all(is_snake_segment) {
        Ok(())
    } else {
        Err(syn::Error::new(
            group.span(),
            "a group is lowercase snake_case segments joined by dots",
        ))
    }
}

pub(crate) fn is_snake_segment(segment: &str) -> bool {
    let mut chars = segment.chars();
    chars.next().is_some_and(|c| c.is_ascii_lowercase())
        && chars.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

pub(crate) fn field_attrs(attrs: &[Attribute], span: Span) -> syn::Result<FieldAttrs> {
    let mut out = FieldAttrs {
        max_scope: "room".to_owned(),
        merge: "replace".to_owned(),
        safe: None,
        effect: "view".to_owned(),
        session: false,
        restricted: false,
        identifies: None,
        unlisted: false,
        nonempty_scopes: None,
        sync: "never".to_owned(),
        storage: "files".to_owned(),
        tags: Vec::new(),
        keywords: Vec::new(),
        order: None,
        renamed_to: None,
    };
    let mut sync_span = None;
    for attr in attrs.iter().filter(|a| is_setting(a)) {
        attr.parse_nested_meta(|meta| {
            let path = &meta.path;
            if path.is_ident("max_scope") {
                let lit = meta.value()?.parse::<LitStr>()?;
                out.max_scope = one_of(&lit, &SETTABLE_SCOPES, "max_scope")?;
            } else if path.is_ident("merge") {
                let lit = meta.value()?.parse::<LitStr>()?;
                out.merge = one_of(
                    &lit,
                    &["replace", "deep-merge", "union", "tighten-only"],
                    "merge",
                )?;
            } else if path.is_ident("safe") {
                let lit = meta.value()?.parse::<Lit>()?;
                out.safe = Some(match &lit {
                    Lit::Bool(b) => Safe::Bool(b.value),
                    Lit::Str(s) => match s.value().as_str() {
                        "lower" => Safe::Lower,
                        "higher" => Safe::Higher,
                        "subset" => Safe::Subset,
                        "superset" => Safe::Superset,
                        "variants" => Safe::Variants,
                        _ => {
                            return Err(syn::Error::new(
                                s.span(),
                                "safe must be true, false, \"lower\", \"higher\", \"subset\", \"superset\" or \"variants\"",
                            ));
                        }
                    },
                    _ => return Err(syn::Error::new(lit.span(), "safe takes a bool or a string")),
                });
            } else if path.is_ident("effect") {
                let lit = meta.value()?.parse::<LitStr>()?;
                out.effect = one_of(&lit, &["view", "account"], "effect")?;
            } else if path.is_ident("session") {
                out.session = true;
            } else if path.is_ident("restricted") {
                out.restricted = true;
            } else if path.is_ident("identifies") {
                out.identifies = Some(meta.value()?.parse::<syn::LitBool>()?.value);
            } else if path.is_ident("unlisted") {
                out.unlisted = true;
            } else if path.is_ident("nonempty_scopes") {
                let list = lit_str_list(meta.value()?)?;
                let mut scopes = Vec::new();
                for lit in &list {
                    scopes.push(one_of(lit, &ALL_SCOPES, "a scope")?);
                }
                out.nonempty_scopes = Some(scopes);
            } else if path.is_ident("sync") {
                let lit = meta.value()?.parse::<LitStr>()?;
                sync_span = Some(lit.span());
                out.sync = one_of(&lit, &["never", "opt-in", "default"], "sync")?;
            } else if path.is_ident("storage") {
                let lit = meta.value()?.parse::<LitStr>()?;
                out.storage = one_of(&lit, &["files", "homeserver"], "storage")?;
            } else if path.is_ident("tags") {
                for lit in lit_str_list(meta.value()?)? {
                    out.tags.push(one_of(&lit, &TAGS, "a tag")?);
                }
            } else if path.is_ident("keywords") {
                out.keywords = lit_str_list(meta.value()?)?.iter().map(LitStr::value).collect();
            } else if path.is_ident("order") {
                out.order = Some(meta.value()?.parse::<syn::LitInt>()?.base10_parse()?);
            } else if path.is_ident("renamed_to") {
                out.renamed_to = Some(meta.value()?.parse::<LitStr>()?.value());
            } else {
                return Err(meta.error(
                    "unknown key: expected max_scope, merge, safe, effect, session, restricted, \
                     identifies, unlisted, nonempty_scopes, sync, storage, tags, keywords, order or \
                     renamed_to",
                ));
            }
            Ok(())
        })?;
    }
    check_rules(&out, span, sync_span)?;
    Ok(out)
}

/// The metadata rules the derive can check from the attributes alone. The
/// rules that need the field's type or default are registry tests.
fn check_rules(a: &FieldAttrs, span: Span, sync_span: Option<Span>) -> syn::Result<()> {
    let fail = |msg: &str| Err(syn::Error::new(span, msg));
    if a.merge == "tighten-only" && a.safe.is_none() {
        return fail("merge = \"tighten-only\" requires a safety order (safe = ...)");
    }
    if (a.merge == "union" || a.merge == "deep-merge") && a.safe.is_some() {
        return fail("union and deep-merge settings may not have a safety order");
    }
    if a.max_scope == "application" && a.sync != "never" {
        return Err(syn::Error::new(
            sync_span.unwrap_or(span),
            "max_scope = \"application\" implies sync = \"never\"",
        ));
    }
    if a.session && a.restricted {
        return fail("a restricted setting may never be set at session scope");
    }
    if let Some(scopes) = &a.nonempty_scopes {
        if !matches!(a.safe, Some(Safe::Subset)) {
            return fail("nonempty_scopes requires safe = \"subset\"");
        }
        if a.session {
            return fail("nonempty_scopes may not be combined with session");
        }
        if scopes.is_empty() {
            return fail("nonempty_scopes lists at least one scope");
        }
    }
    let security_ordered = a.safe.is_some();
    let has_security_tag = a.tags.iter().any(|t| t == "privacy" || t == "security");
    if security_ordered && !has_security_tag {
        return fail("a security-ordered setting carries the tag \"privacy\" or \"security\"");
    }
    if a.tags.iter().any(|t| t == "third-party")
        && !(security_ordered && a.merge == "tighten-only" && a.restricted)
    {
        return fail("a third-party setting is security-ordered, tighten-only and restricted");
    }
    Ok(())
}

/// The doc comment of an item, one string per `///` line with the single
/// leading space removed.
pub(crate) fn doc_lines(attrs: &[Attribute]) -> Vec<String> {
    let mut lines = Vec::new();
    for attr in attrs {
        if let Meta::NameValue(nv) = &attr.meta
            && nv.path.is_ident("doc")
            && let Expr::Lit(ExprLit {
                lit: Lit::Str(s), ..
            }) = &nv.value
        {
            let text = s.value();
            for line in text.split('\n') {
                lines.push(line.strip_prefix(' ').unwrap_or(line).trim_end().to_owned());
            }
        }
    }
    lines
}

/// Splits a doc comment into a title (from a leading `# Heading`) and the
/// Markdown description that follows.
pub(crate) fn title_and_description(lines: &[String]) -> (Option<String>, String) {
    let mut rest = lines;
    let mut title = None;
    if let Some((first, tail)) = lines.split_first()
        && let Some(heading) = first.strip_prefix("# ")
    {
        title = Some(heading.trim().to_owned());
        rest = tail;
    }
    let text = rest.join("\n");
    (title, text.trim().to_owned())
}

/// `show_membership_events` becomes "Show membership events".
pub(crate) fn humanise(name: &str) -> String {
    let words = name.replace('_', " ");
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => String::new(),
    }
}

/// The `note` of a field's `#[deprecated(note = "...")]`, if it has one.
pub(crate) fn deprecated_note(attrs: &[Attribute]) -> syn::Result<Option<String>> {
    for attr in attrs {
        if !attr.path().is_ident("deprecated") {
            continue;
        }
        return match &attr.meta {
            Meta::Path(_) => Ok(Some(String::new())),
            Meta::NameValue(nv) => match &nv.value {
                Expr::Lit(ExprLit {
                    lit: Lit::Str(s), ..
                }) => Ok(Some(s.value())),
                _ => Err(syn::Error::new_spanned(nv, "expected a string")),
            },
            Meta::List(_) => {
                let mut note = String::new();
                attr.parse_nested_meta(|meta| {
                    if meta.path.is_ident("note") {
                        note = meta.value()?.parse::<LitStr>()?.value();
                    } else {
                        // `since` and anything else: read and ignored.
                        let _ignored: Lit = meta.value()?.parse()?;
                    }
                    Ok(())
                })?;
                Ok(Some(note))
            }
        };
    }
    Ok(None)
}
