// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The interface zoom (D170): `app::ZoomIn`, `app::ZoomOut` and
//! `app::ResetZoom` ask the core for the next zoom (`zoom_after`, ZM-1 to
//! ZM-6) and write it to the window's profile as `appearance.size.zoom`.
//! `apply_appearance` reads it back and draws everything at it. It is not
//! the zoom of a tab group (`tab_group::ToggleZoom`).

use gpui::{BorrowAppContext as _, Context, Window};
use kyubi_core::appearance::{ZoomStep, zoom_after};
use kyubi_settings::edit::EditOp;
use kyubi_settings::store::{Context as SettingsContext, Origin, Role};
use kyubi_settings::write::{Edit, Target};

use super::Workspace;
use super::status::StatusLine;
use crate::settings::SettingsGlobal;

/// The setting's key.
const ZOOM: &str = "appearance.size.zoom";

impl Workspace {
    /// Carries out one zoom action and says the zoom in the status line. A
    /// zoom that a policy, the command line or the session holds is left as
    /// it is, and nothing is written.
    pub(super) fn zoom_by(
        &mut self,
        step: ZoomStep,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let now = self.zoom.get();
        let next = zoom_after(now, step);
        if next == now {
            self.status = Some(
                match step {
                    ZoomStep::In => format!("Zoom: {now} %, the largest"),
                    ZoomStep::Out => format!("Zoom: {now} %, the smallest"),
                    ZoomStep::Reset => format!("Zoom: {now} %"),
                }
                .into(),
            );
            cx.notify();
            return;
        }
        if !cx.has_global::<SettingsGlobal>() {
            self.refuse("Refused: settings are not loaded", cx);
            return;
        }
        if let Some(holder) = held_by(
            &cx.global::<SettingsGlobal>().0,
            self.window_profile(),
            ZOOM,
        ) {
            self.status = Some(format!("Refused: {holder} holds the zoom at {now} %").into());
            cx.notify();
            return;
        }
        let edit = Edit {
            target: Target::Profile(self.window_profile().to_owned()),
            condition: None,
            key: ZOOM.to_owned(),
            op: EditOp::Set(serde_json::Value::from(next)),
        };
        let written = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit));
        match written {
            Ok(()) => {
                self.apply_appearance(window, cx);
                self.status = Some(format!("Zoom: {} %", self.zoom.get()).into());
            }
            Err(e) => {
                self.status = Some(StatusLine::failed(format!("The zoom was not saved: {e}")));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }
}

/// What sets `key` over the file of `profile`, if anything does.
pub(super) fn held_by(
    settings: &kyubi_settings::store::Settings,
    profile: &str,
    key: &str,
) -> Option<&'static str> {
    let stack = settings.stack(&SettingsContext::Window { profile }).ok()?;
    let layers = stack.inspect(key).ok()?.layers;
    let winner = layers.into_iter().find(|l| l.role == Role::Winner)?;
    match winner.origin {
        Origin::Session => Some("this session"),
        Origin::CommandLine => Some("the command line"),
        Origin::UserPolicy | Origin::MachinePolicy | Origin::Derived => Some("a policy"),
        Origin::Application
        | Origin::Profile(_)
        | Origin::Account(_)
        | Origin::Space(_)
        | Origin::Room(_)
        | Origin::LostBase => None,
    }
}
