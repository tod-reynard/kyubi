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
    Action, App, Context, FontWeight, IntoElement, KeyBinding, ParentElement, Render, Role,
    SharedString, Styled, Subscription, Task, WeakEntity, Window, div, prelude::*, relative,
};
use kyubi_core::keys::{EntryLabel, KeyGroup, PendingBinding, WhichKeyEntry};
use kyubi_settings::groups::WhichKeyDelay;

use crate::accounts::Text;
use crate::assets::{Icon, icon};
use crate::features::{PaletteOffer, palette_offer};
use crate::palette::catalogue::words_for;
use crate::theme::{OUTLINE, Tokens, scaled, shape::Depth as _, spaced};
use crate::workspace::Workspace;
use crate::workspace::buttons_actions::PressButton;
use crate::workspace::key_tip::key_cap;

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
    ("space g", "Show in the network map"),
    ("space i", "Invite"),
    ("space b", "Sending to several rooms"),
    ("ctrl-w", "Window"),
    ("b", "Buttons of the message"),
    ("g", "Go"),
];

/// One row the overlay draws.
struct Row {
    key: SharedString,
    label: SharedString,
    /// The same for the accessibility tree.
    said: SharedString,
    /// Whether the key is followed by others, which `label` names.
    more: bool,
}

/// The width of one entry: a key and a line of words. The overlay has as
/// many beside each other as fit.
const ENTRY: f32 = 330.;

/// What a key that runs `action` does, in plain words: the command
/// palette's (D165), a module's own, or for an action neither names the
/// first sentence of its documentation.
fn words(action: &dyn Action, window: &Window, cx: &App) -> String {
    let name = action.name();
    if let PaletteOffer::Module { title, .. } = palette_offer(name, window, cx) {
        return title.to_owned();
    }
    words_for(action).unwrap_or_else(|| {
        cx.action_documentation()
            .get(name)
            .map_or_else(|| name.to_owned(), |doc| first_sentence(doc))
    })
}

/// The first sentence of a documentation comment, on one line, without its
/// full stop and code marks.
fn first_sentence(doc: &str) -> String {
    let paragraph = doc.trim().split("\n\n").next().unwrap_or_default();
    let line = paragraph.split_whitespace().collect::<Vec<_>>().join(" ");
    let sentence = line.split(". ").next().unwrap_or_default();
    sentence.trim_end_matches('.').replace('`', "")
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
    fn elapsed_ms(&self, delay: WhichKeyDelay) -> u32 {
        match self {
            Self::Idle | Self::Waiting { .. } => 0,
            Self::Over => delay.get(),
        }
    }
}

/// The overlay's state.
pub struct WhichKey {
    tokens: Tokens,
    rows: Option<Vec<Row>>,
    /// The keys pressed so far, and what they stand for if they have a name.
    keys: SharedString,
    pending: Option<SharedString>,
    wait: Wait,
    workspace: WeakEntity<Workspace>,
    /// `controls.keyboard.which_key_delay`.
    delay: WhichKeyDelay,
    _subscription: Subscription,
}

