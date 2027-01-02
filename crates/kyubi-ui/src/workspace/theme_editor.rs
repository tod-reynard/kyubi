// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The theme editor
//! ([D889](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, The theme editor](../../../../docs/ui-and-keyboard.md#the-theme-editor)):
//! a panel beside the live interface that changes the colours, the shape,
//! the fonts and the icons of the theme in use.
//!
//! - **A change is a draft first** ([`Draft`]): it is drawn at once, over
//!   everything else, and in no file until it is saved. It outlives the
//!   panel, not the window.
//! - **Saving writes the chosen theme**, and no other, also where a part is
//!   taken from another theme, which the chosen one then says itself (D1210).
//!   A theme that comes with Kyubi gets a file of the user's own first, which
//!   extends it and holds only what was changed. The user's own setting for
//!   the same value, which would win over the theme, goes.
//! - **What a theme can't say is a setting** and is saved at once: the theme
//!   itself, light or dark, and the contrast.
//!
//! How it is drawn is `theme_editor_view.rs`; pointing at a colour in the
//! window is `pointing.rs`.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    App, AppContext as _, BorrowAppContext as _, Context, Entity, FocusHandle, Focusable as _,
    InteractiveElement, PathPromptOptions, Pixels, Role as AriaRole, ScrollHandle, Size,
    Subscription, Task, Window,
};
use gpui_base::input::{InputAccessibility, InputEvent, InputState};
use kyubi_core::layout::{DOCK_MIN_EM, Dest, OpenKind, Region};
use kyubi_core::navigator::Step;
use kyubi_settings::edit::EditOp;
use kyubi_settings::shape::{Choice, Shape};
use kyubi_settings::store::{Context as SettingsContext, Origin};
use kyubi_settings::theme::{
    Change, Colour, Given, NO_PICTURE, NewTheme, PICTURE, Part, SchemeKind, Taken, Token,
    free_theme_id, names_in_themes, save_theme, set_aside,
};
use kyubi_settings::write::{Edit as SettingsEdit, Target};
use serde_json::Value;

use super::status::StatusLine;
use super::zoom::held_by;
use super::{PanelKind, Workspace, move_in};
use crate::settings::SettingsGlobal;
use crate::settings_editor::{SHORT, fitting};
use crate::theme::draft::Draft;
use crate::theme::library::{self, KYUBI, scheme_of};
use crate::theme::verdict::{self, COLOURS, Verdict};
use crate::theme::{Look, Wanted, to_rgb};
use crate::views::ViewKind;

/// How long after the last change of a surface the names' colours, which
/// are grown on it, are made again.
const PAUSE: Duration = Duration::from_millis(250);
/// How wide the right dock becomes for the editor, in em.
const WIDTH_EM: u32 = 22;
/// The chroma at the end of the colourfulness slider, about the most that
/// sRGB has.
const MOST_CHROMA: f64 = 0.32;

/// The actions of the theme editor (D25).
pub mod actions {
    #![expect(
        clippy::unsafe_derive_deserialize,
        reason = "the unsafe is in the impls gpui's Action derive generates; the argument structs hold plain data"
    )]

    use gpui::Action;
    use schemars::JsonSchema;
    use serde::Deserialize;

    /// A part of a theme.
    #[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum TabArg {
        /// The colours of the look in use.
        #[default]
        Colours,
        /// Corners, spacing, lines and shadows.
        Shape,
        /// The fonts.
        Text,
        /// The icons and emoji.
        Icons,
        /// What shows through the window, its grain and the accent colour.
        Window,
    }

    /// Show one part of the theme.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = theme_editor)]
    pub struct ShowTab {
        /// Which.
        pub tab: TabArg,
    }

    /// Select a value, on whichever tab it is.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = theme_editor)]
    pub struct Select {
        /// A colour's name in a theme file, a setting's key, or `from` for
        /// the theme the part comes from.
        pub row: String,
    }

    /// A slider of a colour.
    #[derive(Clone, Copy, Default, PartialEq, Eq, Debug, Deserialize, JsonSchema)]
    #[serde(rename_all = "snake_case")]
    pub enum SliderArg {
        /// How light it is, from 0 to 100.
        #[default]
        Lightness,
        /// How colourful it is, from 0 to 100.
        Colourfulness,
        /// Its hue, from 0 to 359 degrees.
        Hue,
    }

    /// Move a slider of the selected value to a number.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = theme_editor)]
    pub struct Slide {
        /// The number.
        pub to: i64,
        /// Which slider, for a colour.
        #[serde(default)]
        pub slider: Option<SliderArg>,
    }

    /// Give a value by its text, such as `#5bc7c5` or `8`.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = theme_editor)]
    pub struct Set {
        /// As in `theme_editor::Select`.
        pub row: String,
        /// The text.
        pub value: String,
    }

    /// Change the selected value step by step.
    #[derive(Clone, PartialEq, Eq, Debug, Deserialize, JsonSchema, Action)]
    #[action(namespace = theme_editor)]
    pub struct Adjust {
        /// How many steps, less than 0 for down.
        pub by: i64,
    }

    gpui::actions!(
        theme_editor,
        [
            /// Open the theme editor, or focus it where it is.
            Open,
            /// Select the next value.
            SelectNext,
            /// Select the previous value.
            SelectPrev,
            /// Select the first value.
            SelectFirst,
            /// Select the last value.
            SelectLast,
            /// Show the next part of the theme.
            NextTab,
            /// Show the previous part of the theme.
            PrevTab,
            /// Go to the next slider of the selected colour.
            NextSlider,
            /// Go to the previous slider of the selected colour.
            PrevSlider,
            /// Type the selected value, or choose it from its list.
            Edit,
            /// Take what is typed or selected in the list.
            Apply,
            /// Close the field or the list, or stop pointing at a colour.
            Cancel,
            /// Open the list of themes to choose another from.
            ChooseTheme,
            /// Make the selected colour readable.
            Fix,
            /// Take back the change of the selected value.
            Reset,
            /// Take back every change that is not saved.
            UndoAll,
            /// Save the changes in your own theme.
            Save,
            /// Save the changes as a new theme.
            SaveAsNew,
            /// Put your own copy of the theme aside and use the one that
            /// comes with Kyubi again.
            PutAside,
            /// Click in the window to select the colour drawn there.
            PointAt,
        ]
    );
}

use actions::{SliderArg, TabArg};

/// The tabs, in order.
pub(super) const TABS: [(TabArg, &str); 5] = [
    (TabArg::Colours, "Colours"),
    (TabArg::Shape, "Shape"),
    (TabArg::Text, "Text"),
    (TabArg::Icons, "Icons"),
    (TabArg::Window, "Window"),
];

/// A colour's sliders, in order, each with its name and its last number.
pub(super) const SLIDERS: [(SliderArg, &str, i64); 3] = [
    (SliderArg::Lightness, "Lightness", 100),
    (SliderArg::Colourfulness, "Colourfulness", 100),
    (SliderArg::Hue, "Hue", 359),
];

