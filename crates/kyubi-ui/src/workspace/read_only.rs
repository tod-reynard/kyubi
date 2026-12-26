// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! What a panel of a read-only room shows and refuses (D350,
//! [accounts-and-crypto.md, Never sending from the wrong account](../../../../docs/accounts-and-crypto.md#never-sending-from-the-wrong-account)).
//!
//! Where `composer.read_only` is on for the room, a timeline and a thread
//! panel draw a line in place of the composer, which says so, names the
//! account and opens its settings. A draft written before is kept and
//! comes back with the composer. The actions that would write there say why
//! they do nothing.
//!
//! None of this is the guard: the account's actor asks the core before it
//! sends anything (`kyubi_matrix::account::read_only`), whatever is drawn
//! here, and refuses also while the setting cannot be read, which a panel
//! does not show.

use gpui::{
    AnyElement, Context, Focusable as _, InteractiveElement as _, IntoElement as _,
    ParentElement as _, Role, SharedString, StatefulInteractiveElement as _, Styled as _, Window,
    div,
};
use kyubi_core::layout::PanelId;
use kyubi_matrix::account::room_settings::LookupFor;

use super::badges::Badged as _;
use super::identity::Element;
use super::key_tip::Words;
use super::navigator_view::id_wrap;
use super::timeline_view::click_all;
use super::{PanelKind, Workspace, room_settings};
use crate::a11y::Pressable as _;
use crate::accounts::Reader;
use crate::assets::{Icon, icon};
use crate::theme::{OUTLINE, RADIUS_CONTROL, scaled, spaced};

/// What the status line says of an action that would write in a read-only
/// room.
pub(super) const REFUSED: &str = "Refused: this account only reads here (composer.read_only)";

/// The line in place of the composer.
fn notice(name: &str) -> String {
    format!("Read-only as {name}")
}

impl Workspace {
    /// Whether `panel` shows a room its account only reads, by the setting's
    /// value as the account's actor last resolved it for the room, or since
    /// the account is out of it (D438).
    pub(super) fn reads_only(&self, panel: PanelId) -> bool {
        self.is_out_of(panel) || self.read_only_by_setting(panel)
    }

    /// Whether the setting says so.
    pub(super) fn read_only_by_setting(&self, panel: PanelId) -> bool {
        match self.panel_kind(panel) {
            PanelKind::Timeline(account, room) => {
                self.features.read_only(account, room, LookupFor::Room)
            }
            PanelKind::Thread(account, room, _) => {
                self.features.read_only(account, room, LookupFor::Thread)
            }
            _ => false,
        }
    }

    /// Says in the status line that `panel`'s account only reads there, if
    /// so.
    pub(super) fn refuse_read_only(&mut self, panel: PanelId, cx: &mut Context<'_, Self>) -> bool {
        if self.is_out_of(panel) {
            self.refuse("Refused: this account is no longer in the room", cx);
            return true;
        }
        let refused = self.read_only_by_setting(panel);
        if refused {
            self.refuse(REFUSED, cx);
        }
        refused
    }

    /// Takes the focus out of a composer that is no longer drawn, because
    /// its room became read-only, and gives it to the panel.
    pub(super) fn leave_read_only(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let panel = self.layout.focused_panel();
        if !self.reads_only(panel) {
            return;
        }
        let composer = match self.panel_kind(panel) {
            PanelKind::Thread(..) => self.thread_composer(panel),
            _ => self.composers.get(&panel.raw()).cloned(),
        };
        if composer.is_some_and(|c| c.read(cx).focus_handle(cx).is_focused(window)) {
            self.sync_focus(window, cx);
        }
    }

    /// The line a read-only room's panel draws in place of its composer.
    /// `view` names the panel's kind in the accessibility IDs.
    pub(super) fn render_read_only(&self, view: &str, p: u64, account: usize) -> AnyElement {
        let t = &self.tokens;
        let Some(model) = self.accounts.get(account) else {
            return div().into_any_element();
        };
        let label = "This room’s settings";
        let open = room_settings::actions::OpenSettings::default();
        let settings = div()
            .id(SharedString::from(format!("read-only-settings-{p}")))
            .debug_selector(|| format!("read-only-settings-{p}"))
            .role(Role::Button)
            .aria_label(label)
            .key_tipped(self.badge_tip(Words::say(label), Some(p), Box::new(open.clone())))
            .pressable(
                format!("kyubi.panel.{view}.{p}.read_only.settings"),
                click_all(p, vec![Box::new(open)]),
            )
            .cursor_pointer()
            .flex_none()
            .size(scaled(26.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(RADIUS_CONTROL)
            .hover(|d| d.bg(t.hover))
            .child(icon(Icon::Settings, 15.).text_color(t.text_muted));
        div()
            .flex_none()
            .px(scaled(14.))
            .pt(spaced(6.))
            .pb(spaced(10.))
            .child(
                div()
                    .id(SharedString::from(format!("read-only-{p}")))
                    .role(Role::Status)
                    .aria_label(format!(
                        "{}. Nothing is sent from here.",
                        notice(model.name(Reader::Tree))
                    ))
                    .accessibility_id(format!("kyubi.panel.{view}.{p}.read_only"))
                    .debug_selector(|| format!("read-only-{p}"))
                    .min_h(scaled(40.))
                    .pl(scaled(13.))
                    .pr(scaled(7.))
                    .py(spaced(6.))
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(9.))
                    .rounded(RADIUS_CONTROL)
                    .border(OUTLINE)
                    .border_color(t.divider)
                    .text_size(scaled(13.5))
                    .text_color(t.text_muted)
                    .child(self.account_avatar(account, 18., Element::ComposerAvatar))
                    .child(icon(Icon::Eye, 13.).text_color(t.text_muted))
                    .child(div().flex_1().min_w_0().child(id_wrap(
                        &notice(model.name(Reader::Eye)),
                        model.drawn_id().as_slice(),
                        &format!("read-only-{p}-text"),
                    )))
                    .child(settings),
            )
            .into_any_element()
    }
}
