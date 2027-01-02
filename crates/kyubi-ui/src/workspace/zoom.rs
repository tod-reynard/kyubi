// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The interface zoom (D170, D1311): `app::ZoomIn`, `app::ZoomOut` and
//! `app::ResetZoom` ask the core what to write and where (`zoom_write`,
//! component 220): `appearance.size.zoom` in the application's file, or in the
//! profile that sets one. `apply_appearance` reads it back and draws
//! everything at it. It is not the zoom of a tab group
//! (`tab_group::ToggleZoom`).

use gpui::{App, BorrowAppContext as _, Context, Window};
use kyubi_core::appearance::{ZoomStep, ZoomWrite, zoom_write};
use kyubi_settings::edit::EditOp;
use kyubi_settings::store::{Context as SettingsContext, Origin, Role, Settings};
use kyubi_settings::write::{Edit, Target};

use super::Workspace;
use super::status::StatusLine;
use crate::settings::SettingsGlobal;

/// The setting's key.
const ZOOM: &str = "appearance.size.zoom";

impl Workspace {
    /// The profile that sets the zoom in force, if any does: the window's or
    /// one it extends.
    fn zoom_owner(&self, cx: &App) -> Option<String> {
        let settings = &cx.try_global::<SettingsGlobal>()?.0;
        match winner(settings, self.window_profile(), ZOOM)? {
            Origin::Profile(name) => Some(name),
            _ => None,
        }
    }

    /// Whether `step` would write anything.
    pub(super) fn zooms(&self, step: ZoomStep, cx: &App) -> bool {
        zoom_write(step, self.zoom.get(), self.zoom_owner(cx).is_some()) != ZoomWrite::Nothing
    }

    /// The zoom for the status line, and whose it is where a profile sets
    /// it.
    fn zoom_said(&self, cx: &App) -> String {
        let now = self.zoom.get();
        match self.zoom_owner(cx) {
            None => format!("Zoom: {now} %"),
            Some(name) if name == self.window_profile() => {
                format!("Zoom: {now} %, this profile's own")
            }
            Some(_) => format!("Zoom: {now} %, from a profile this one extends"),
        }
    }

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
        let owner = self.zoom_owner(cx);
        let (target, op) = match (zoom_write(step, now, owner.is_some()), owner) {
            (ZoomWrite::InProfile(next), Some(name)) => {
                (Target::Profile(name), EditOp::Set(next.into()))
            }
            (ZoomWrite::TakeAway, Some(name)) => (Target::Profile(name), EditOp::Remove),
            (ZoomWrite::InApplication(next), _) => (Target::Application, EditOp::Set(next.into())),
            // The core names a profile only where one sets the zoom.
            (ZoomWrite::Nothing | ZoomWrite::InProfile(_) | ZoomWrite::TakeAway, _) => {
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
        };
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
            target,
            condition: None,
            key: ZOOM.to_owned(),
            op,
        };
        let written = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit));
        match written {
            Ok(()) => {
                self.apply_appearance(window, cx);
                self.status = Some(self.zoom_said(cx).into());
            }
            Err(e) => {
                self.status = Some(StatusLine::failed(format!("The zoom was not saved: {e}")));
            }
        }
        self.data_revision += 1;
        cx.notify();
    }
}

/// Where the value of `key` in force for `profile` comes from, if anything
/// sets it.
fn winner(settings: &Settings, profile: &str, key: &str) -> Option<Origin> {
    let stack = settings.stack(&SettingsContext::Window { profile }).ok()?;
    let layers = stack.inspect(key).ok()?.layers;
    let winner = layers.into_iter().find(|l| l.role == Role::Winner)?;
    Some(winner.origin)
}

/// What sets `key` over the file of `profile`, if anything does.
pub(super) fn held_by(settings: &Settings, profile: &str, key: &str) -> Option<&'static str> {
    match winner(settings, profile, key)? {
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