impl WhichKey {
    /// Starts observing the window's pending input, to draw in `tokens` what
    /// the keys do in `workspace`.
    pub fn new(
        tokens: Tokens,
        workspace: WeakEntity<Workspace>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let subscription = cx.observe_pending_input(window, |this: &mut Self, window, cx| {
            if window.pending_input_keystrokes().is_some() {
                if matches!(this.wait, Wait::Idle) {
                    // EX-4: the timer waits; the core decides when it fires.
                    let entity = cx.entity().downgrade();
                    let delay = Duration::from_millis(u64::from(this.delay.get()));
                    let timer = window.spawn(cx, async move |cx| {
                        cx.background_executor().timer(delay).await;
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
            keys: SharedString::default(),
            pending: None,
            wait: Wait::Idle,
            workspace,
            delay: WhichKeyDelay::default(),
            _subscription: subscription,
        }
    }

    /// Draws in `tokens` from now on: the workspace's, whose settings choose
    /// the theme.
    pub fn draw_in(&mut self, tokens: Tokens, cx: &mut Context<'_, Self>) {
        self.tokens = tokens;
        cx.notify();
    }

    /// Whether it is drawn, over the lower part of the window.
    pub(crate) const fn shown(&self) -> bool {
        self.rows.is_some()
    }

    /// Waits for `delay` from the next sequence on.
    pub fn wait_for(&mut self, delay: WhichKeyDelay) {
        self.delay = delay;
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
        // The buttons a bot put under the selected message are called by
        // their names, and keys for more than there are left out (D921).
        let buttons = self
            .workspace
            .upgrade()
            .map_or_else(Vec::new, |workspace| workspace.read(cx).buttons_in_reach());
        let nth = |action: &dyn Action| {
            let press = action.as_any().downcast_ref::<PressButton>()?;
            press.nth.checked_sub(1)
        };
        let pending_text: Vec<String> = pending.iter().map(|k| k.unparse(os)).collect();
        // Only bindings whose action has a handler on the focused path: a
        // feature module's fragment is bound everywhere, and acts only
        // where its module is active (features-and-mscs.md, Key binding
        // fragments).
        let candidates: Vec<KeyBinding> = window
            .possible_bindings_for_input(&pending)
            .into_iter()
            .filter(|b| window.is_action_available(b.action(), cx))
            .filter(|b| nth(b.action()).is_none_or(|nth| nth < buttons.len().max(1)))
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
        let elapsed = self.wait.elapsed_ms(self.delay);

        // Decision.
        let entries: Option<Vec<WhichKeyEntry>> = kyubi_core::keys::which_key(
            &pending_ids,
            &bindings,
            &groups,
            elapsed,
            self.delay.get(),
        );

        // Where nothing that acts here goes on from the keys there is no
        // list to show: nothing covers the window, and a sequence GPUI
        // would let run out does.
        let entries = entries.filter(|entries| !entries.is_empty());
        self.rows = entries.map(|entries| {
            entries
                .into_iter()
                .map(|e| {
                    let key = keys.get(e.next as usize).cloned().unwrap_or_default();
                    let label = match e.label {
                        EntryLabel::Action(a) => candidates
                            .get(a as usize)
                            .map(KeyBinding::action)
                            .map_or_else(
                                || String::new().into(),
                                |action| {
                                    let button = nth(action).and_then(|nth| buttons.get(nth));
                                    let named = button.cloned();
                                    named.unwrap_or_else(|| Text::from(words(action, window, cx)))
                                },
                            ),
                        EntryLabel::Group(g) => registry
                            .get(g as usize)
                            .map_or_default(|(_, n)| (*n).to_owned())
                            .into(),
                        EntryLabel::Unnamed => format!("{} more keys", e.bindings).into(),
                    };
                    Row {
                        key: key.into(),
                        label: label.drawn.into(),
                        said: label.label.into(),
                        more: !matches!(e.label, EntryLabel::Action(_)),
                    }
                })
                .collect()
        });
        let prefix = pending_text.join(" ");
        self.pending = registry
            .iter()
            .find(|(keys, _)| *keys == pending_text)
            .map(|(_, name)| SharedString::from(*name));
        self.keys = prefix.into();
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
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap(scaled(8.))
            .px(scaled(14.))
            .py(spaced(10.))
            .bg(t.overlay)
            .border(OUTLINE)
            .border_color(t.border)
            .rounded(crate::theme::RADIUS_OVERLAY)
            .floats()
            .child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(8.))
                    .child(key_cap(t, &self.keys))
                    .children(self.pending.clone().map(|name| {
                        div()
                            .text_size(scaled(12.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(t.text_muted)
                            .child(name)
                    })),
            )
            .child(
                div()
                    .flex()
                    .flex_row()
                    .flex_wrap()
                    .gap_x(scaled(16.))
                    .gap_y(scaled(4.))
                    .children(rows.iter().enumerate().map(|(i, r)| entry(t, i, r))),
            )
            .into_any_element()
    }
}

/// One entry: the key in a cap, in a column of its own so that the words
/// start on one line, and a mark on a key that others follow.
fn entry(t: &Tokens, i: usize, row: &Row) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("which-key-{i}")))
        .role(Role::ListItem)
        .aria_label(format!("{}: {}", row.key, row.said))
        .w(scaled(ENTRY))
        .flex()
        .flex_row()
        .items_center()
        .gap(scaled(10.))
        .child(
            div()
                .flex_none()
                .min_w(scaled(52.))
                .flex()
                .flex_row()
                .child(key_cap(t, &row.key)),
        )
        .child(
            div()
                .min_w_0()
                .text_color(if row.more { t.accent } else { t.text })
                .child(row.label.clone()),
        )
        .when(row.more, |d| {
            d.child(icon(Icon::ChevronRight, 12.).text_color(t.accent))
        })
}

#[cfg(test)]
mod tests {
    use kyubi_settings::groups::KeymapPreset;

    use super::first_sentence;
    use crate::palette::catalogue::words_for;

    /// Every sequence of keys of every preset says in plain words what it
    /// does, and not with its action's documentation.
    #[test]
    fn every_sequence_has_words() {
        let mut without = Vec::new();
        for preset in [
            KeymapPreset::Kyubi,
            KeymapPreset::Standard,
            KeymapPreset::Vim,
        ] {
            for bound in crate::keymap::defaults(preset) {
                if bound.keystrokes.contains(' ') && words_for(&*bound.action).is_none() {
                    without.push((bound.keystrokes, bound.action.name()));
                }
            }
        }
        assert_eq!(without, vec![]);
    }

    #[test]
    fn an_action_without_words_says_its_first_sentence() {
        let doc = "Open a `details` block,\nor close it. With no arguments,\nall.\n\nMore.";
        assert_eq!(first_sentence(doc), "Open a details block, or close it");
        assert_eq!(first_sentence("Go."), "Go");
        assert_eq!(first_sentence(""), "");
    }
}
