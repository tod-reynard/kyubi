// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! The top of a window and the edges in it: who draws the window's buttons,
//! in which look, at which end and in which order; on which side a tab's own
//! button to close it is; whether a room that is alone has its header in the
//! window's bar; how the navigator stands in the window; and which line a
//! panel or a card has round it.
//!
//! Component 202 of [verification.md](../../../docs/verification.md),
//! properties WC-1 to WC-7, from D1223. The shell says what the system and
//! the layout are like, and draws by the answers.
use crate::system_looks::Desktop;
use vstd::prelude::*;

verus! {

/// `appearance.window.controls_style`: the look of the window's buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// The theme's own.
    Theme,
    /// That of the system Kyubi runs on.
    System,
    /// Windows 11's.
    Fluent,
    /// The three lights of macOS.
    MacOs,
    /// GNOME's.
    Adwaita,
    /// KDE's.
    Breeze,
}

/// `appearance.window.controls_placement`: where the window's buttons are.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Where the system has them.
    System,
    /// All at the left end.
    Left,
    /// All at the right end.
    Right,
    /// Nowhere.
    Hidden,
}

/// A look that Kyubi draws the buttons in.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The theme's own.
    Theme,
    /// Windows 11's.
    Fluent,
    /// The three lights of macOS.
    MacOs,
    /// GNOME's.
    Adwaita,
    /// KDE's.
    Breeze,
}

/// Who draws the window's buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Drawer {
    /// The system, in a title bar of its own or in Kyubi's.
    System,
    /// Nobody, and those of the system are hidden.
    Nobody,
    /// Kyubi, and those of the system are hidden.
    Kyubi(Look),
}

/// WC-1. The look of a style on a desktop.
pub open spec fn spec_look(style: Style, desktop: Desktop) -> Look {
    match style {
        Style::Theme => Look::Theme,
        Style::Fluent => Look::Fluent,
        Style::MacOs => Look::MacOs,
        Style::Adwaita => Look::Adwaita,
        Style::Breeze => Look::Breeze,
        Style::System => match desktop {
            Desktop::Windows => Look::Fluent,
            Desktop::MacOs => Look::MacOs,
            Desktop::Gnome => Look::Adwaita,
            Desktop::Kde => Look::Breeze,
            Desktop::Linux => Look::Theme,
        },
    }
}

/// WC-2. Whether the system's own buttons in Kyubi's bar are what is asked
/// for. Only macOS has such, and draws them at the left in its own look.
pub open spec fn spec_are_the_systems(
    style: Style,
    placement: Placement,
    desktop: Desktop,
) -> bool {
    &&& desktop is MacOs
    &&& placement is System || placement is Left
    &&& style is Theme || style is System || style is MacOs
}

/// Decides who draws the window's buttons. `framed` is whether the system
/// draws a title bar of its own above Kyubi's.
///
/// - WC-1: a title bar of the system's has the buttons, whatever is asked
///   for, and Kyubi's then has none. Otherwise a hidden button is drawn by
///   nobody, and one that is drawn by Kyubi has the look asked for, which
///   for `System` is that of the desktop, and the theme's own where the
///   desktop has none that Kyubi knows.
/// - WC-2: on macOS the system's own are there, unless they are asked for at
///   the right or in another system's look.
pub fn drawer(style: Style, placement: Placement, desktop: Desktop, framed: bool) -> (r: Drawer)
    ensures
        framed ==> r is System,
        !framed ==> (r is System <==> spec_are_the_systems(style, placement, desktop)),
        r is Nobody <==> !framed && placement is Hidden,
        r matches Drawer::Kyubi(look) ==> look == spec_look(style, desktop),
        // A second time, by the desktop.
        !(desktop is MacOs) && !framed && !(placement is Hidden) ==> r is Kyubi,
        desktop is MacOs && !framed && placement is Right ==> r is Kyubi,
{
    if framed {
        return Drawer::System;
    }
    if matches!(placement, Placement::Hidden) {
        return Drawer::Nobody;
    }
    if matches!(desktop, Desktop::MacOs) && !matches!(placement, Placement::Right)
        && matches!(
        style,
        Style::Theme | Style::System | Style::MacOs
    ) {
        return Drawer::System;
    }
    let look = match style {
        Style::Theme => Look::Theme,
        Style::Fluent => Look::Fluent,
        Style::MacOs => Look::MacOs,
        Style::Adwaita => Look::Adwaita,
        Style::Breeze => Look::Breeze,
        Style::System => match desktop {
            Desktop::Windows => Look::Fluent,
            Desktop::MacOs => Look::MacOs,
            Desktop::Gnome => Look::Adwaita,
            Desktop::Kde => Look::Breeze,
            Desktop::Linux => Look::Theme,
        },
    };
    Drawer::Kyubi(look)
}

