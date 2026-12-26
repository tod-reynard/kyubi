// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Sending a sticker from the picker
//! ([D512](../../../../docs/architecture.md#decision-records);
//! [ui-and-keyboard.md, Custom emoji and stickers](../../../../docs/ui-and-keyboard.md#custom-emoji-and-stickers)).
//!
//! A sticker goes out as soon as it is taken, through the checks of any
//! message (`nontext.rs`).

use gpui::{Context, Window};
use kyubi_matrix::account::image_packs::PackImage;

use super::Workspace;
use super::messages_at::MessagesAt;
use super::nontext::What;

impl Workspace {
    /// `composer::PickSticker`: opens the picker with the stickers for the
    /// focused panel's room.
    pub(super) fn pick_sticker(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.pick_emoji(window, cx);
        if let Some(picker) = &self.emoji_picker {
            picker.show_stickers(window, cx);
        }
    }

    /// Sends `image` where the picker was open for it.
    pub(super) fn sticker_taken(
        &mut self,
        at: MessagesAt,
        image: PackImage,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.refuse_read_only(at.panel, cx) {
            return;
        }
        if self.is_editing(at.panel.raw()) {
            return self.refuse("Refused: end the edit before you send a sticker", cx);
        }
        match self.to_send(at, What::Sticker(Box::new(image)), true) {
            Ok(sticker) => self.send_nontext(sticker, false, window, cx),
            Err(why) => self.refuse(why, cx),
        }
    }
}
