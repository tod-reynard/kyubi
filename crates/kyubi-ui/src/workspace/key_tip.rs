// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The tooltip of a button, which ends with the key of what the button does
//! (D170). The key is read when the tooltip opens, from the keymap in force
//! where the button acts, so a keymap reloaded while the button is on screen
//! shows its new key, and no frame pays for a tooltip nobody opens.

use std::rc::Rc;

use gpui::{
    Action, AnyView, App, AppContext as _, Div, EmptyView, FocusHandle, FontWeight, SharedString,
    Window, div, prelude::*,
};
use gpui_component::tooltip::Tooltip;

use super::Workspace;
use super::id_draw::{self, Drawn};
use super::navigator_view::{Tip, id_ranges};
use crate::a11y::shortcut;
use crate::theme::shape::Depth as _;
use crate::theme::{OUTLINE, RADIUS_SMALL, Tokens, fonts, scaled, spaced};

/// A key, or keys pressed in turn, as a small cap.
pub(crate) fn key_cap(tokens: &Tokens, keys: &str) -> Div {
    div()
        .flex_none()
        .px(scaled(5.))
        .py(spaced(1.))
        .rounded(RADIUS_SMALL)
        .border(OUTLINE)
        .border_color(tokens.divider)
        .bg(tokens.surface_raised)
        .font_family(fonts::code())
        .text_size(scaled(10.5))
        .text_color(tokens.text_muted)
        .child(keys.to_owned())
}

/// How a button with words looks.
pub(crate) trait ButtonLook: Styled + InteractiveElement + FluentBuilder + Sized {
    /// `strong` is the one answer of a question or dialog that carries on,
    /// which is filled. No button has an outline in the theme's accent
    /// colour, which would be taken for the focus ring (D694).
    #[must_use]
    fn button_look(self, t: &Tokens, strong: bool) -> Self {
        let (fill, line, pointed) = if strong {
            (t.accent, t.accent, t.accent.opacity(POINTED))
        } else {
            (t.surface_raised, t.divider, t.hover)
        };
        self.border(OUTLINE)
            .stands_out(false)
            .border_color(line)
            .bg(fill)
            .hover(|d| d.bg(pointed))
            .text_size(scaled(12.5))
            .when(strong, |d| {
                d.text_color(t.on_accent).font_weight(FontWeight::SEMIBOLD)
            })
    }
}

impl<E: Styled + InteractiveElement + FluentBuilder> ButtonLook for E {}

/// How much of its fill a strong button keeps under the pointer.
const POINTED: f32 = 0.88;

/// The tooltip of a button that is no workspace's: `words`, then `keys`.
pub(crate) fn plain_tip(
    tokens: Tokens,
    words: SharedString,
    keys: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| {
        let (tokens, words, keys) = (tokens.clone(), words.clone(), keys.clone());
        let tooltip = Tooltip::element(move |_, _| {
            div()
                .flex()
                .flex_row()
                .items_center()
                .gap(scaled(8.))
                .child(crate::emoji::text(words.clone()))
                .children(keys.as_ref().map(|keys| key_cap(&tokens, keys)))
        })
        .build(window, cx);
        cx.new(|_| Tip(tooltip)).into()
    }
}

/// What a button's tooltip says before its key.
pub(super) enum Words {
    /// What the button does, or whom it stands for: always shown.
    Say(Drawn),
    /// The word drawn on the button itself: said again only to stand
    /// beside a key, so a button with no key has no tooltip.
    OnButton(SharedString),
}

impl Words {
    /// Words that name no identifier.
    pub(super) fn say(text: impl Into<SharedString>) -> Self {
        Self::Say(id_draw::tip_text(&text.into(), &[]))
    }

    /// Words with each of `ids` in them drawn as an identifier (D123, D124,
    /// D130).
    pub(super) fn naming(text: &str, ids: &[&str]) -> Self {
        Self::Say(id_draw::tip_text(text, &id_ranges(text, ids)))
    }
}

/// The actions a button stands for, the one to name first: most have one,
/// and a space's tab has the keys of its place too.
pub(super) type Acts = Vec<Box<dyn Action>>;

/// A button's tooltip with the key it names, for
/// [`Badged::key_tipped`](super::badges::Badged::key_tipped), which shows
/// that key on the button too while its modifier is held (D861).
pub(super) struct KeyTip {
    /// The tooltip alone, for one of several buttons whose key acts on one
    /// of them, such as a row's: a badge on each would be wrong.
    pub(super) tip: Rc<TipView>,
    /// Where the focus is when the key does what the button does.
    pub(super) places: Rc<[FocusHandle]>,
    /// What the button does.
    pub(super) acts: Rc<dyn Fn(&App) -> Acts>,
}

