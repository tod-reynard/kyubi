// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! How many pictures are decoded at once, and how many processes wait for
//! one, follow the settings of `advanced.decoding` while kyubi runs (D1201).

use std::time::Duration;

use gpui::App;
use kyubi_decoder::Tuning;
use kyubi_settings::groups::Decoding;
use kyubi_settings::store::{Context, Settings};

use crate::settings::SettingsGlobal;

/// Has the decoder of the accounts follow the settings, now and as they
/// change: from now on processes wait for the first picture. To call once the
/// settings and the accounts are in place.
pub fn follow(cx: &mut App) {
    let mut last = None;
    let mut apply = move |cx: &mut App| {
        let tuning = resolved(&cx.global::<SettingsGlobal>().0);
        // Any setting's change comes here, and being told again would start
        // processes whose time was over.
        if last.replace(tuning) != Some(tuning) {
            crate::picture::decoder(cx).tune(tuning);
        }
    };
    apply(cx);
    cx.observe_global::<SettingsGlobal>(apply).detach();
}

/// What the settings say, which the application has alone. The defaults where
/// they can't be read: nothing of the user's privacy rests on them.
fn resolved(settings: &Settings) -> Tuning {
    let set = settings
        .stack(&Context::Window {
            profile: kyubi_core::settings::DEFAULT_PROFILE,
        })
        .and_then(|stack| stack.group::<Decoding>())
        .unwrap_or_default();
    let minutes = set.ready_minutes.get();
    Tuning {
        at_once: set.at_once.get(),
        ready: set.ready.get(),
        ready_for: (minutes > 0).then(|| Duration::from_mins(minutes.into())),
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use gpui::{BorrowAppContext as _, TestAppContext};
    use kyubi_decoder::{Decoder, Program, Tuning};
    use kyubi_settings::edit::EditOp;
    use kyubi_settings::write::{Edit, Target};

    use super::{follow, resolved};
    use crate::settings::SettingsGlobal;

    /// The defaults are the decoder's own, and a change reaches it while
    /// kyubi runs.
    #[gpui::test]
    fn the_decoder_follows_its_settings(cx: &mut TestAppContext) {
        let (settings, _) = crate::keymap::live::tests::store("decoding");
        assert_eq!(resolved(&settings), Tuning::default());
        let decoder = Decoder::new(Program::at("no-such-program".into()));
        cx.update(|cx| {
            crate::picture::decode_with(decoder.clone());
            cx.set_global(SettingsGlobal(settings));
            follow(cx);
        });
        assert_eq!(decoder.at_once(), 3);
        for (key, value) in [
            ("advanced.decoding.at_once", 7),
            ("advanced.decoding.ready", 2),
            ("advanced.decoding.ready_minutes", 5),
        ] {
            let edit = Edit {
                target: Target::Application,
                condition: None,
                key: key.to_owned(),
                op: EditOp::Set(value.into()),
            };
            cx.update(|cx| {
                let written = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit));
                written.expect("written");
            });
        }
        assert_eq!(decoder.at_once(), 7);
        let set = cx.update(|cx| resolved(&cx.global::<SettingsGlobal>().0));
        let five = Some(Duration::from_mins(5));
        assert_eq!((set.ready, set.ready_for), (2, five));

        // Another setting's change does not tell it again.
        let own = Tuning { at_once: 4, ..set };
        decoder.tune(own);
        let edit = Edit {
            target: Target::Application,
            condition: None,
            key: "messages.media.animated_images".to_owned(),
            op: EditOp::Set("never".into()),
        };
        cx.update(|cx| {
            let written = cx.update_global::<SettingsGlobal, _>(|g, _| g.0.write(&edit));
            written.expect("written");
        });
        assert_eq!(decoder.at_once(), 4);
    }
}