/// A value the editor lists.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Line {
    /// Which theme the tab's part comes from.
    From,
    /// A colour of the look in use.
    Colour(Token),
    /// A setting that a theme gives, by its key.
    Setting(&'static str),
}

impl Line {
    /// Its name in actions, snapshots and accessibility IDs.
    pub(super) fn name(self) -> &'static str {
        match self {
            Self::From => "from",
            Self::Colour(token) => token.name(),
            Self::Setting(key) => key,
        }
    }

    /// The value of a name, and the tab it is on; the tab shown for `from`.
    fn named(name: &str, shown: TabArg) -> Option<(TabArg, Self)> {
        if name == Self::From.name() {
            return Some((shown, Self::From));
        }
        if let Some(token) = Token::from_name(name) {
            return Some((TabArg::Colours, Self::Colour(token)));
        }
        let given = Given::ALL.iter().find(|given| given.key == name)?;
        let tab = match given.part {
            Part::Shape => TabArg::Shape,
            Part::Fonts => TabArg::Text,
            Part::Icons => TabArg::Icons,
            Part::Window => TabArg::Window,
        };
        Some((tab, Self::Setting(given.key)))
    }
}

/// The values on a tab, in order.
pub(super) fn lines(tab: TabArg) -> Vec<Line> {
    let part = match tab {
        TabArg::Colours => {
            let colours = COLOURS.iter().map(|(token, _)| Line::Colour(*token));
            return std::iter::once(Line::From).chain(colours).collect();
        }
        TabArg::Shape => Part::Shape,
        TabArg::Text => Part::Fonts,
        TabArg::Icons => Part::Icons,
        TabArg::Window => Part::Window,
    };
    let settings = Given::of(part).map(|given| Line::Setting(given.key));
    std::iter::once(Line::From).chain(settings).collect()
}

/// Where the slider of `line` stands for `value`, which can be `auto`: for an
/// opacity mostly solid, for the corners of panels those of a sheet, and for
/// the outline of the focus as thick as a line.
pub(super) fn number_of(line: Line, value: &Value) -> i64 {
    let auto = match line {
        Line::Setting("appearance.shape.panel_corners") => 8,
        Line::Setting("appearance.shape.focus_line") => 1,
        _ => 100,
    };
    value.as_i64().unwrap_or(auto)
}

/// What is open over the values.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(super) enum Open {
    /// Nothing.
    #[default]
    Nothing,
    /// The field that the selected value is typed in.
    Field,
    /// The list of the selected value's choices, with the place of the one
    /// that is selected in it.
    Choices(usize),
    /// The list of themes, with the place of the one selected in it.
    Themes(usize),
    /// The field for a new theme's name.
    Name,
}

impl Open {
    /// The place selected in the list that is open.
    const fn place(self) -> Option<usize> {
        match self {
            Self::Choices(at) | Self::Themes(at) => Some(at),
            Self::Nothing | Self::Field | Self::Name => None,
        }
    }

    /// With `at` selected, where a list is open.
    const fn at(self, at: usize) -> Self {
        match self {
            Self::Choices(_) => Self::Choices(at),
            Self::Themes(_) => Self::Themes(at),
            other => other,
        }
    }
}

/// A colour taken apart, as its sliders stand. Read from the colour itself
/// they would lose the hue of a grey, and drift with every step.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Mix {
    of: (SchemeKind, Token),
    /// Lightness, chroma and hue.
    parts: [f64; 3],
    /// The colour they make.
    made: Colour,
}

/// The field of the editor.
struct Typing {
    input: Entity<InputState>,
    _heard: Subscription,
}

/// What the window keeps of the theme editor.
#[derive(Default)]
pub(super) struct ThemeEditorUi {
    /// What is changed and not saved.
    pub(super) draft: Draft,
    pub(super) tab: TabArg,
    selected: Option<Line>,
    pub(super) slider: SliderArg,
    mix: Option<Mix>,
    pub(super) open: Open,
    /// What is typed to find one of many choices.
    pub(super) sought: String,
    typing: Option<Typing>,
    /// Whether a surface's colour is moving, so that the names' colours wait.
    pub(super) moving: bool,
    settling: Option<Task<()>>,
    /// Waiting for the picture that the user chooses.
    choosing: Option<Task<()>>,
    pub(super) scroll: ScrollHandle,
    /// The size of the window's inside.
    pub(super) window: Size<Pixels>,
    /// The slider the mouse holds, by its accessibility ID.
    pub(super) held: Rc<RefCell<Option<String>>>,
    /// Pointing at a colour in the window (`pointing.rs`).
    pub(super) pointing: Option<super::pointing::Pointed>,
    /// What the window has drawn in a theme's colours, while so.
    pub(super) spots: super::pointing::Spots,
}

impl ThemeEditorUi {
    /// The selected value of the tab shown.
    pub(super) fn selected(&self) -> Line {
        let lines = lines(self.tab);
        let first = || lines.get(1).copied().unwrap_or(Line::From);
        self.selected
            .filter(|line| lines.contains(line))
            .unwrap_or_else(first)
    }

    /// The field, once the editor was opened.
    pub(super) fn input(&self) -> Option<&Entity<InputState>> {
        Some(&self.typing.as_ref()?.input)
    }

    /// The field, while it is open and takes the keys. `many` says whether
    /// the open list has one.
    const fn takes_keys(&self, many: bool) -> bool {
        match self.open {
            Open::Field | Open::Name => true,
            Open::Choices(_) | Open::Themes(_) => many,
            Open::Nothing => false,
        }
    }

    /// The numbers the sliders of `token` stand at.
    pub(super) fn numbers(&self, of: (SchemeKind, Token), colour: Colour) -> [i64; 3] {
        numbers(self.parts(of, colour))
    }

    fn parts(&self, of: (SchemeKind, Token), colour: Colour) -> [f64; 3] {
        self.mix
            .filter(|mix| mix.of == of && mix.made == colour)
            .map_or_else(|| colour.oklch(), |mix| mix.parts)
    }
}

/// How the field is told to a screen reader.
fn field_label(label: String) -> InputAccessibility {
    InputAccessibility::new(Some(AriaRole::TextInput))
        .with_label(Some(label.into()))
        .with_accessibility_id(Some("kyubi.theme_editor.field".into()))
}

/// Lightness, chroma and hue as the sliders' numbers.
fn numbers([lightness, chroma, hue]: [f64; 3]) -> [i64; 3] {
    #[expect(
        clippy::cast_possible_truncation,
        reason = "each is rounded and between 0 and 360"
    )]
    let whole = |x: f64| x.round() as i64;
    [
        whole(lightness * 100.).clamp(0, 100),
        whole(chroma / MOST_CHROMA * 100.).clamp(0, 100),
        whole(hue).rem_euclid(360),
    ]
}

