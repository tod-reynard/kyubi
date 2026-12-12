// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A settings file in JSONC, hand-edited or synced, through the reading
//! pipeline the store runs on it (`shared/settings.rs` holds the pipeline
//! and its assertions).

#![no_main]

use kyubi_settings::schema::FileFormat;
use libfuzzer_sys::fuzz_target;

#[path = "shared/settings.rs"]
mod settings;

fuzz_target!(|data: &[u8]| settings::run(data, FileFormat::Jsonc));
