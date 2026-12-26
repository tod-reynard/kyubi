// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The question whether the fonts that a theme brings may be used
//! ([D1006](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Theme files and tokens](../../../../docs/ui-and-keyboard.md#theme-files-and-tokens)):
//! a strip above the status bar, which takes the keys from nobody, and the
//! two actions that answer it. The answer is kept in the application's file
//! under the digest of the very files it was given for.
//!
//! The question can also be answered after it is gone: "Use the theme's
//! fonts" takes back a no, and "Keep Kyubi's own fonts" a yes.

use gpui::{
    AnyElement, BorrowAppContext as _, Context, FontWeight, InteractiveElement, IntoElement,
    ParentElement, Role, StatefulInteractiveElement as _, Styled, Window, div,
};
use kyubi_settings::edit::EditOp;
use kyubi_settings::store::{Context as SettingsContext, Origin};
use kyubi_settings::theme::Token;
use kyubi_settings::write::{Edit as SettingsEdit, Target};
use serde_json::Value;

use super::Workspace;
use super::pointing::Shows as _;
use super::status::StatusLine;
use super::zoom::held_by;
use crate::actions::appearance::{KeepOwnFonts, UseThemeFonts};
use crate::settings::SettingsGlobal;
use crate::theme::fonts::Brought;
use crate::theme::{OUTLINE, scaled, spaced};

/// Where the answers are kept.
const KEY: &str = "appearance.fonts.files";

/// The view model of the question.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFontsSnap {
    /// Each font asked about, as its theme calls it.
    pub fonts: Vec<String>,
}

/// The fonts and the themes they come with, as a sentence has them.
fn named(fonts: &[&Brought]) -> String {
    let each: Vec<String> = fonts
        .iter()
        .map(|font| {
            let (font, theme) = (&font.font, &font.theme);
            format!("\u{201c}{font}\u{201d} of the theme \u{201c}{theme}\u{201d}")
        })
        .collect();
    each.join(" and ")
}

impl Workspace {
    /// The fonts the user has not answered for.
    fn fonts_asked(&self) -> Vec<&Brought> {
        let brought = self.brought_fonts.iter();
        brought.filter(|font| font.answer.is_none()).collect()
    }

    /// The question's view model, while it is there.
    pub(super) fn theme_fonts_snap(&self) -> Option<ThemeFontsSnap> {
        let fonts = self.fonts_asked();
        (!fonts.is_empty()).then(|| ThemeFontsSnap {
            fonts: fonts.iter().map(|font| font.font.clone()).collect(),
        })
    }

    /// `appearance::UseThemeFonts` and `appearance::KeepOwnFonts`: keeps the
    /// answer `yes` for every font of a theme that the settings name and
    /// that has another one, or none.
    pub(super) fn answer_theme_fonts(
        &mut self,
        yes: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let brought = self.brought_fonts.iter();
        let answered: Vec<&Brought> = brought.filter(|font| font.answer != Some(yes)).collect();
        self.status = Some(if answered.is_empty() {
            if self.brought_fonts.is_empty() {
                "The theme brings no fonts that are chosen".into()
            } else if yes {
                "The theme's fonts are in use already".into()
            } else {
                "Kyubi's own fonts are in use already".into()
            }
        } else {
            let line = format!(
                "{} {}",
                if yes { "Using" } else { "Not using" },
                named(&answered)
            );
            let digests = answered.iter().map(|font| font.digest.clone()).collect();
            match self.keep_font_answers(digests, yes, cx) {
                Ok(()) => line.into(),
                Err(why) => why,
            }
        });
        self.settings_written(window, cx);
        cx.notify();
    }

    /// Writes `yes` for the files with these `digests` beside the answers
    /// that the application's file has.
    fn keep_font_answers(
        &self,
        digests: Vec<String>,
        yes: bool,
        cx: &mut Context<'_, Self>,
    ) -> Result<(), StatusLine> {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return Err("Refused: no settings are loaded".into());
        };
        let profile = self.window_profile();
        if let Some(holder) = held_by(&settings.0, profile, KEY) {
            return Err(format!("Refused: {holder} holds which fonts of themes are used").into());
        }
        let stack = settings.0.stack(&SettingsContext::Window { profile }).ok();
        let layers = stack.and_then(|stack| stack.inspect(KEY).ok());
        let mut kept = layers
            .into_iter()
            .flat_map(|found| found.layers)
            .find(|layer| layer.origin == Origin::Application && layer.conditions.is_empty())
            .and_then(|layer| match layer.value {
                Some(Value::Object(kept)) => Some(kept),
                _ => None,
            })
            .unwrap_or_default();
        kept.extend(digests.into_iter().map(|digest| (digest, yes.into())));
        let edit = SettingsEdit {
            target: Target::Application,
            condition: None,
            key: KEY.to_owned(),
            op: EditOp::Set(Value::Object(kept)),
        };
        cx.update_global::<SettingsGlobal, _>(|settings, _| settings.0.write(&edit))
            .map_err(|err| StatusLine::failed(format!("Your answer was not saved: {err}")))
    }

    /// The question, across the window above the status bar.
    pub(super) fn render_theme_fonts(&self) -> Option<AnyElement> {
        let fonts = self.fonts_asked();
        let them = match fonts.len() {
            0 => return None,
            1 => "it",
            _ => "them",
        };
        let t = &self.tokens;
        let asked = format!("Use the font {}?", named(&fonts));
        let about = format!(
            "Kyubi cleans {them} in a locked-down process first, but then your system reads \
             {them} itself, as it does an installed font. Say yes if you trust where the theme \
             comes from."
        );
        let panel = self.layout.focused_panel().raw();
        let button = |name: &str, label, strong, action| {
            self.text_button(
                panel,
                format!("kyubi.theme_fonts.{name}"),
                label,
                strong,
                action,
            )
        };
        Some(
            div()
                .id("theme-fonts")
                .role(Role::Status)
                .aria_label(format!("{asked} {about}"))
                .accessibility_id("kyubi.theme_fonts")
                .debug_selector(|| "theme-fonts".to_owned())
                .shows(Token::SurfaceRaised)
                .flex_none()
                .w_full()
                .px(scaled(14.))
                .py(spaced(8.))
                .flex()
                .flex_row()
                .flex_wrap()
                .items_center()
                .gap(scaled(12.))
                .border_t(OUTLINE)
                .border_color(t.border)
                .bg(t.surface_raised)
                .child(
                    div()
                        .flex_1()
                        .min_w(scaled(260.))
                        .flex()
                        .flex_col()
                        .gap(scaled(3.))
                        .child(
                            div()
                                .text_size(scaled(13.5))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(asked),
                        )
                        .child(
                            div()
                                .text_size(scaled(13.))
                                .text_color(t.text_muted)
                                .child(about),
                        ),
                )
                .child(button(
                    "use",
                    "Use the theme's",
                    true,
                    Box::new(UseThemeFonts),
                ))
                .child(button(
                    "keep",
                    "Keep Kyubi's own",
                    false,
                    Box::new(KeepOwnFonts),
                ))
                .into_any_element(),
        )
    }
}