/// The parts with one slider at `to`.
fn slid(mut parts: [f64; 3], slider: SliderArg, to: i64) -> [f64; 3] {
    let share = |to: i64| f64::from(i32::try_from(to.clamp(0, 100)).unwrap_or(0)) / 100.;
    let [lightness, chroma, hue] = &mut parts;
    match slider {
        SliderArg::Lightness => *lightness = share(to),
        SliderArg::Colourfulness => *chroma = share(to) * MOST_CHROMA,
        SliderArg::Hue => *hue = f64::from(i32::try_from(to.rem_euclid(360)).unwrap_or(0)),
    }
    parts
}

/// A setting as the editor shows it.
pub(super) struct SettingNow {
    pub(super) title: &'static str,
    pub(super) shape: Shape,
    pub(super) value: Value,
    /// What holds the value, so that nothing here can change it.
    pub(super) held: Option<&'static str>,
    pub(super) changed: bool,
}

impl SettingNow {
    /// Its value as the editor of `line` shows it. Of a picture that is the
    /// file's name: the folders above it can name the user.
    pub(super) fn text(&self, line: Line) -> String {
        let text = self.shape.edit_text(&self.value);
        if line != Line::Setting(PICTURE) {
            return text;
        }
        match text.as_str() {
            "" | NO_PICTURE => "None".to_owned(),
            path => Path::new(path).file_name().map_or_else(
                || "A picture".to_owned(),
                |name| name.to_string_lossy().into(),
            ),
        }
    }

    /// The values to choose from.
    pub(super) fn choices(&self) -> &[Choice] {
        match &self.shape {
            Shape::Choice(choices) => choices,
            _ => &[],
        }
    }
}

