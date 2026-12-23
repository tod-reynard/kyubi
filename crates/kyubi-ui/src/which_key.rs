// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The which-key overlay ([ui-and-keyboard.md](../../docs/ui-and-keyboard.md#which-key-overlay)).
//! While a multi-stroke sequence is pending, the view converts GPUI's pending
//! keystrokes and candidate bindings to integers and asks
//! `kyubi_core::keys::which_key` what to show (KT-1 to KT-3). The delay timer
//! only waits (EX-4); when it fires the core is asked again with the elapsed
//! time. The overlay never takes focus.

use std::time::Duration;

use gpui::{
    Context, IntoElement, KeyBinding, ParentElement, Render, Role, SharedString, Styled,
    Subscription, Task, Window, div, prelude::*, relative,
};
use kyubi_core::keys::{EntryLabel, KeyGroup, PendingBinding, WhichKeyEntry};

use crate::theme::{Tokens, scaled};

/// The overlay's show delay, `keyboard.which_key_delay`'s proposed default.
const DELAY_MS: u32 = 300;

/// The core's part of the key-group registry: which-key's names for
/// prefixes. The modules' part follows it ([`crate::features::ModuleKeyGroups`]),
/// so where both name a prefix the core's name is the first, which the core
/// shows (KT-3).
const GROUPS: &[(&str, &str)] = &[
    ("space", "Leader"),
    ("space d", "Docks"),
    ("space d a", "Auto-hide"),
    ("space m", "Move to"),
    ("space l", "Links"),
    ("space w", "Layouts and windows"),
    ("space o", "Open"),
    ("space i", "Invite"),
    ("space b", "Sending to several rooms"),
    ("ctrl-w", "Window"),
    ("g", "Go"),
];

/// One row the overlay draws.
struct Row {
    key: SharedString,
    label: SharedString,
}

/// How long the pending keys have waited.
enum Wait {
    /// None are pending.
    Idle,
    /// They are pending, and the task sleeps for the show delay.
    Waiting { _timer: Task<()> },
    /// The delay is over.
    Over,
}

impl Wait {
    /// How long the keys count as having waited. The timer is asked, never
    /// a clock beside it: Windows may fire a timer a little before its time
    /// is over by the clock, and the overlay would be judged too early and
    /// not looked at again (B346).
    fn elapsed_ms(&self) -> u32 {
        match self {
            Self::Idle | Self::Waiting { .. } => 0,
            Self::Over => DELAY_MS,
        }
    }
}

/// The overlay's state.
pub struct WhichKey {
    tokens: Tokens,
    rows: Option<Vec<Row>>,
    wait: Wait,
    _subscription: Subscription,
}

impl WhichKey {
    /// Starts observing the window's pending input, to draw in `tokens`.
    pub fn new(tokens: Tokens, window: &mut Window, cx: &mut Context<'_, Self>) -> Self {
        let subscription = cx.observe_pending_input(window, |this: &mut Self, window, cx| {
            if window.pending_input_keystrokes().is_some() {
                if matches!(this.wait, Wait::Idle) {
                    // EX-4: the timer waits; the core decides when it fires.
                    let entity = cx.entity().downgrade();
                    let timer = window.spawn(cx, async move |cx| {
                        cx.background_executor()
                            .timer(Duration::from_millis(u64::from(DELAY_MS)))
                            .await;
                        let _updated = cx.update(|window, cx| {
                            if let Some(entity) = entity.upgrade() {
                                entity.update(cx, |this, cx| {
                                    this.wait = Wait::Over;
                                    this.refresh(window, cx);
                                });
                            }
                        });
                    });
                    this.wait = Wait::Waiting { _timer: timer };
                }
            } else {
                this.wait = Wait::Idle;
            }
            this.refresh(window, cx);
        });
        Self {
            tokens,
            rows: None,
            wait: Wait::Idle,
            _subscription: subscription,
        }
    }

    /// Draws in `tokens` from now on: the workspace's, whose settings choose
    /// the theme.
    pub fn draw_in(&mut self, tokens: Tokens, cx: &mut Context<'_, Self>) {
        self.tokens = tokens;
        cx.notify();
    }

    /// What it shows: each hint's key and label.
    #[cfg(test)]
    pub(crate) fn hints(&self) -> Option<Vec<(String, String)>> {
        let rows = self.rows.as_ref()?;
        Some(
            rows.iter()
                .map(|r| (r.key.to_string(), r.label.to_string()))
                .collect(),
        )
    }

    /// The colours it draws in.
    #[cfg(test)]
    pub(crate) fn tokens(&self) -> &Tokens {
        &self.tokens
    }

