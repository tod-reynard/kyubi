// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What the system wishes of every program and how far
//! `appearance.accessibility` lets it count (D1220): less motion, less
//! transparency, larger text, scroll bars that stay, and more than colour to
//! tell things apart.
//!
//! The core decides each (`kyubi_core::system_looks`); this converts the
//! settings and tells GPUI, which asks no system for less motion itself
//! (B1580). GPUI and the components keep one answer for the whole program, so
//! of two windows with profiles that differ the last to apply its own wins
//! (Q424).

use gpui::App;
use gpui_component::scroll::ScrollbarMode;
use kyubi_core::see_through::Transparency;
use kyubi_core::system_looks::{self, BarsShow, Follow, Seen};
use kyubi_settings::groups::{FollowSystem, ScrollBars};

use super::Wanted;
use crate::os_window;

/// The setting as the core has it.
pub(super) const fn follow(setting: FollowSystem) -> Follow {
    match setting {
        FollowSystem::System => Follow::System,
        FollowSystem::On => Follow::On,
        FollowSystem::Off => Follow::Off,
    }
}

impl Wanted {
    /// How large everything is drawn, in percent of its usual size: the zoom
    /// and the system's text size together.
    pub(crate) fn drawn_size(&self, cx: &App) -> u32 {
        system_looks::drawn_size(
            self.appearance.zoom.get(),
            os_window::now(cx).text_size,
            self.accessibility.follow_text_scale,
        )
    }

    /// Whether a mark that differs from another by its colour alone differs
    /// by more than that.
    pub(crate) fn tells_without_colour(&self, cx: &App) -> bool {
        system_looks::follows(
            follow(self.accessibility.differentiate_without_colour),
            os_window::now(cx).without_colour,
        )
    }

    /// What counts of the system's word on transparency. `own` is whether
    /// what is asked about is the user's own.
    pub(crate) fn transparency(&self, os: Transparency, own: bool) -> Seen {
        system_looks::transparency(follow(self.accessibility.reduce_transparency), os, own)
    }

    /// Has GPUI hold still, or not, and scroll bars show, as it is wanted.
    pub(crate) fn tell_gpui(&self, cx: &mut App) {
        let less = system_looks::follows(
            follow(self.accessibility.reduce_motion),
            os_window::now(cx).less_motion,
        );
        if cx.reduce_motion() != less {
            cx.set_reduce_motion(less);
        }
        let mode = self.scroll_bars(cx);
        if gpui_component::Theme::global(cx).scrollbar_mode != mode {
            gpui_component::Theme::set_scrollbar_mode(mode, cx);
        }
    }

    fn scroll_bars(&self, cx: &App) -> ScrollbarMode {
        let setting = match self.accessibility.scrollbars {
            ScrollBars::System => system_looks::ScrollBars::System,
            ScrollBars::Overlay => system_looks::ScrollBars::Overlay,
            ScrollBars::Always => system_looks::ScrollBars::Always,
        };
        let windows = cfg!(windows);
        // As `gpui-component` 1.0.0 has them by itself
        // (`theme/mod.rs`, `system_scrollbar_mode`).
        let system = match (cx.should_auto_hide_scrollbars(), windows) {
            (true, false) => BarsShow::Scrolling,
            (false, true) => BarsShow::Always,
            (true, true) | (false, false) => BarsShow::Hover,
        };
        match system_looks::bars_show(setting, system, windows) {
            BarsShow::Scrolling => ScrollbarMode::Scrolling,
            BarsShow::Hover => ScrollbarMode::Hover,
            BarsShow::Always => ScrollbarMode::Always,
        }
    }
}