/// The handlers of the editor's actions.
pub(super) fn on_actions<E: InteractiveElement>(root: E, cx: &Context<'_, Workspace>) -> E {
    root.on_action(cx.listener(|this, _: &actions::Open, w, cx| this.open_theme_editor(w, cx)))
        .on_action(cx.listener(|this, a: &actions::ShowTab, w, cx| {
            this.show_theme_tab(a.tab, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::NextTab, w, cx| {
            this.turn_theme_tab(1, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::PrevTab, w, cx| {
            this.turn_theme_tab(TABS.len() - 1, w, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Select, w, cx| {
            this.select_theme_line(&a.row, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectNext, _, cx| {
            this.move_theme_selection(Step::Next, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectPrev, _, cx| {
            this.move_theme_selection(Step::Prev, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectFirst, _, cx| {
            this.move_theme_selection(Step::First, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SelectLast, _, cx| {
            this.move_theme_selection(Step::Last, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::NextSlider, _, cx| {
            this.turn_theme_slider(1, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::PrevSlider, _, cx| {
            this.turn_theme_slider(SLIDERS.len() - 1, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Slide, w, cx| {
            this.slide_theme(a.slider, a.to, w, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Adjust, w, cx| {
            this.adjust_theme(a.by, w, cx);
        }))
        .on_action(cx.listener(|this, a: &actions::Set, w, cx| {
            this.type_theme_value(&a.row, &a.value, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::Edit, w, cx| this.edit_theme_value(w, cx)))
        .on_action(cx.listener(|this, _: &actions::Apply, w, cx| this.apply_theme_field(w, cx)))
        .on_action(cx.listener(|this, _: &actions::Cancel, w, cx| this.close_theme_field(w, cx)))
        .on_action(cx.listener(|this, _: &actions::ChooseTheme, w, cx| {
            this.list_themes(w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::Fix, w, cx| this.fix_theme_colour(w, cx)))
        .on_action(cx.listener(|this, _: &actions::Reset, w, cx| this.reset_theme_value(w, cx)))
        .on_action(cx.listener(|this, _: &actions::UndoAll, w, cx| this.undo_theme(w, cx)))
        .on_action(cx.listener(|this, _: &actions::Save, w, cx| {
            this.save_theme(None, w, cx);
        }))
        .on_action(cx.listener(|this, _: &actions::SaveAsNew, w, cx| this.name_theme(w, cx)))
        .on_action(cx.listener(|this, _: &actions::PutAside, w, cx| this.put_theme_aside(w, cx)))
        .on_action(cx.listener(|this, _: &actions::PointAt, w, cx| this.point_at_colour(w, cx)))
}

impl Workspace {
    /// `theme_editor::Open`: focuses the editor where it is, or opens it in
    /// the right dock, beside what it changes. A dock at its least size,
    /// which is too narrow for the editor, gets
    /// [`WIDTH_EM`].
    pub(super) fn open_theme_editor(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from = self.layout.focused_panel();
        let open = self.layout.find(ViewKind::ThemeEditor.key()).is_some();
        self.edit(window, cx, |l| {
            let panel = l.open(from, ViewKind::ThemeEditor.facts(), OpenKind::Target)?;
            if !open {
                l.move_panel(panel, Dest::Region(Region::Right))?;
                if l.dock_size(Region::Right) == DOCK_MIN_EM {
                    l.resize_dock(Region::Right, i64::from(WIDTH_EM - DOCK_MIN_EM))?;
                }
            }
            Ok(())
        });
        self.make_theme_field(window, cx);
        self.sync_focus(window, cx);
    }

    /// Makes the editor's field, once.
    pub(super) fn make_theme_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.theme_editor.typing.is_some() {
            return;
        }
        crate::theme::fonts::know_installed(cx);
        let input = cx.new(|cx| {
            let mut state = InputState::new(window, cx);
            state.set_accessibility(field_label("New value".to_owned()));
            state
        });
        let heard = cx.subscribe(&input, |this: &mut Self, input, event, cx| {
            if !matches!(event, InputEvent::Change) {
                return;
            }
            let text = input.read(cx).value().to_string();
            let editor = &mut this.theme_editor;
            if editor.open.place().is_some() && editor.sought != text {
                editor.sought = text;
                editor.open = editor.open.at(0);
            }
            this.theme_editor_acted(cx);
        });
        self.theme_editor.typing = Some(Typing {
            input,
            _heard: heard,
        });
    }

    /// The field that has the keys while the editor in `panel` has the
    /// focus.
    pub(super) fn theme_field_handle(
        &self,
        panel: kyubi_core::layout::PanelId,
        cx: &App,
    ) -> Option<FocusHandle> {
        if self.panel_kind(panel) != PanelKind::View(ViewKind::ThemeEditor) {
            return None;
        }
        let many = self.theme_choices(cx).len() > SHORT;
        let input = self.theme_editor.input()?;
        self.theme_editor
            .takes_keys(many)
            .then(|| input.read(cx).focus_handle(cx))
    }

    /// The key context of the panel: what is open, and whether the user
    /// points at a colour, both take escape.
    pub(super) const fn theme_key_context(&self) -> &'static str {
        match (self.theme_editor.open, self.theme_editor.pointing) {
            (Open::Choices(_) | Open::Themes(_), _) => "ThemeEditor choosing",
            (_, Some(_)) => "ThemeEditor pointing",
            _ => "ThemeEditor",
        }
    }

    /// Says that the editor changed by an action.
    fn theme_editor_acted(&mut self, cx: &mut Context<'_, Self>) {
        self.data_revision += 1;
        cx.notify();
    }

    /// Refuses with `why`.
    fn refuse_theme(&mut self, why: impl AsRef<str>, cx: &mut Context<'_, Self>) {
        self.status = Some(format!("Refused: {}", why.as_ref()).into());
        self.theme_editor_acted(cx);
    }

    /// The look drawn now.
    pub(super) const fn look(&self) -> Look {
        Look {
            mode: self.mode,
            high_contrast: self.tokens.high_contrast,
        }
    }

    /// The colour drawn for `token` now.
    pub(super) fn colour_now(&self, token: Token) -> Colour {
        to_rgb(self.tokens.colour(token)).into()
    }

    /// The part that the shown tab has.
    pub(super) const fn theme_part(&self) -> Taken {
        use kyubi_core::appearance::ThemeMode;
        match (self.theme_editor.tab, self.mode) {
            (TabArg::Colours, ThemeMode::Light) => Taken::LightColours,
            (TabArg::Colours, ThemeMode::Dark) => Taken::DarkColours,
            (TabArg::Shape, _) => Taken::Of(Part::Shape),
            (TabArg::Text, _) => Taken::Of(Part::Fonts),
            (TabArg::Icons, _) => Taken::Of(Part::Icons),
            (TabArg::Window, _) => Taken::Of(Part::Window),
        }
    }

    /// The theme that `taken` comes from, empty for the chosen one: what the
    /// user's settings say, or else the chosen theme. The draft is left out.
    fn theme_taken_from(&self, taken: Taken, cx: &App) -> String {
        let wanted = Wanted::of(self.window_profile(), cx);
        let users = wanted.takes().find(|(part, _)| *part == taken);
        users.map_or_else(
            || library::library().said(wanted.appearance.theme.as_str(), taken),
            |(_, id)| id.to_owned(),
        )
    }

    /// The setting `key` as the editor shows it, with the draft over it.
    pub(super) fn theme_setting(&self, key: &str, cx: &App) -> Option<SettingNow> {
        let settings = &cx.try_global::<SettingsGlobal>()?.0;
        let profile = self.window_profile();
        let meta = settings.registry().get(key)?;
        let stack = settings.stack(&SettingsContext::Window { profile }).ok()?;
        let changed = self.theme_editor.draft.setting(key);
        let shape = library::choices(key).map_or_else(|| Shape::of(meta), Shape::Choice);
        Some(SettingNow {
            title: meta.title,
            shape,
            value: match changed {
                Some(value) => value.clone(),
                None => stack.get(key).ok()?.value,
            },
            held: held_by(settings, profile, key),
            changed: changed.is_some(),
        })
    }

    /// The setting behind a line that is no colour.
    pub(super) fn theme_line_setting(&self, line: Line, cx: &App) -> Option<SettingNow> {
        match line {
            Line::From => {
                let taken = self.theme_part();
                let drafted = self.theme_editor.draft.take(taken);
                let now = self.theme_setting(taken.key(), cx)?;
                let from = drafted.map(str::to_owned);
                let from = from.unwrap_or_else(|| self.theme_taken_from(taken, cx));
                Some(SettingNow {
                    value: from.into(),
                    changed: drafted.is_some(),
                    ..now
                })
            }
            Line::Setting(key) => self.theme_setting(key, cx),
            Line::Colour(_) => None,
        }
    }

    /// What the open list has: the themes, or what the selected value can be.
    pub(super) fn theme_choices(&self, cx: &App) -> Vec<Choice> {
        match self.theme_editor.open {
            Open::Themes(_) => {
                let library = library::library();
                let themes = library.listed().into_iter().map(|theme| Choice {
                    value: theme.id.clone(),
                    label: theme.name.clone(),
                    description: String::new(),
                });
                themes.collect()
            }
            Open::Choices(_) => {
                let setting = self.theme_line_setting(self.theme_editor.selected(), cx);
                setting.map_or_else(Vec::new, |now| now.choices().to_vec())
            }
            Open::Nothing | Open::Field | Open::Name => Vec::new(),
        }
    }

    /// `theme_editor::ChooseTheme`: opens the list of themes, at the one in
    /// use, or closes it.
    fn list_themes(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if matches!(self.theme_editor.open, Open::Themes(_)) {
            self.close_theme_field(window, cx);
            return;
        }
        self.make_theme_field(window, cx);
        self.theme_editor.open = Open::Themes(0);
        self.theme_editor.sought.clear();
        let wanted = Wanted::of(self.window_profile(), cx);
        let themes = self.theme_choices(cx);
        let at = themes
            .iter()
            .position(|theme| theme.value == wanted.appearance.theme.as_str());
        self.theme_editor.open = Open::Themes(at.unwrap_or(0));
        let label = "Find a theme".to_owned();
        self.fill_theme_field(("", "Type to find one"), label, window, cx);
    }

    /// Closes the list of themes, once one is chosen.
    pub(super) fn theme_was_chosen(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if matches!(self.theme_editor.open, Open::Themes(_)) {
            self.shut_theme_field(window, cx);
            self.theme_editor_acted(cx);
        }
    }

    fn show_theme_tab(&mut self, tab: TabArg, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.theme_editor.tab = tab;
        self.shut_theme_field(window, cx);
        self.theme_editor_acted(cx);
    }

    fn turn_theme_tab(&mut self, by: usize, window: &mut Window, cx: &mut Context<'_, Self>) {
        let at = TABS
            .iter()
            .position(|(tab, _)| *tab == self.theme_editor.tab);
        let next = TABS.iter().cycle().nth(at.unwrap_or(0) + by);
        if let Some((tab, _)) = next {
            self.show_theme_tab(*tab, window, cx);
        }
    }

    fn turn_theme_slider(&mut self, by: usize, cx: &mut Context<'_, Self>) {
        let now = self.theme_editor.slider;
        let at = SLIDERS.iter().position(|(slider, ..)| *slider == now);
        let next = SLIDERS.iter().cycle().nth(at.unwrap_or(0) + by);
        if let Some((slider, ..)) = next {
            self.theme_editor.slider = *slider;
        }
        self.theme_editor_acted(cx);
    }

    /// Selects the value called `name`, and gives whether there is one.
    pub(super) fn select_theme_line(
        &mut self,
        name: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some((tab, line)) = Line::named(name, self.theme_editor.tab) else {
            self.refuse_theme("the editor has no such value", cx);
            return false;
        };
        self.theme_editor.tab = tab;
        self.theme_editor.selected = Some(line);
        self.shut_theme_field(window, cx);
        self.theme_editor_acted(cx);
        true
    }

    /// Moves the selection, in the open list or among the values.
    fn move_theme_selection(&mut self, step: Step, cx: &mut Context<'_, Self>) {
        if let Some(at) = self.theme_editor.open.place() {
            let fits = fitting(&self.theme_choices(cx), &self.theme_editor.sought);
            if let Some(to) = move_in(Some(at), fits.len(), step) {
                self.theme_editor.open = self.theme_editor.open.at(to);
            }
        } else {
            let lines = lines(self.theme_editor.tab);
            let now = self.theme_editor.selected();
            let at = lines.iter().position(|line| *line == now);
            if let Some(line) = move_in(at, lines.len(), step).and_then(|to| lines.get(to)) {
                self.theme_editor.selected = Some(*line);
            }
        }
        self.theme_editor_acted(cx);
    }

    /// Moves a slider of the selected value.
    fn slide_theme(
        &mut self,
        slider: Option<SliderArg>,
        to: i64,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match self.theme_editor.selected() {
            Line::Colour(token) => {
                let slider = slider.unwrap_or(self.theme_editor.slider);
                self.theme_editor.slider = slider;
                let of = (scheme_of(self.look()), token);
                let parts = self.theme_editor.parts(of, self.colour_now(token));
                let parts = slid(parts, slider, to);
                let made = Colour::from_oklch(parts);
                self.theme_editor.mix = Some(Mix { of, parts, made });
                self.change_colour(token, Some(made), true, window, cx);
            }
            line @ (Line::Setting(_) | Line::From) => {
                let now = self.theme_line_setting(line, cx);
                match now.map(|now| now.shape) {
                    Some(Shape::Number { min, max, .. }) => {
                        let to = to.clamp(min.unwrap_or(i64::MIN), max.unwrap_or(i64::MAX));
                        self.change_setting(line, to.into(), window, cx);
                    }
                    _ => self.refuse_theme("this value has no slider", cx),
                }
            }
        }
    }

    /// Changes the selected value by steps: a slider's number, an off or on,
    /// or the next of its choices.
    fn adjust_theme(&mut self, by: i64, window: &mut Window, cx: &mut Context<'_, Self>) {
        let line = self.theme_editor.selected();
        if let Line::Colour(token) = line {
            let of = (scheme_of(self.look()), token);
            let [lightness, colourful, hue] = self.theme_editor.numbers(of, self.colour_now(token));
            let now = match self.theme_editor.slider {
                SliderArg::Lightness => lightness,
                SliderArg::Colourfulness => colourful,
                SliderArg::Hue => hue,
            };
            self.slide_theme(None, now.saturating_add(by), window, cx);
            return;
        }
        let Some(now) = self.theme_line_setting(line, cx) else {
            return;
        };
        match &now.shape {
            Shape::Number { .. } => {
                let number = number_of(line, &now.value);
                self.slide_theme(None, number.saturating_add(by), window, cx);
            }
            Shape::Toggle => {
                self.change_setting(line, (by > 0).into(), window, cx);
            }
            Shape::Choice(choices) => {
                let at = choices.iter().position(|c| now.value == c.value);
                let step = if by > 0 { Step::Next } else { Step::Prev };
                let to = move_in(at, choices.len(), step).and_then(|to| choices.get(to));
                if let Some(choice) = to {
                    self.change_setting(line, choice.value.clone().into(), window, cx);
                }
            }
            _ => {}
        }
    }

    /// `theme_editor::Set`: a value by its text.
    fn type_theme_value(
        &mut self,
        name: &str,
        text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.select_theme_line(name, window, cx) {
            self.set_theme_text(text, window, cx);
        }
    }

    /// Gives the selected value what `text` says, and whether it does.
    fn set_theme_text(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let line = self.theme_editor.selected();
        if let Line::Colour(token) = line {
            return match text.parse::<Colour>() {
                Ok(colour) => {
                    self.change_colour(token, Some(colour), false, window, cx);
                    true
                }
                Err(why) => {
                    self.refuse_theme(why.to_string(), cx);
                    false
                }
            };
        }
        let key = match line {
            Line::Setting(key) => key,
            Line::From | Line::Colour(_) => self.theme_part().key(),
        };
        let value = cx.try_global::<SettingsGlobal>().and_then(|settings| {
            let meta = settings.0.registry().get(key)?;
            meta.value_from_text(&Shape::of(meta).typed(text)).ok()
        });
        if let Some(value) = value {
            return self.change_setting(line, value, window, cx);
        }
        self.refuse_theme("the text does not fit this value", cx);
        false
    }

    /// Changes a colour of the look in use, or takes its change back. One
    /// that is as it would be anyway is no change.
    fn change_colour(
        &mut self,
        token: Token,
        colour: Option<Colour>,
        moving: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let look = self.look();
        let takes = self.theme_editor.draft.takes_alone();
        let plain = Wanted::drawn(self.window_profile(), &takes, cx).colour(look, token, cx);
        let colour = colour.filter(|colour| *colour != plain);
        self.theme_editor
            .draft
            .set_colour(scheme_of(look), token, colour);
        let surface = matches!(
            token,
            Token::Background | Token::Surface | Token::SurfaceRaised | Token::Overlay
        );
        self.redraw_theme(moving && surface, window, cx);
    }

    /// Changes a setting that a theme gives, or the theme that a part is taken
    /// from, in the draft. Gives whether it did.
    fn change_setting(
        &mut self,
        line: Line,
        value: Value,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Line::Setting(key) = line else {
            return self.take_theme_part(value.as_str().unwrap_or_default(), window, cx);
        };
        let Some(settings) = cx.try_global::<SettingsGlobal>().map(|s| &s.0) else {
            self.refuse_theme("no settings are loaded", cx);
            return false;
        };
        let profile = self.window_profile();
        if let Some(holder) = held_by(settings, profile, key) {
            self.refuse_theme(format!("{holder} holds this value"), cx);
            return false;
        }
        let stack = settings.stack(&SettingsContext::Window { profile }).ok();
        let plain = stack.and_then(|stack| Some(stack.get(key).ok()?.value));
        let bare =
            |value: &Value| key == PICTURE && matches!(value.as_str(), Some("" | NO_PICTURE));
        let value = Some(value).filter(|value| {
            Some(value) != plain.as_ref() && !(bare(value) && plain.as_ref().is_some_and(bare))
        });
        self.theme_editor.draft.set(key, value);
        self.redraw_theme(false, window, cx);
        true
    }

    /// Takes the shown tab's part from the theme `id`, or with an empty one
    /// from the chosen theme alone, in the draft. Gives whether it did.
    fn take_theme_part(
        &mut self,
        id: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let taken = self.theme_part();
        let profile = self.window_profile();
        let holder = cx
            .try_global::<SettingsGlobal>()
            .and_then(|settings| held_by(&settings.0, profile, taken.key()));
        if let Some(holder) = holder {
            self.refuse_theme(format!("{holder} holds this value"), cx);
            return false;
        }
        if !id.is_empty() && library::library().named(id).is_none() {
            self.refuse_theme(format!("there is no theme called {id}"), cx);
            return false;
        }
        // What the chosen theme has anyway is not taken from it.
        let wanted = Wanted::of(profile, cx);
        let id = Some(id).filter(|id| *id != wanted.appearance.theme.as_str());
        let id = id.unwrap_or_default().to_owned();
        let id = Some(id).filter(|id| *id != self.theme_taken_from(taken, cx));
        self.theme_editor.draft.set_take(taken, id);
        self.redraw_theme(false, window, cx);
        true
    }

    /// Draws the window with the draft as it is now. While a surface is
    /// `moving` the names keep their colours until it has stood still.
    fn redraw_theme(&mut self, moving: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.theme_editor.moving = moving;
        self.theme_editor.settling = moving.then(|| {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(PAUSE).await;
                let _gone = this.update_in(cx, |this, window, cx| {
                    this.theme_editor.moving = false;
                    this.apply_appearance(window, cx);
                });
            })
        });
        self.apply_appearance(window, cx);
        self.theme_editor_acted(cx);
    }

    /// `theme_editor::Edit`: the field or the list of the selected value,
    /// or the other of on and off.
    fn edit_theme_value(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.make_theme_field(window, cx);
        let line = self.theme_editor.selected();
        let (text, label) = match line {
            Line::Colour(token) => (
                self.colour_now(token).to_string(),
                format!("New value for {}", verdict::name(token)),
            ),
            Line::From | Line::Setting(_) => {
                let Some(now) = self.theme_line_setting(line, cx) else {
                    return;
                };
                if let Some(holder) = now.held {
                    self.refuse_theme(format!("{holder} holds this value"), cx);
                    return;
                }
                if line == Line::Setting(PICTURE) {
                    self.choose_theme_picture(window, cx);
                    return;
                }
                match &now.shape {
                    Shape::Toggle => {
                        let other = now.value != Value::Bool(true);
                        self.change_setting(line, other.into(), window, cx);
                        return;
                    }
                    Shape::Choice(choices) => {
                        let at = choices.iter().position(|c| now.value == c.value);
                        self.theme_editor.open = Open::Choices(at.unwrap_or(0));
                        self.theme_editor.sought.clear();
                        let label = format!("Find a value for {}", now.title);
                        self.fill_theme_field(("", "Type to find one"), label, window, cx);
                        return;
                    }
                    shape => (
                        shape.edit_text(&now.value),
                        format!("New value for {}", now.title),
                    ),
                }
            }
        };
        self.theme_editor.open = Open::Field;
        self.fill_theme_field((&text, ""), label, window, cx);
    }

    /// Has the user choose the picture behind the window in the system's
    /// own dialog.
    fn choose_theme_picture(&mut self, window: &Window, cx: &mut Context<'_, Self>) {
        let chosen = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        // Dropped with the window, or when another one is asked for.
        self.theme_editor.choosing = Some(cx.spawn_in(window, async move |this, cx| {
            let path = match chosen.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                _ => None,
            };
            let Some(path) = path else { return };
            let _gone = this.update_in(cx, |this, window, cx| match path.to_str() {
                Some(path) => {
                    this.type_theme_value(PICTURE, path, window, cx);
                }
                None => this.refuse_theme("the name of that file or its folder is not Unicode", cx),
            });
        }));
        self.theme_editor_acted(cx);
    }

    /// Puts `text` in the field and gives it the keys, where what is open
    /// has one.
    fn fill_theme_field(
        &mut self,
        (text, empty): (&str, &'static str),
        label: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(input) = self.theme_editor.input().cloned() {
            input.update(cx, |input, cx| {
                input.set_accessibility(field_label(label));
                input.set_placeholder(empty, window, cx);
                input.set_value(text.to_owned(), window, cx);
                input.select_all(window, cx);
            });
        }
        self.sync_focus(window, cx);
        self.theme_editor_acted(cx);
    }

    /// `theme_editor::Apply`. A field whose text was refused stays open.
    fn apply_theme_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let typed = self.theme_editor.input();
        let typed = typed.map_or_else(String::new, |input| input.read(cx).value().to_string());
        let taken = match self.theme_editor.open {
            Open::Nothing => return,
            Open::Field => self.set_theme_text(&typed, window, cx),
            Open::Name => self.save_theme(Some(typed.trim()), window, cx),
            open @ (Open::Choices(at) | Open::Themes(at)) => {
                let choices = self.theme_choices(cx);
                let fits = fitting(&choices, &self.theme_editor.sought);
                let chosen = fits.get(at).and_then(|at| choices.get(*at));
                match chosen.map(|choice| choice.value.clone()) {
                    // Which closes the list where it is taken.
                    Some(theme) if matches!(open, Open::Themes(_)) => {
                        self.select_theme(&theme, window, cx);
                        false
                    }
                    Some(value) => self.set_theme_text(&value, window, cx),
                    // Nothing fits what is typed.
                    None => false,
                }
            }
        };
        if taken {
            self.shut_theme_field(window, cx);
            self.theme_editor_acted(cx);
        }
    }

    /// `theme_editor::Cancel`.
    fn close_theme_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.theme_editor.pointing = None;
        self.shut_theme_field(window, cx);
        self.theme_editor_acted(cx);
    }

    /// Closes what is open over the values, and gives them the keys back.
    fn shut_theme_field(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.theme_editor.open != Open::Nothing {
            self.theme_editor.open = Open::Nothing;
            self.theme_editor.sought.clear();
            self.sync_focus(window, cx);
        }
    }

    /// `theme_editor::Fix`: the nearest colour that can be read, by the
    /// core (TV-6 to TV-9).
    fn fix_theme_colour(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Line::Colour(token) = self.theme_editor.selected() else {
            self.refuse_theme("no colour is selected", cx);
            return;
        };
        match verdict::verdict(&self.tokens, token) {
            Verdict::Held {
                good: false,
                fix: Some(fix),
                ..
            } => self.change_colour(token, Some(fix), false, window, cx),
            Verdict::Held { good: false, .. } => self.refuse_theme(
                "no colour can be read there, because some of the backgrounds are light and \
                 others dark",
                cx,
            ),
            Verdict::Held { .. } | Verdict::Free => {
                self.refuse_theme("this colour needs no fixing", cx);
            }
        }
    }

    /// `theme_editor::Reset`: the selected value as it was before the draft.
    fn reset_theme_value(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        match self.theme_editor.selected() {
            Line::Colour(token) => self.change_colour(token, None, false, window, cx),
            Line::Setting(key) => {
                self.theme_editor.draft.set(key, None);
                self.redraw_theme(false, window, cx);
            }
            Line::From => {
                let taken = self.theme_part();
                self.theme_editor.draft.set_take(taken, None);
                self.redraw_theme(false, window, cx);
            }
        }
    }

    /// `theme_editor::UndoAll`.
    fn undo_theme(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let count = self.theme_editor.draft.len();
        self.theme_editor.draft = Draft::default();
        self.redraw_theme(false, window, cx);
        self.status = Some(match count {
            0 => "Refused: there are no changes to undo".into(),
            1 => "One change is undone".into(),
            n => format!("{n} changes are undone").into(),
        });
    }

    /// The parts that the user's settings take from other themes and that
    /// saving moves into the chosen theme, each with that theme's id. Those
    /// that the draft changes, and those that something holds, are left out.
    pub(super) fn theme_moves(&self, cx: &App) -> Vec<(Taken, String)> {
        let Some(settings) = cx.try_global::<SettingsGlobal>() else {
            return Vec::new();
        };
        let profile = self.window_profile();
        let wanted = Wanted::of(profile, cx);
        let moved = wanted.takes().filter(|(taken, _)| {
            self.theme_editor.draft.take(*taken).is_none()
                && held_by(&settings.0, profile, taken.key()).is_none()
        });
        moved.map(|(taken, id)| (taken, id.to_owned())).collect()
    }

    /// Whether there is anything to save in the chosen theme.
    pub(super) fn theme_can_save(&self, cx: &App) -> bool {
        !self.theme_editor.draft.is_empty() || !self.theme_moves(cx).is_empty()
    }

    /// `theme_editor::SaveAsNew`: asks for the name.
    fn name_theme(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if !self.theme_can_save(cx) {
            self.refuse_theme("there are no changes to save", cx);
            return;
        }
        self.make_theme_field(window, cx);
        self.theme_editor.open = Open::Name;
        let label = "Name of the new theme".to_owned();
        self.fill_theme_field(("", "What is it called?"), label, window, cx);
    }

    /// `theme_editor::Save`: writes the changes into the chosen theme, or,
    /// with a name, into a new one that extends it, and uses that. So go the
    /// parts that only the user's settings took from other themes until now
    /// (D1210). Gives whether it was saved.
    fn save_theme(
        &mut self,
        name: Option<&str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let refusal = if !self.theme_can_save(cx) {
            Some("there are no changes to save")
        } else if name.is_some_and(str::is_empty) {
            Some("a new theme needs a name")
        } else {
            None
        };
        if let Some(why) = refusal {
            self.refuse_theme(why, cx);
            return false;
        }
        let Some(settings) = cx.try_global::<SettingsGlobal>().map(|s| &s.0) else {
            self.refuse_theme("no settings are loaded", cx);
            return false;
        };
        let (config, format) = (
            settings.config_dir().to_path_buf(),
            settings.new_file_format(),
        );
        let wanted = Wanted::of(self.window_profile(), cx);
        let source = wanted.appearance.theme.as_str();
        let library = library::of_config(&config);
        let Some(theme) = library.named(source) else {
            self.refuse_theme(format!("there is no theme called {source}"), cx);
            return false;
        };
        let called = name.unwrap_or(&theme.name).to_owned();
        let id = name.map_or_else(
            || source.to_owned(),
            |name| {
                let there = names_in_themes(&config);
                let listed = library.listed().into_iter().map(|t| t.id.as_str());
                let taken: Vec<&str> = listed.chain(there.iter().map(String::as_str)).collect();
                free_theme_id(name, &taken)
            },
        );
        let new = NewTheme {
            name: &called,
            extends: Some(source),
            format,
        };
        let draft = &self.theme_editor.draft;
        let mut takes = self.theme_moves(cx);
        takes.extend(Taken::ALL.into_iter().filter_map(|taken| {
            let id = draft.take(taken)?;
            Some((taken, id.to_owned()))
        }));
        let copied = !theme.own;
        let mut done = draft.changes();
        let taking = library.taking(source, name.is_some(), &takes, draft);
        let changes: Vec<Change> = taking.into_iter().chain(done.iter().cloned()).collect();
        if let Err(why) = save_theme(&config, &id, new, &changes, library.here()) {
            self.status = Some(StatusLine::failed(format!(
                "The theme was not saved: {why}"
            )));
            self.theme_editor_acted(cx);
            return false;
        }
        library::load(&config);
        done.extend(
            takes
                .into_iter()
                .map(|(taken, id)| Change::From(taken, Some(id))),
        );
        let cleared = self.clear_own_values(&done, cx);
        self.theme_editor.draft = Draft::default();
        let used = name.is_none()
            || self.save_look(&[("appearance.colours.theme", Some(&id))], "", window, cx);
        self.settings_written(window, cx);
        self.redraw_theme(false, window, cx);
        self.status = Some(match name {
            Some(_) if !used => StatusLine::failed(format!(
                "Saved as the theme {called}, which could not be chosen"
            )),
            Some(_) => format!("Saved as the theme {called}, which is used now").into(),
            None => {
                let mut line = if copied {
                    format!(
                        "Saved as your own {called}, which is used in place of the built-in one"
                    )
                } else {
                    format!("Saved in your theme {called}")
                };
                match cleared {
                    Ok(true) => line.push_str(". Your own settings for the same values are gone"),
                    Ok(false) => {}
                    Err(why) => {
                        line.push_str(". Your own settings for the same values still win: ");
                        line.push_str(&why);
                    }
                }
                line.into()
            }
        });
        self.theme_editor_acted(cx);
        true
    }

    /// Takes the user's own values for what `done` changed out of the
    /// settings files, where they would win over the theme. Gives whether
    /// there were any, or why they stayed.
    fn clear_own_values(
        &self,
        done: &[Change],
        cx: &mut Context<'_, Self>,
    ) -> Result<bool, String> {
        let mut edits = Vec::new();
        if let Some(settings) = cx.try_global::<SettingsGlobal>() {
            let profile = self.window_profile();
            let stack = settings.0.stack(&SettingsContext::Window { profile });
            let stack = stack.map_err(|e| e.to_string())?;
            // The colours of one scheme are one setting.
            let mut own: BTreeMap<String, Vec<Token>> = BTreeMap::new();
            for change in done {
                match change {
                    Change::Colour(kind, token, _) => own
                        .entry(format!("appearance.custom.{}", kind.name()))
                        .or_default()
                        .push(*token),
                    Change::Setting(key, _) => {
                        own.entry((*key).to_owned()).or_default();
                    }
                    Change::From(taken, _) => {
                        own.entry(taken.key().to_owned()).or_default();
                    }
                    // Which no setting has by itself.
                    Change::NoIdentity(_) => {}
                }
            }
            for (key, tokens) in own {
                let layers = stack.inspect(&key).map_err(|e| e.to_string())?.layers;
                for layer in layers {
                    let target = match layer.origin {
                        Origin::Application => Target::Application,
                        Origin::Profile(profile) => Target::Profile(profile),
                        _ => continue,
                    };
                    let op = match layer.value {
                        Some(Value::Object(mut colours)) if !tokens.is_empty() => {
                            let before = colours.len();
                            colours.retain(|name, _| tokens.iter().all(|t| t.name() != name));
                            if colours.len() == before {
                                continue;
                            }
                            if colours.is_empty() {
                                EditOp::Remove
                            } else {
                                EditOp::Set(Value::Object(colours))
                            }
                        }
                        Some(_) => EditOp::Remove,
                        None => continue,
                    };
                    let conditions = layer.conditions.iter().map(|&c| c.to_owned());
                    let conditions: Vec<String> = conditions.collect();
                    edits.push(SettingsEdit {
                        target,
                        condition: (!conditions.is_empty()).then_some(conditions),
                        key: key.clone(),
                        op,
                    });
                }
            }
        }
        if edits.is_empty() {
            return Ok(false);
        }
        cx.update_global::<SettingsGlobal, _>(|settings, _| {
            edits.iter().try_for_each(|edit| settings.0.write(edit))
        })
        .map(|()| true)
        .map_err(|e| e.to_string())
    }

    /// `theme_editor::PutAside`: moves the user's own copy of the theme in
    /// use out of the way. Its files stay, in `themes/.aside`.
    fn put_theme_aside(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(settings) = cx.try_global::<SettingsGlobal>().map(|s| &s.0) else {
            self.refuse_theme("no settings are loaded", cx);
            return;
        };
        let config = settings.config_dir().to_path_buf();
        let wanted = Wanted::of(self.window_profile(), cx);
        let id = wanted.appearance.theme.as_str().to_owned();
        let library = library::of_config(&config);
        let Some(theme) = library.named(&id).filter(|theme| theme.own) else {
            self.refuse_theme("the theme is not your own", cx);
            return;
        };
        let name = theme.name.clone();
        if let Err(why) = set_aside(&config, &id) {
            self.status = Some(StatusLine::failed(format!(
                "The theme {name} was not put aside: {why}"
            )));
            self.theme_editor_acted(cx);
            return;
        }
        let library = library::load(&config);
        let line = if let Some(built_in) = library.named(&id) {
            self.apply_appearance(window, cx);
            format!(
                "Your own {name} is put aside, in themes/.aside. The built-in {} is used",
                built_in.name
            )
        } else {
            let mut look = vec![("appearance.colours.theme", Some(KYUBI))];
            let taken = wanted.takes().filter(|(_, from)| *from == id);
            look.extend(taken.map(|(taken, _)| (taken.key(), None)));
            self.save_look(&look, "", window, cx);
            format!("Your theme {name} is put aside, in themes/.aside")
        };
        self.status = Some(line.into());
        self.theme_editor_acted(cx);
    }

    /// `theme_editor::PointAt`: on, or off again.
    fn point_at_colour(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.shut_theme_field(window, cx);
        // Escape ends it there, and the colour is selected there.
        self.open_theme_editor(window, cx);
        let editor = &mut self.theme_editor;
        editor.pointing = match editor.pointing {
            None => Some(super::pointing::Pointed::default()),
            Some(_) => None,
        };
        self.theme_editor_acted(cx);
    }

    /// Whether the selected colour can be made readable.
    pub(super) fn theme_can_fix(&self) -> bool {
        match self.theme_editor.selected() {
            Line::Colour(token) => matches!(
                verdict::verdict(&self.tokens, token),
                Verdict::Held {
                    good: false,
                    fix: Some(_),
                    ..
                }
            ),
            Line::From | Line::Setting(_) => false,
        }
    }

    /// Whether the selected value has a change to take back.
    pub(super) fn theme_can_reset(&self) -> bool {
        let draft = &self.theme_editor.draft;
        match self.theme_editor.selected() {
            Line::Colour(token) => draft.colour(scheme_of(self.look()), token).is_some(),
            Line::Setting(key) => draft.setting(key).is_some(),
            Line::From => draft.take(self.theme_part()).is_some(),
        }
    }

    /// Whether the chosen theme is the user's own.
    pub(super) fn theme_shown_own(&self, cx: &App) -> bool {
        let wanted = Wanted::of(self.window_profile(), cx);
        let id = wanted.appearance.theme.as_str();
        library::library().named(id).is_some_and(|theme| theme.own)
    }

    /// How many changes the user may still want to save.
    pub(super) fn theme_unsaved(&self) -> usize {
        self.theme_editor.draft.len()
    }

    /// The editor's panel in the semantic snapshot.
    pub(super) fn theme_editor_snap(&self, cx: &App) -> ThemeEditorSnap {
        let wanted = Wanted::of(self.window_profile(), cx);
        let id = wanted.appearance.theme.as_str();
        let library = library::library();
        let theme = library.named(id);
        let editor = &self.theme_editor;
        let selected = editor.selected();
        let rows = lines(editor.tab).into_iter().map(|line| {
            let (title, value, changed, hard) = match line {
                Line::Colour(token) => {
                    let kind = scheme_of(self.look());
                    (
                        verdict::name(token).to_owned(),
                        self.colour_now(token).to_string(),
                        editor.draft.colour(kind, token).is_some(),
                        verdict::verdict(&self.tokens, token).is_bad(),
                    )
                }
                Line::From | Line::Setting(_) => {
                    let now = self.theme_line_setting(line, cx);
                    now.map_or_else(Default::default, |now| {
                        let text = now.text(line);
                        (now.title.to_owned(), text, now.changed, false)
                    })
                }
            };
            ThemeRowSnap {
                name: line.name(),
                title,
                value,
                changed,
                hard_to_read: hard,
                selected: line == selected,
            }
        });
        ThemeEditorSnap {
            theme: id.to_owned(),
            own: theme.is_some_and(|theme| theme.own),
            tab: match editor.tab {
                TabArg::Colours => "colours",
                TabArg::Shape => "shape",
                TabArg::Text => "text",
                TabArg::Icons => "icons",
                TabArg::Window => "window",
            },
            slider: match editor.slider {
                SliderArg::Lightness => "lightness",
                SliderArg::Colourfulness => "colourfulness",
                SliderArg::Hue => "hue",
            },
            open: match editor.open {
                Open::Nothing => None,
                Open::Field => Some("field"),
                Open::Choices(_) => Some("choices"),
                Open::Themes(_) => Some("themes"),
                Open::Name => Some("name"),
            },
            pointing: editor.pointing.is_some(),
            unsaved: self.theme_unsaved(),
            rows: rows.collect(),
        }
    }
}

/// The theme editor in the semantic snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeEditorSnap {
    /// The id of the chosen theme, which saving writes.
    pub theme: String,
    /// Whether that is the user's own.
    pub own: bool,
    /// `colours`, `shape`, `text` or `icons`.
    pub tab: &'static str,
    /// `lightness`, `colourfulness` or `hue`.
    pub slider: &'static str,
    /// `field`, `choices`, `themes` or `name`, while one is open.
    pub open: Option<&'static str>,
    /// Whether a click in the window selects a colour.
    pub pointing: bool,
    /// How many changes are not saved.
    pub unsaved: usize,
    /// The values of the tab.
    pub rows: Vec<ThemeRowSnap>,
}

/// One value of the theme editor in the semantic snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeRowSnap {
    /// What `theme_editor::Select` takes.
    pub name: &'static str,
    /// What it is called.
    pub title: String,
    /// Its value as text.
    pub value: String,
    /// Whether it is changed and not saved.
    pub changed: bool,
    /// Whether it is a colour that is hard to read.
    pub hard_to_read: bool,
    /// Whether it is selected.
    pub selected: bool,
}
