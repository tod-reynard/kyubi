// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! `kyubi_core::window_chrome` against tables written from D1223 and the
//! plan for native looks, not from the code: every case of each.

use kyubi_core::system_looks::Desktop;
use kyubi_core::window_chrome::{
    Borders, Button, Centre, CloseSide, Drawer, Edge, Group, Has, Look, Placement, Stand, Stands,
    Style, apart, closes_at_left, drawer, edge, merges, moved_to, stand, stands,
};

const DESKTOPS: [Desktop; 5] = [
    Desktop::Windows,
    Desktop::MacOs,
    Desktop::Gnome,
    Desktop::Kde,
    Desktop::Linux,
];
const PLACES: [Placement; 4] = [
    Placement::System,
    Placement::Left,
    Placement::Right,
    Placement::Hidden,
];

/// WC-1, WC-2: each look on each desktop, at the system's place.
#[test]
fn who_draws_the_buttons() {
    use Look::{Adwaita, Breeze, Fluent, MacOs, Theme};
    // The columns are Windows, macOS, GNOME, KDE and another Linux; none is
    // the system's own three lights.
    let table = [
        (
            Style::Theme,
            [Some(Theme), None, Some(Theme), Some(Theme), Some(Theme)],
        ),
        (
            Style::System,
            [Some(Fluent), None, Some(Adwaita), Some(Breeze), Some(Theme)],
        ),
        (Style::Fluent, [Some(Fluent); 5]),
        (
            Style::MacOs,
            [Some(MacOs), None, Some(MacOs), Some(MacOs), Some(MacOs)],
        ),
        (Style::Adwaita, [Some(Adwaita); 5]),
        (Style::Breeze, [Some(Breeze); 5]),
    ];
    for (style, looks) in table {
        for (desktop, look) in DESKTOPS.into_iter().zip(looks) {
            let want = look.map_or(Drawer::System, Drawer::Kyubi);
            for place in [Placement::System, Placement::Left] {
                assert!(drawer(style, place, desktop, false) == want);
            }
            // The system can't draw its lights at the right.
            let moved = match (style, look) {
                (Style::Theme, None) => Theme,
                (_, None) => MacOs,
                (_, Some(look)) => look,
            };
            assert!(drawer(style, Placement::Right, desktop, false) == Drawer::Kyubi(moved));
            assert!(drawer(style, Placement::Hidden, desktop, false) == Drawer::Nobody);
            for place in PLACES {
                assert!(drawer(style, place, desktop, true) == Drawer::System);
            }
        }
    }
}

/// WC-3: where they stand, and which order they have when they are moved.
#[test]
fn where_the_buttons_stand() {
    for desktop in DESKTOPS {
        assert!(stand(Placement::Left, desktop) == Stand::Left);
        assert!(stand(Placement::Right, desktop) == Stand::Right);
        let own = match desktop {
            Desktop::Windows => Stand::Right,
            Desktop::MacOs => Stand::Left,
            Desktop::Gnome | Desktop::Kde | Desktop::Linux => Stand::Listed,
        };
        assert!(stand(Placement::System, desktop) == own);
    }
    for bits in 0..8_u8 {
        let has = Has {
            minimize: bits & 1 != 0,
            maximize: bits & 2 != 0,
            close: bits & 4 != 0,
        };
        let there = |button: &Button| match button {
            Button::Minimize => has.minimize,
            Button::Maximize => has.maximize,
            Button::Close => has.close,
        };
        let left = [Button::Close, Button::Minimize, Button::Maximize];
        let right = [Button::Minimize, Button::Maximize, Button::Close];
        for (order, at_left) in [(left, true), (right, false)] {
            let want: Vec<Button> = order.into_iter().filter(there).collect();
            assert!(moved_to(has, at_left) == want, "{bits:03b}");
        }
    }
}

/// WC-4.
#[test]
fn the_side_a_tab_closes_on() {
    for macos in [false, true] {
        assert_eq!(closes_at_left(CloseSide::Auto, macos), macos);
        assert!(closes_at_left(CloseSide::Left, macos));
        assert!(!closes_at_left(CloseSide::Right, macos));
    }
}

/// WC-5: one thing less than all that is asked for, and the header stays in
/// its panel.
#[test]
fn a_header_in_the_bar_needs_all_of_it() {
    let alone = Centre {
        groups: 1,
        tabs: 1,
        headed: true,
        zoomed: false,
    };
    assert!(merges(true, alone, true));
    assert!(!merges(false, alone, true));
    assert!(!merges(true, alone, false));
    for not in [
        Centre { groups: 0, ..alone },
        Centre { groups: 2, ..alone },
        Centre { tabs: 2, ..alone },
        Centre {
            headed: false,
            ..alone
        },
        Centre {
            zoomed: true,
            ..alone
        },
    ] {
        assert!(!merges(true, not, true));
    }
}

/// WC-6.
#[test]
fn the_line_round_a_panel() {
    for bits in 0..32_u8 {
        let [own, apart, lines, marked, high] = [1, 2, 4, 8, 16].map(|bit| bits & bit != 0);
        for borders in [Borders::Nothing, Borders::Hairline, Borders::Solid] {
            let want = match borders {
                _ if marked => Edge::Focus,
                _ if !apart || !lines => Edge::Nothing,
                Borders::Solid => Edge::Strong,
                Borders::Hairline => Edge::Faint,
                Borders::Nothing if high && !own => Edge::Faint,
                Borders::Nothing => Edge::Nothing,
            };
            assert!(
                edge(borders, own, apart, lines, marked, high) == want,
                "{bits:05b}"
            );
        }
    }
}

/// WC-7.
#[test]
fn how_the_navigator_stands() {
    for bits in 0..8_u8 {
        let group = Group {
            docked: bits & 1 != 0,
            over: bits & 2 != 0,
            navigator: bits & 4 != 0,
        };
        for style in [Stands::Panel, Stands::Embedded, Stands::Floating] {
            let want = if bits == 0b101 { style } else { Stands::Panel };
            assert!(stands(style, group) == want, "{bits:03b}");
        }
    }
    for gaps in [false, true] {
        assert_eq!(apart(Stands::Panel, gaps), gaps);
        assert!(!apart(Stands::Embedded, gaps));
        assert!(apart(Stands::Floating, gaps));
    }
}
