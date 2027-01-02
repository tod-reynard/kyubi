// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The JSON Schema of a theme file, `<config>/schemas/theme.schema.json`,
//! which gives an editor completion and marks mistakes (D880).

use std::borrow::Cow;

use schemars::generate::SchemaSettings;
use schemars::{JsonSchema, Schema, SchemaGenerator};
use serde_json::{Map, Value, json};

use super::{
    FROM, Given, IDENTITY, MAX_DESCRIPTION, MAX_IDENTITY, MAX_NAME, Part, Platform, Role, Scheme,
    SchemeKind, Taken, Token, platform,
};
use crate::schema::{enum_descriptions, plain_text};

/// What is a colour by itself.
const COLOUR: &str = r"^(#([0-9A-Fa-f]{3}|[0-9A-Fa-f]{6})|oklch\([^()]*\))$";
/// How a colour is made from others (D1221). What stands in the brackets may
/// be another, so only the start is held to a form.
const MADE: &str = r"^\s*(system\(\s*[a-z0-9-]+\s*(,.+)?\)|mix\(.+,.+,\s*[0-9]{1,3}\s*%\s*\))$";
/// What names a theme's directory.
pub(crate) const THEME_ID: &str = "^[a-z0-9][a-z0-9_-]{0,31}$";

/// A colour that is made from others, with the roles to complete.
fn made() -> Value {
    let roles: Vec<String> = Role::ALL
        .iter()
        .map(|role| format!("`{}`: {}", role.name(), role.about()))
        .collect();
    let examples: Vec<String> = Role::ALL
        .iter()
        .map(|role| format!("system({}, #808080)", role.name()))
        .collect();
    json!({
        "type": "string",
        "pattern": MADE,
        "description": format!(
            "A colour of your system's, with one for systems without it, or two colours \
             mixed: `mix(#000000, #ffffff, 6%)`. {}",
            roles.join(" ")
        ),
        "examples": examples,
    })
}

/// A scheme's properties, with `colour` as the schema of one colour, and
/// `plain` as that of one which is the same everywhere.
fn scheme(colour: &Value, plain: &Value, markdown: bool) -> Value {
    let mut properties: Map<String, Value> = Token::ALL
        .iter()
        .map(|token| {
            let mut schema = colour.clone();
            if let Some(schema) = schema.as_object_mut() {
                schema.insert("description".to_owned(), json!(plain_text(token.about())));
                if markdown {
                    schema.insert("markdownDescription".to_owned(), json!(token.about()));
                }
            }
            (token.name().to_owned(), schema)
        })
        .collect();
    properties.insert(
        IDENTITY.to_owned(),
        json!({
            "type": "array",
            "items": plain,
            "minItems": 1,
            "maxItems": MAX_IDENTITY,
            "description": "The colours of people, rooms and spaces, spread over the hues. \
                Each needs 4.5:1 against every surface.",
        }),
    );
    json!({ "type": "object", "properties": properties, "additionalProperties": false })
}

/// The table of a theme file that gives a part's settings, each with the
/// schema of the setting it is.
fn part(part: Part) -> Value {
    let mut generator = SchemaSettings::draft2020_12()
        .with(|s| s.inline_subschemas = true)
        .into_generator();
    let settings: Map<String, Value> = Given::of(part)
        .flat_map(|given| {
            let Some(meta) = given.setting() else {
                return Vec::new();
            };
            let mut schema = (meta.schema)(&mut generator).to_value();
            enum_descriptions(&mut schema);
            if let Some(schema) = schema.as_object_mut() {
                schema.insert("title".to_owned(), json!(meta.title));
                let about = plain_text(meta.description);
                schema.insert("description".to_owned(), json!(about));
                schema.insert("markdownDescription".to_owned(), json!(meta.description));
            }
            let former = given.former_names().map(|old| {
                let mut schema = schema.clone();
                if let Some(schema) = schema.as_object_mut() {
                    schema.insert("deprecated".to_owned(), json!(true));
                    let about = format!("Now called `{}`.", given.name);
                    schema.insert("description".to_owned(), json!(about));
                    schema.insert("markdownDescription".to_owned(), json!(about));
                }
                (old.to_owned(), schema)
            });
            let former: Vec<_> = former.collect();
            [vec![(given.name.to_owned(), schema)], former].concat()
        })
        .collect();
    json!({
        "type": "object",
        "description": part.about(),
        "properties": settings,
        "additionalProperties": false,
    })
}

/// The table that names the themes that parts are taken from (D1210).
fn from() -> Value {
    let parts: Map<String, Value> = Taken::ALL
        .into_iter()
        .map(|taken| {
            let about = format!(
                "The folder of the theme that gives {} where this one doesn't. \
                 Empty for none, also where a theme that this one extends names one.",
                taken.words()
            );
            let schema = json!({
                "type": "string",
                "pattern": "^([a-z0-9][a-z0-9_-]{0,31})?$",
                "description": about,
            });
            (taken.name().to_owned(), schema)
        })
        .collect();
    json!({
        "type": "object",
        "description": "Parts that are taken from other themes. What this theme sets itself wins.",
        "properties": parts,
        "additionalProperties": false,
    })
}

