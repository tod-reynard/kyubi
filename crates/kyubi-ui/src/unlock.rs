// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The window before the first window, on a system without a keyring
//! ([D392](../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md](../../docs/ui-and-keyboard.md#the-passphrase-window)):
//! it asks for the passphrase that opens the keys, or for a new one at the
//! first start, or says why kyubi cannot start.
//!
//! It opens nothing itself but the key file, and hands the opened store to
//! the start that waits for it. What it may ask for is the core's answer
//! (`passphrase_start`, ST-20), and so is whether a new passphrase will do
//! (`check_new_passphrase`, ST-22). The passphrase goes from its masked
//! field to the key file and nowhere else: no value is published, logged or
//! kept.

use std::path::PathBuf;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    Action, AnyElement, App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement as _, IntoElement, ParentElement as _, Render, Role, SharedString,
    StatefulInteractiveElement as _, Styled as _, Task, Window, WindowBounds, WindowHandle,
    WindowOptions, div, px, size,
};
use gpui_base::input::{Input, InputAccessibility, InputState};
use gpui_component::{Root, TitleBar};
use kyubi_core::storage::{PassphraseRefusal, PassphraseStart, check_new_passphrase};
use kyubi_matrix::storage::{KeyFileError, PassphraseStore};
use zeroize::Zeroizing;

use crate::a11y::Pressable as _;
use crate::os_contrast::SystemContrast;
use crate::settings::SettingsGlobal;
use crate::theme::{Look, RADIUS_CONTROL, Tokens, scaled};

/// The window's actions.
pub mod actions {
    gpui::actions!(
        unlock,
        [
            /// Open Kyubi with the passphrase typed, or make the typed one
            /// the new passphrase.
            Submit,
            /// Quit Kyubi without opening it.
            Quit,
        ]
    );
}

/// What takes the opened store, once.
type Opened = Box<dyn FnOnce(PassphraseStore, &mut App)>;

/// The view of the window.
pub struct Unlock {
    start: PassphraseStart,
    data: PathBuf,
    /// The passphrase, and the same once more while a new one is asked for.
    fields: Vec<Entity<InputState>>,
    /// Why the last try did not open the keys.
    said: Option<SharedString>,
    /// Whether a passphrase is being stretched.
    working: bool,
    opened: Option<Opened>,
    /// What has the keys while there is no field, so that the window's own
    /// keys work.
    focus: FocusHandle,
    tokens: Tokens,
}

impl std::fmt::Debug for Unlock {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Unlock")
            .field("working", &self.working)
            .finish_non_exhaustive()
    }
}

/// Opens the window for `start`, over the data directory `data`. `opened`
/// gets the store once a passphrase opened or made the key file; the caller
/// closes this window after it has opened its own, since the last window's
/// end is the application's.
///
/// # Errors
///
/// The task fails when the platform cannot open a window.
pub fn open_window(
    start: PassphraseStart,
    data: PathBuf,
    opened: impl FnOnce(PassphraseStore, &mut App) + 'static,
    cx: &mut App,
) -> Task<anyhow::Result<WindowHandle<Root>>> {
    let bounds = Bounds::centered(None, size(px(520.), px(480.)), cx);
    cx.open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitleBar::title_bar_options()),
            app_owns_titlebar_drag: true,
            ..WindowOptions::default()
        },
        move |window, cx| {
            let view = cx.new(|cx| Unlock::new(start, data, Box::new(opened), window, cx));
            cx.new(|cx| Root::new(view, window, cx))
        },
    )
}

impl Unlock {
    fn new(
        start: PassphraseStart,
        data: PathBuf,
        opened: Opened,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        let names: &[(&'static str, &'static str)] = match start {
            PassphraseStart::AskExisting => &[("Passphrase", "kyubi.unlock.passphrase")],
            PassphraseStart::AskNew => &[
                ("New passphrase", "kyubi.unlock.passphrase"),
                ("The same passphrase again", "kyubi.unlock.again"),
            ],
            PassphraseStart::Refuse => &[],
        };
        let fields: Vec<_> = names
            .iter()
            .map(|(label, id)| masked_field(label, id, window, cx))
            .collect();
        // What the taskbar and the window switcher call it.
        window.set_window_title(crate::notify::APP_NAME);
        let focus = cx.focus_handle();
        let first = fields.first().map(|first| first.read(cx).focus_handle(cx));
        window.focus(first.as_ref().unwrap_or(&focus), cx);
        let tokens = look(window, cx);
        cx.observe_global_in::<SystemContrast>(window, |this, window, cx| {
            this.tokens = look(window, cx);
            cx.notify();
        })
        .detach();
        cx.observe_window_appearance(window, |this, window, cx| {
            this.tokens = look(window, cx);
            cx.notify();
        })
        .detach();
        Self {
            start,
            data,
            fields,
            said: None,
            working: false,
            opened: Some(opened),
            focus,
            tokens,
        }
    }