/// Where the buttons that Kyubi draws stand.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stand {
    /// At the ends and in the order that the desktop's settings list.
    Listed,
    /// All at the left, in the order of [`moved_to`].
    Left,
    /// All at the right, in the order of [`moved_to`].
    Right,
}

/// Decides where the buttons stand that Kyubi draws on `desktop`.
///
/// WC-3: at the end that is asked for. Where that is the system's, it is the
/// right on Windows and the left on macOS, whatever look they have, and on
/// Linux what the desktop's settings list. Hidden ones are drawn nowhere
/// (WC-1), so for them any answer will do.
pub fn stand(placement: Placement, desktop: Desktop) -> (r: Stand)
    ensures
        placement is Left ==> r is Left,
        placement is Right ==> r is Right,
        placement is System && desktop is Windows ==> r is Right,
        placement is System && desktop is MacOs ==> r is Left,
        placement is System && !(desktop is Windows) && !(desktop is MacOs) ==> r is Listed,
{
    match placement {
        Placement::Left => Stand::Left,
        Placement::Right => Stand::Right,
        Placement::System | Placement::Hidden => match desktop {
            Desktop::Windows => Stand::Right,
            Desktop::MacOs => Stand::Left,
            Desktop::Gnome | Desktop::Kde | Desktop::Linux => Stand::Listed,
        },
    }
}

/// Which of the window's buttons are somewhere.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Has {
    /// Minimize.
    pub minimize: bool,
    /// Maximize, or restore.
    pub maximize: bool,
    /// Close.
    pub close: bool,
}

/// One of the window's buttons.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Button {
    /// Minimize.
    Minimize,
    /// Maximize, or restore.
    Maximize,
    /// Close.
    Close,
}

/// WC-3. Whether `has` has a button.
pub open spec fn spec_has(has: Has, button: Button) -> bool {
    match button {
        Button::Minimize => has.minimize,
        Button::Maximize => has.maximize,
        Button::Close => has.close,
    }
}

/// WC-3. How near to the middle of the window a button stands at an end it
/// was moved to: the button that closes the window is the outermost, and
/// beside it at the left the one that minimizes, as macOS and GNOME have it,
/// and at the right the one that maximizes, as Windows has it.
pub open spec fn spec_inward(button: Button, at_left: bool) -> int {
    match button {
        Button::Close => 0,
        Button::Minimize => if at_left {
            1
        } else {
            2
        },
        Button::Maximize => if at_left {
            2
        } else {
            1
        },
    }
}