/// The schema of a theme file.
#[must_use]
pub fn theme_schema() -> Value {
    // A name of the palette is any other text, so the pattern only offers
    // the forms and does not refuse.
    let colour = json!({
        "anyOf": [
            { "type": "string", "pattern": COLOUR },
            { "type": "string", "pattern": "^[^#(]+$", "description": "A colour of the palette." },
        ],
    });
    let token = json!({
        "anyOf": [
            { "type": "string", "pattern": COLOUR },
            { "$ref": "#/$defs/made" },
            { "type": "string", "pattern": "^[^#(]+$", "description": "A colour of the palette." },
        ],
    });
    let share = |description: &str| json!({ "type": "number", "minimum": 0, "maximum": 1, "description": description });
    let line = |most: usize, description: &str| json!({ "type": "string", "maxLength": most, "description": description });
    let mut properties = json!({
        "$schema": { "type": "string" },
        "name": line(MAX_NAME, "What the theme is called."),
        "description": line(MAX_DESCRIPTION, "One sentence about it."),
        "author": line(MAX_NAME, "Who made it."),
        "licence": line(MAX_NAME, "Its licence, such as MIT."),
        "extends": {
            "type": "string",
            "pattern": THEME_ID,
            "description": "The folder of the theme that gives what this one leaves out. \
                What neither has comes from the chosen theme and then from Kyubi's own.",
        },
        "palette": {
            "type": "object",
            "additionalProperties": {
                "anyOf": [{ "type": "string", "pattern": COLOUR }, { "$ref": "#/$defs/made" }],
            },
            "description": "Colours by a name of your own, for use in the schemes below.",
        },
        "identity": {
            "type": "object",
            "description": "How the colours of people, rooms and spaces grow into more.",
            "properties": {
                "grow": { "type": "boolean", "description": "Whether Kyubi may add colours." },
                "lightness_band": share("The most an added colour's Oklab lightness differs."),
                "chroma_band": share("The most its Oklab chroma differs."),
                "gap": share("The least Oklab distance between two colours."),
            },
            "additionalProperties": false,
        },
    });
    // What a theme can have for one system alone too.
    let mut shared = Map::new();
    if let Some(extends) = properties.get("extends") {
        shared.insert("extends".to_owned(), extends.clone());
    }
    if let Some(properties) = properties.as_object_mut() {
        for (kind, about) in SchemeKind::ALL.into_iter().zip([
            "The light colours.",
            "The dark colours.",
            "The light colours in high contrast, where text needs 7:1.",
            "The dark colours in high contrast, where text needs 7:1.",
        ]) {
            let mut schema = scheme(&token, &colour, true);
            if let Some(schema) = schema.as_object_mut() {
                schema.insert("description".to_owned(), json!(about));
            }
            shared.insert(kind.name().to_owned(), schema);
        }
        properties.insert(FROM.to_owned(), from());
        for each in Part::ALL {
            shared.insert(each.name().to_owned(), part(each));
        }
        // Each once: the tables of the systems point at it.
        let mut own = Map::new();
        for key in shared.keys() {
            let place = json!({ "$ref": format!("#/$defs/{key}") });
            own.insert(key.clone(), place.clone());
            properties.insert(key.clone(), place);
        }
        let own = json!({
            "type": "object",
            "properties": own,
            "additionalProperties": false,
        });
        let systems: Map<String, Value> = Platform::ALL
            .iter()
            .map(|platform| (platform.name().to_owned(), own.clone()))
            .collect();
        properties.insert(
            platform::TABLE.to_owned(),
            json!({
                "type": "object",
                "description": "What the theme has of its own on some systems. It goes before \
                    what the theme says for all of them. On GNOME and KDE their own table goes \
                    before that of linux.",
                "properties": systems,
                "additionalProperties": false,
            }),
        );
    }
    shared.insert("made".to_owned(), made());
    json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "Kyubi theme",
        "type": "object",
        "properties": properties,
        "required": ["name"],
        "additionalProperties": false,
        "$defs": shared,
    })
}

impl JsonSchema for Scheme {
    fn schema_name() -> Cow<'static, str> {
        "Scheme".into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        let plain = json!({ "type": "string", "pattern": COLOUR });
        let colour = json!({ "anyOf": [plain, { "type": "string", "pattern": MADE }] });
        let schema = scheme(&colour, &plain, false);
        // `scheme` makes an object, so the conversion holds.
        Schema::try_from(schema).unwrap_or_default()
    }
}