    /// `unlock::Submit`.
    fn submit(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.working || self.opened.is_none() {
            return;
        }
        let typed: Vec<Zeroizing<String>> = self
            .fields
            .iter()
            .map(|field| Zeroizing::new(field.read(cx).value().to_string()))
            .collect();
        let mut typed = typed.into_iter();
        let Some(passphrase) = typed.next() else {
            return;
        };
        let new = match self.start {
            PassphraseStart::AskExisting => false,
            PassphraseStart::AskNew => true,
            PassphraseStart::Refuse => return,
        };
        if new {
            let alike = typed.next().is_some_and(|again| *again == *passphrase);
            if let Err(why) = check_new_passphrase(passphrase.chars().count(), alike) {
                self.say(refusal(why), cx);
                return;
            }
        }
        self.working = true;
        self.said = None;
        cx.notify();
        let data = self.data.clone();
        // Stretching takes a good part of a second and 64 MiB on purpose.
        let work = cx.background_spawn(async move {
            if new {
                PassphraseStore::create(&data, &passphrase)
            } else {
                PassphraseStore::open(&data, &passphrase)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = work.await;
            let _closed = this.update_in(cx, |this, window, cx| {
                this.answered(outcome, window, cx);
            });
        })
        .detach();
    }

    /// The key file opened, or did not.
    fn answered(
        &mut self,
        outcome: Result<PassphraseStore, KeyFileError>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.working = false;
        for field in &self.fields {
            field.update(cx, |field, cx| field.set_value("", window, cx));
        }
        match outcome {
            Ok(store) => {
                if let Some(opened) = self.opened.take() {
                    // Not inside this view's own update: what follows opens
                    // the main window and closes this one.
                    cx.defer(move |cx| opened(store, cx));
                }
                cx.notify();
            }
            Err(e) => {
                if let Some(first) = self.fields.first() {
                    let handle = first.read(cx).focus_handle(cx);
                    window.focus(&handle, cx);
                }
                self.say(failure(&e), cx);
            }
        }
    }

    fn say(&mut self, text: &'static str, cx: &mut Context<'_, Self>) {
        self.said = Some(text.into());
        cx.notify();
    }

    fn button(
        &self,
        id: &'static str,
        label: &'static str,
        strong: bool,
        action: Box<dyn Action>,
    ) -> AnyElement {
        let t = &self.tokens;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .pressable(id, move |_, window, cx| {
                window.dispatch_action(action.boxed_clone(), cx);
            })
            .cursor_pointer()
            .flex_none()
            .px(scaled(12.))
            .py(scaled(5.))
            .rounded(RADIUS_CONTROL)
            .border_1()
            .border_color(if strong { t.accent } else { t.border })
            .bg(t.surface_raised)
            .when(strong, |d| d.font_weight(gpui::FontWeight::SEMIBOLD))
            .child(label)
            .into_any_element()
    }

    fn field(
        &self,
        label: &'static str,
        field: &Entity<InputState>,
        window: &Window,
        cx: &App,
    ) -> AnyElement {
        let t = &self.tokens;
        let focused = field.read(cx).focus_handle(cx).is_focused(window);
        div()
            .flex()
            .flex_col()
            .gap(scaled(4.))
            .child(
                div()
                    .text_size(scaled(12.))
                    .text_color(t.text_muted)
                    .child(label),
            )
            .child(
                div()
                    .key_context("UnlockPassphrase")
                    .h(scaled(32.))
                    .px(scaled(8.))
                    .flex()
                    .items_center()
                    .rounded(RADIUS_CONTROL)
                    .border_1()
                    .border_color(if focused { t.accent } else { t.border })
                    .bg(t.background)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .child(Input::new(field)),
                    ),
            )
            .into_any_element()
    }
}

/// What the window says above its fields: a heading, then paragraphs.
fn words(start: PassphraseStart) -> (&'static str, &'static [&'static str]) {
    match start {
        PassphraseStart::AskExisting => (
            "Enter your passphrase",
            &["It opens the keys of the accounts on this computer."],
        ),
        PassphraseStart::AskNew => (
            "Choose a passphrase",
            &[
                "This computer has no keyring that Kyubi can use, so a passphrase protects the keys of your accounts. Kyubi asks for it each time it starts.",
                "Use at least 8 characters; several random words are better. A lost passphrase cannot be recovered: you would sign in to your accounts again.",
            ],
        ),
        PassphraseStart::Refuse => (
            "Kyubi cannot open your accounts",
            &[
                "Their keys are in this computer's keyring, and it did not open. Start or unlock the keyring, then start Kyubi again.",
                "Nothing was changed.",
            ],
        ),
    }
}

/// Why a new passphrase will not do.
fn refusal(why: PassphraseRefusal) -> &'static str {
    match why {
        PassphraseRefusal::TooShort => "That is too short: use at least 8 characters.",
        PassphraseRefusal::NotAlike => "The two passphrases are not the same.",
    }
}