/// WC-3. Puts the buttons of `has` in their order at one end, from left to
/// right.
///
/// WC-3: exactly those of `has` are there, each once. Seen from the
/// window's outer edge they stand as [`spec_inward`] has it, so the one that
/// closes the window is always at the edge.
pub fn moved_to(has: Has, at_left: bool) -> (r: Vec<Button>)
    ensures
        forall|b: Button| #[trigger] r@.contains(b) <==> spec_has(has, b),
        forall|i: int, j: int|
            0 <= i < j < r@.len() ==> if at_left {
                spec_inward(#[trigger] r@[i], true) < spec_inward(#[trigger] r@[j], true)
            } else {
                spec_inward(r@[i], false) > spec_inward(r@[j], false)
            },
{
    let mut r: Vec<Button> = Vec::new();
    if at_left {
        if has.close {
            r.push(Button::Close);
        }
        if has.minimize {
            r.push(Button::Minimize);
        }
        if has.maximize {
            r.push(Button::Maximize);
        }
    } else {
        if has.minimize {
            r.push(Button::Minimize);
        }
        if has.maximize {
            r.push(Button::Maximize);
        }
        if has.close {
            r.push(Button::Close);
        }
    }
    proof {
        let all = spec_moved(has, at_left);
        assert(r@ =~= all);
        let n = |there: bool|
            if there {
                1int
            } else {
                0int
            };
        if at_left {
            assert(has.close ==> all[0] is Close);
            assert(has.minimize ==> all[n(has.close)] is Minimize);
            assert(has.maximize ==> all[n(has.close) + n(has.minimize)] is Maximize);
        } else {
            assert(has.minimize ==> all[0] is Minimize);
            assert(has.maximize ==> all[n(has.minimize)] is Maximize);
            assert(has.close ==> all[n(has.minimize) + n(has.maximize)] is Close);
        }
    }
    r
}

/// The buttons of `has` at an end, in their order.
spec fn spec_moved(has: Has, at_left: bool) -> Seq<Button> {
    let one = |there: bool, button: Button|
        if there {
            seq![button]
        } else {
            seq![]
        };
    if at_left {
        one(has.close, Button::Close) + one(has.minimize, Button::Minimize) + one(
            has.maximize,
            Button::Maximize,
        )
    } else {
        one(has.minimize, Button::Minimize) + one(has.maximize, Button::Maximize) + one(
            has.close,
            Button::Close,
        )
    }
}

/// `appearance.shape.tab_close_side`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum CloseSide {
    /// As the look of the tabs has it.
    Auto,
    /// At the left.
    Left,
    /// At the right.
    Right,
}

/// Decides whether a tab's button to close it stands at its left.
/// `tabs_of_macos` is whether tabs look as those of macOS do.
///
/// WC-4: where a side is asked for it is that one, and otherwise the left
/// for tabs as macOS has them, and the right for every other.
pub fn closes_at_left(side: CloseSide, tabs_of_macos: bool) -> (r: bool)
    ensures
        side is Left ==> r,
        side is Right ==> !r,
        side is Auto ==> r == tabs_of_macos,
{
    match side {
        CloseSide::Auto => tabs_of_macos,
        CloseSide::Left => true,
        CloseSide::Right => false,
    }
}

/// What the centre of a window shows, for [`merges`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Centre {
    /// How many tab groups it has.
    pub groups: usize,
    /// How many tabs the focused or only one has.
    pub tabs: usize,
    /// Whether the panel that is shown has a header of its own, as a room
    /// and a view that is alone have.
    pub headed: bool,
    /// Whether one group fills the window alone for now.
    pub zoomed: bool,
}

/// Decides whether the header of what the window shows stands in the
/// window's bar. `wanted` is `appearance.window.header_merge`, and `roomy`
/// whether the bar has the width for it.
///
/// WC-5: only where that is wanted, and where there is one panel in the
/// centre alone, so that it is plain whose header it is, it has one, and the
/// bar has room for it. Otherwise each panel has its own, as it has where
/// nothing is merged.
pub fn merges(wanted: bool, centre: Centre, roomy: bool) -> (r: bool)
    ensures
        r == (wanted && centre.groups == 1 && centre.tabs == 1 && centre.headed && !centre.zoomed
            && roomy),
{
    wanted && centre.groups == 1 && centre.tabs == 1 && centre.headed && !centre.zoomed && roomy
}