/// What builds a tooltip.
type TipView = dyn Fn(&mut Window, &mut App) -> AnyView;

impl KeyTip {
    /// The key does the same wherever in the window the focus is: it acts
    /// on the window, or on the one navigator there is.
    pub(super) fn acting_anywhere(self, workspace: &Workspace) -> Self {
        Self {
            places: workspace.focused_place().into(),
            ..self
        }
    }

    /// The tooltip without the badge.
    pub(super) fn alone(self) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        move |window, cx| (self.tip)(window, cx)
    }
}

impl Workspace {
    /// The tooltip of a button that does `action`, in `panel` when it acts
    /// on one and in the focused panel otherwise, for
    /// [`Badged::key_tipped`](super::badges::Badged::key_tipped), which
    /// gives the button the key's badge as well.
    pub(super) fn badge_tip(
        &self,
        words: Words,
        panel: Option<u64>,
        action: Box<dyn Action>,
    ) -> KeyTip {
        self.badge_tip_for(words, panel, move |_| vec![action.boxed_clone()])
    }

    /// [`Self::badge_tip`] of a button whose actions only the app can build,
    /// such as a module's, or that has several.
    pub(super) fn badge_tip_for(
        &self,
        words: Words,
        panel: Option<u64>,
        acts: impl Fn(&App) -> Acts + 'static,
    ) -> KeyTip {
        let focused = self.layout.focused_panel().raw();
        let own = self.focus_handles.get(&panel.unwrap_or(focused)).cloned();
        self.badge_tip_in(words, own.into_iter().collect(), acts)
    }

    /// [`Self::badge_tip`] without a badge, for one of several buttons whose
    /// key acts on one of them, such as a row's.
    pub(super) fn key_tip(
        &self,
        words: Words,
        panel: Option<u64>,
        action: Box<dyn Action>,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        self.badge_tip(words, panel, action).alone()
    }

    /// [`Self::badge_tip_for`] without a badge.
    pub(super) fn key_tip_for(
        &self,
        words: Words,
        panel: Option<u64>,
        acts: impl Fn(&App) -> Acts + 'static,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        self.badge_tip_for(words, panel, acts).alone()
    }

    /// [`Self::badge_tip_in`] without a badge.
    pub(super) fn key_tip_in(
        &self,
        words: Words,
        places: Vec<FocusHandle>,
        acts: impl Fn(&App) -> Acts + 'static,
    ) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
        self.badge_tip_in(words, places, acts).alone()
    }

    /// [`Self::badge_tip_for`] with the places to look for a key in, the first
    /// with one naming it.
    pub(super) fn badge_tip_in(
        &self,
        words: Words,
        places: Vec<FocusHandle>,
        acts: impl Fn(&App) -> Acts + 'static,
    ) -> KeyTip {
        let tokens = self.tokens.clone();
        let colours = match &words {
            Words::Say(drawn) => self.people_colours(drawn),
            Words::OnButton(_) => Vec::new(),
        };
        let places: Rc<[FocusHandle]> = places.into();
        let acts: Rc<dyn Fn(&App) -> Acts> = Rc::new(acts);
        let (at, does) = (Rc::clone(&places), Rc::clone(&acts));
        let tip = move |window: &mut Window, cx: &mut App| {
            let acts = does(cx);
            let keys = at
                .iter()
                .find_map(|at| acts.iter().find_map(|a| shortcut(&**a, at, window, cx)));
            let words = match (&words, &keys) {
                (Words::Say(drawn), _) => drawn.clone(),
                (Words::OnButton(word), Some(_)) => id_draw::tip_text(word, &[]),
                (Words::OnButton(_), None) => return cx.new(|_| EmptyView).into(),
            };
            let (tokens, colours) = (tokens.clone(), colours.clone());
            let tooltip = Tooltip::element(move |_, _| {
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap(scaled(8.))
                    .child(id_draw::styled(words.clone(), &colours))
                    .children(keys.as_ref().map(|keys| {
                        key_cap(&tokens, keys).debug_selector(|| format!("tip-key-{keys}"))
                    }))
            })
            .build(window, cx);
            cx.new(|_| Tip(tooltip)).into()
        };
        KeyTip {
            tip: Rc::new(tip),
            places,
            acts,
        }
    }
}
