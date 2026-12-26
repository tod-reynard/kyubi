// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Vim's keys were a setting beside the keymap preset, `keymap.modal`, for
//! three days before they became a preset (D566). Whoever turned them on then
//! has them still.

use std::sync::LazyLock;

use crate::edit::{EditError, EditOp, SettingEdit};
use crate::read::{Section, normalise};
use crate::registry::{Registry, SettingMeta};
use crate::schema::FileFormat;
use crate::store::{FileId, Settings, parse};
use crate::write::{Edit, Target, WriteError, read_text, write_atomic};

/// The settings that are gone: whether Vim's keys were on, and where they
/// worked.
const OLD: [&str; 2] = ["keymap.modal", "keymap.modal_scope"];

/// What took their place.
const PRESET: &str = "keymap.preset";

/// The two as settings of the application that hold any value, which is all
/// that reading and editing them takes.
static METAS: LazyLock<Option<[SettingMeta; 2]>> = LazyLock::new(|| {
    let registry = Registry::collect().ok()?;
    let preset = registry.get(PRESET)?;
    Some(OLD.map(|key| SettingMeta {
        key,
        check: |_| Ok(()),
        ..*preset
    }))
});

/// `text` without the old settings, and whether Vim's keys were on. `None`
/// where it has none of them.
fn without(text: &str, format: FileFormat) -> Result<Option<(String, bool)>, EditError> {
    let Some(metas) = &*METAS else {
        return Ok(None);
    };
    let registry = Registry::of(metas);
    let kind = FileId::Application.kind();
    let (root, _) = parse(text, format).map_err(|_syntax| EditError::Syntax)?;
    let read = normalise(&root, text, kind, &registry);
    let Some(values) = read.top().filter(|values| !values.is_empty()) else {
        return Ok(None);
    };
    let vim = values.get(OLD[0]).and_then(|v| v.as_str()) == Some("vim");
    let mut out = text.to_owned();
    for key in values.keys() {
        let edit = SettingEdit {
            section: Section::top(),
            key,
            op: EditOp::Remove,
        };
        out = match format {
            FileFormat::Jsonc => crate::jsonc::edit(&out, kind, &registry, &edit)?,
            FileFormat::Toml => crate::toml::edit(&out, kind, &registry, &edit)?,
            FileFormat::Yaml => crate::yaml::edit(&out, kind, &registry, &edit)?,
        };
    }
    Ok(Some((out, vim)))
}

impl Settings {
    /// Takes the old settings of Vim's keys out of the application file, and
    /// chooses the `vim` preset where they were on. Whether they were.
    ///
    /// # Errors
    ///
    /// The file cannot be edited. It is left as it was, and the old settings
    /// are reported as unknown ones.
    pub fn fold_old_keys(&mut self) -> Result<bool, WriteError> {
        let id = FileId::Application;
        let Some((path, format)) = self
            .file(&id)
            .and_then(|file| Some((file.path.clone()?, file.format?)))
        else {
            return Ok(false);
        };
        // The preset is set only where the old settings can go, or the next
        // start would set it again.
        let found = read_text(&path)?.map(|text| without(&text, format));
        let Some((_, vim)) = found.transpose()?.flatten() else {
            return Ok(false);
        };
        if vim {
            self.write(&Edit {
                target: Target::Application,
                condition: None,
                key: PRESET.to_owned(),
                op: EditOp::Set("vim".into()),
            })?;
        }
        if let Some(text) = read_text(&path)?
            && let Some((text, _)) = without(&text, format)?
        {
            write_atomic(&path, &text)?;
            self.record_write(&id, crate::write::hash(&text))?;
        }
        Ok(vim)
    }
}
