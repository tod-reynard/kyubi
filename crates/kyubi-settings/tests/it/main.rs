// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! File round trips through the format adapters
//! ([configuration.md, Lossless editing](../../../../docs/configuration.md#lossless-editing)).

mod jsonc;
mod lossless;
mod read;
mod render;
mod toml;
mod yaml;
mod yaml_d40;

// The files directly under tests/, in the same binary.
#[path = "../accounts.rs"]
mod accounts;
#[path = "../check.rs"]
mod check;
#[path = "../convert.rs"]
mod convert;
#[path = "../derive.rs"]
mod derive;
#[path = "../examples.rs"]
mod examples;
#[path = "../former_keys.rs"]
mod former_keys;
#[path = "../keymap.rs"]
mod keymap;
#[path = "../look.rs"]
mod look;
#[path = "../profiles.rs"]
mod profiles;
#[path = "../random_stacks.rs"]
mod random_stacks;
#[path = "../readers.rs"]
mod readers;
#[path = "../reformat.rs"]
mod reformat;
#[path = "../registry.rs"]
mod registry;
#[path = "../resolve.rs"]
mod resolve;
#[path = "../rooms.rs"]
mod rooms;
#[path = "../schema.rs"]
mod schema;
#[path = "../shape.rs"]
mod shape;
#[path = "../stack.rs"]
mod stack;
#[path = "../systems.rs"]
mod systems;
#[path = "../text.rs"]
mod text;
#[path = "../theme.rs"]
mod theme;
#[path = "../theme_font.rs"]
mod theme_font;
#[path = "../theme_picture.rs"]
mod theme_picture;
#[path = "../theme_system.rs"]
mod theme_system;
#[path = "../unread.rs"]
mod unread;
#[path = "../unread_any_value.rs"]
mod unread_any_value;
#[path = "../write.rs"]
mod write;