/// `appearance.shape.navigator_style`, and how a tab group stands in the
/// window by it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Stands {
    /// As every panel does.
    Panel,
    /// On the window itself, without an edge or a ground of its own.
    Embedded,
    /// On a card of its own.
    Floating,
}

/// What a tab group is, for [`stands`].
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Group {
    /// Whether it is in a dock and not in the centre.
    pub docked: bool,
    /// Whether it lies over the centre and not beside it.
    pub over: bool,
    /// Whether the navigator is its one tab.
    pub navigator: bool,
}

/// Decides how a tab group stands in the window, where `style` is asked of
/// the navigator.
///
/// WC-7: as asked where it is the navigator alone in a dock beside the
/// centre, and as every panel otherwise: over the centre it needs a ground,
/// and with other tabs it has their bar.
pub fn stands(style: Stands, group: Group) -> (r: Stands)
    ensures
        group.docked && !group.over && group.navigator ==> r == style,
        !(group.docked && !group.over && group.navigator) ==> r is Panel,
{
    if group.docked && !group.over && group.navigator {
        style
    } else {
        Stands::Panel
    }
}

/// Decides whether there is space round a tab group that stands as `how`, in
/// a window with or without `gaps` between its panels: a floating one always
/// has some, one on the window itself never has an edge to keep apart, and
/// any other has it where there are gaps (WC-7).
pub fn apart(how: Stands, gaps: bool) -> (r: bool)
    ensures
        how is Floating ==> r,
        how is Embedded ==> !r,
        how is Panel ==> r == gaps,
{
    match how {
        Stands::Floating => true,
        Stands::Embedded => false,
        Stands::Panel => gaps,
    }
}

/// `appearance.shape.panel_borders` and `appearance.shape.card_borders`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Borders {
    /// No line.
    Nothing,
    /// A faint one.
    Hairline,
    /// As strong a one as a button has.
    Solid,
}

/// The line round a panel or a card.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// None, and nothing is kept free for it.
    Nothing,
    /// A faint one.
    Faint,
    /// A strong one.
    Strong,
    /// The one that tells which panel has the focus, or in high contrast
    /// which card does.
    Focus,
}

/// Decides the line round a panel or a card. `own` is whether `borders` is
/// the user's own choice and not a theme's; `apart` whether there is space
/// round it, without which its neighbour is its edge; `lines` whether
/// outlines are drawn at all; `marked` whether its frame is to mark it as the
/// focused one; and `high_contrast` whether the look is one of high
/// contrast. Who took the outlines away is not asked: that a theme may is
/// D1133's.
///
/// WC-6: the mark of the focus is always there, whatever is said of borders.
/// Otherwise only what stands apart has a line: the one asked for, where
/// outlines are drawn at all. In high contrast a theme can't leave it out,
/// since a ground alone may not tell a panel from what is behind, and the
/// user can.
#[expect(clippy::fn_params_excessive_bools, reason = "five independent facts of a panel")]
pub fn edge(
    borders: Borders,
    own: bool,
    apart: bool,
    lines: bool,
    marked: bool,
    high_contrast: bool,
) -> (r: Edge)
    ensures
        r is Focus <==> marked,
        !marked && !(apart && lines) ==> r is Nothing,
        !marked && apart && lines ==> match borders {
            Borders::Nothing => if high_contrast && !own {
                r is Faint
            } else {
                r is Nothing
            },
            Borders::Hairline => r is Faint,
            Borders::Solid => r is Strong,
        },
{
    if marked {
        return Edge::Focus;
    }
    if !apart || !lines {
        return Edge::Nothing;
    }
    match borders {
        Borders::Nothing => if high_contrast && !own {
            Edge::Faint
        } else {
            Edge::Nothing
        },
        Borders::Hairline => Edge::Faint,
        Borders::Solid => Edge::Strong,
    }
}

} // verus!