    fn refresh(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(pending) = window
            .pending_input_keystrokes()
            .map(<[gpui::Keystroke]>::to_vec)
        else {
            self.rows = None;
            cx.notify();
            return;
        };
        let os = cx.platform_info().os;
        let pending_text: Vec<String> = pending.iter().map(|k| k.unparse(os)).collect();
        // Only bindings whose action has a handler on the focused path: a
        // feature module's fragment is bound everywhere, and acts only
        // where its module is active (features-and-mscs.md, Key binding
        // fragments).
        let candidates: Vec<KeyBinding> = window
            .possible_bindings_for_input(&pending)
            .into_iter()
            .filter(|b| window.is_action_available(b.action(), cx))
            .collect();

        // Conversion: keystrokes and actions become integers. Keystroke IDs
        // are assigned in sorted text order, so the core's order by ID is the
        // order by keystroke (KT-3).
        let binding_keys: Vec<Vec<String>> = candidates
            .iter()
            .map(|b| {
                b.keystrokes()
                    .iter()
                    .map(|k| k.inner().unparse(os))
                    .collect()
            })
            .collect();
        let mut keys: Vec<String> = pending_text.clone();
        keys.extend(binding_keys.iter().flatten().cloned());
        // The registry: the core's groups, then the modules'.
        let registry: Vec<(Vec<String>, &'static str)> = GROUPS
            .iter()
            .map(|(prefix, name)| (prefix.split(' ').map(str::to_owned).collect(), *name))
            .chain(
                cx.try_global::<crate::features::ModuleKeyGroups>()
                    .map_or_default(|m| m.groups.clone()),
            )
            .collect();
        keys.extend(
            registry
                .iter()
                .flat_map(|(prefix, _)| prefix.iter().cloned()),
        );
        keys.sort();
        keys.dedup();
        let id = |k: &str| {
            u32::try_from(keys.binary_search_by(|x| x.as_str().cmp(k)).unwrap_or(0)).unwrap_or(0)
        };
        let action_names: Vec<&'static str> =
            candidates.iter().map(|b| b.action().name()).collect();
        let bindings: Vec<PendingBinding> = binding_keys
            .iter()
            .zip(0u32..)
            .map(|(ks, action)| PendingBinding {
                keys: ks.iter().map(|k| id(k)).collect(),
                action,
            })
            .collect();
        let groups: Vec<KeyGroup> = registry
            .iter()
            .zip(0u32..)
            .map(|((prefix, _), name)| KeyGroup {
                prefix: prefix.iter().map(|k| id(k)).collect(),
                name,
            })
            .collect();
        let pending_ids: Vec<u32> = pending_text.iter().map(|k| id(k)).collect();
        let elapsed = self.wait.elapsed_ms();

        // Decision.
        let entries: Option<Vec<WhichKeyEntry>> =
            kyubi_core::keys::which_key(&pending_ids, &bindings, &groups, elapsed, DELAY_MS);

        let docs = cx.action_documentation().clone();
        self.rows = entries.map(|entries| {
            entries
                .into_iter()
                .map(|e| {
                    let key = keys.get(e.next as usize).cloned().unwrap_or_default();
                    let label = match e.label {
                        EntryLabel::Action(a) => {
                            action_names.get(a as usize).map_or_default(|name| {
                                docs.get(name)
                                    .and_then(|d| d.lines().next())
                                    .unwrap_or(name)
                                    .to_owned()
                            })
                        }
                        EntryLabel::Group(g) => registry
                            .get(g as usize)
                            .map_or_default(|(_, n)| (*n).to_owned()),
                        EntryLabel::Unnamed => format!("+{} bindings", e.bindings),
                    };
                    Row {
                        key: key.into(),
                        label: label.into(),
                    }
                })
                .collect()
        });
        if self.rows.is_some() {
            // Keep GPUI's fixed 1 s timeout from cancelling the sequence while
            // the overlay is open.
            let _paused = window.set_pending_input_timeout_paused(&cx.entity(), true, cx);
        }
        cx.notify();
    }
}

impl Render for WhichKey {
    fn render(&mut self, _: &mut Window, _: &mut Context<'_, Self>) -> impl IntoElement {
        let Some(rows) = &self.rows else {
            return div().into_any_element();
        };
        let t = &self.tokens;
        div()
            .id("which-key")
            // A pending key sequence is a status a screen reader can read
            // (ui-and-keyboard.md, Accessibility); each hint names its key.
            .role(Role::Status)
            .aria_label("Pending keys")
            .accessibility_id("kyubi.which_key")
            .absolute()
            .child(crate::paint::overlay_mark())
            .bottom(scaled(33.))
            .left(scaled(12.))
            .right(scaled(12.))
            .max_h(relative(0.6))
            .flex()
            .flex_col()
            .flex_wrap()
            .content_start()
            .p_2()
            .gap_x_6()
            .gap_y_0p5()
            .bg(t.overlay)
            .border_1()
            .border_color(t.border)
            .rounded(crate::theme::RADIUS_OVERLAY)
            .shadow_lg()
            .children(rows.iter().enumerate().map(|(i, r)| {
                div()
                    .id(SharedString::from(format!("which-key-{i}")))
                    .role(Role::ListItem)
                    .aria_label(format!("{}: {}", r.key, r.label))
                    .flex()
                    .flex_row()
                    .gap_3()
                    .child(
                        div()
                            .w(scaled(70.))
                            .font_family(crate::assets::MONO)
                            .text_color(t.accent)
                            .child(r.key.clone()),
                    )
                    .child(div().text_color(t.text).child(r.label.clone()))
            }))
            .into_any_element()
    }
}