/// Why the key file did not open, or was not made.
fn failure(e: &KeyFileError) -> &'static str {
    match e {
        KeyFileError::Closed => "That passphrase does not open your keys.",
        KeyFileError::Damaged => "The file with your keys is damaged. Nothing was changed.",
        KeyFileError::Exists => {
            "Keys have been stored here in the meantime. Start Kyubi again to open them."
        }
        KeyFileError::Accounts => {
            "Accounts have been added here in the meantime. Start Kyubi again to open them."
        }
        KeyFileError::Memory => {
            "There is not enough free memory. Close other programs and try again."
        }
        KeyFileError::Random => "The system gave no random numbers for a key. Try again.",
        KeyFileError::Io(..) => "The file with your keys could not be read or written.",
    }
}

/// A masked field that publishes no value.
fn masked_field(
    label: &'static str,
    id: &'static str,
    window: &mut Window,
    cx: &mut Context<'_, Unlock>,
) -> Entity<InputState> {
    cx.new(|cx| {
        let mut state = InputState::new(window, cx).masked(true);
        state.set_accessibility(
            InputAccessibility::new(Some(Role::TextInput))
                .with_label(Some(label.into()))
                .with_accessibility_id(Some(id.into()))
                .with_value_exposed(false),
        );
        state
    })
}

/// The colours the settings ask for, applied to the window with its zoom.
fn look(window: &mut Window, cx: &mut App) -> Tokens {
    let setting = cx
        .try_global::<SettingsGlobal>()
        .and_then(|settings| {
            settings
                .0
                .stack(&kyubi_settings::store::Context::Window {
                    profile: kyubi_core::settings::DEFAULT_PROFILE,
                })
                .ok()
        })
        .and_then(|stack| stack.group::<kyubi_settings::groups::Appearance>().ok())
        .unwrap_or_default();
    let look = Look::wanted(&setting, window, cx);
    crate::theme::apply_to_components(look, setting.zoom, window, cx);
    Tokens::with_expansion(look, setting.expand_palette)
}

impl Render for Unlock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        crate::a11y::Pressables::begin_frame(window, cx);
        let t = &self.tokens;
        let (heading, paragraphs) = words(self.start);
        let refused = self.start == PassphraseStart::Refuse;
        let submit = match (self.start, self.working) {
            (_, true) => "Opening",
            (PassphraseStart::AskNew, false) => "Use this passphrase",
            _ => "Open Kyubi",
        };
        let labels = ["Passphrase", "The same again"];
        div()
            .id("unlock")
            .role(Role::Dialog)
            .aria_label(heading)
            .accessibility_id("kyubi.unlock")
            .key_context("Unlock")
            .track_focus(&self.focus)
            .on_action(cx.listener(|this, _: &actions::Submit, window, cx| {
                this.submit(window, cx);
            }))
            .on_action(cx.listener(|_, _: &actions::Quit, _, cx| cx.quit()))
            .size_full()
            .flex()
            .flex_col()
            .bg(t.surface)
            .text_color(t.text)
            .text_size(scaled(crate::theme::TEXT))
            .child(TitleBar::new())
            .child(
                div()
                    .flex_1()
                    .p(scaled(28.))
                    .flex()
                    .flex_col()
                    .gap(scaled(14.))
                    .child(
                        div()
                            .id("unlock-heading")
                            .role(Role::Heading)
                            .aria_label(heading)
                            .text_size(scaled(19.))
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(heading),
                    )
                    .children(
                        paragraphs
                            .iter()
                            .map(|text| div().text_color(t.text_muted).child(*text)),
                    )
                    .children(
                        self.fields
                            .iter()
                            .zip(labels)
                            .map(|(field, label)| self.field(label, field, window, cx)),
                    )
                    .when_some(self.said.clone(), |d, said| {
                        d.child(
                            div()
                                .id("unlock-said")
                                .role(Role::Alert)
                                .aria_label(said.clone())
                                .text_color(t.danger)
                                .child(said),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .gap(scaled(8.))
                            .when(!refused, |d| {
                                d.child(self.button(
                                    "kyubi.unlock.submit",
                                    submit,
                                    true,
                                    Box::new(actions::Submit),
                                ))
                            })
                            .child(self.button(
                                "kyubi.unlock.quit",
                                "Quit",
                                refused,
                                Box::new(actions::Quit),
                            )),
                    ),
            )
    }
}

#[cfg(test)]
mod tests;
