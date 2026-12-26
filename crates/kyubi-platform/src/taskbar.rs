// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A window's button in the Windows taskbar: the picture over its icon and
//! its flashing (D832). What it shows and when it flashes the caller has
//! decided.
//!
//! A window is named by its `HWND` as a number. Windows checks it on every
//! call here, so that one that is gone is an error and nothing worse. The
//! calls belong on the thread that made the window, where COM is running.

use std::cell::RefCell;
use std::io;
use std::rc::Rc;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::UI::Shell::{
    DefSubclassProc, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO,
    FLASHWINFO_FLAGS, FlashWindowEx, GetForegroundWindow, HICON, RegisterWindowMessageW,
    WM_NCDESTROY,
};
use windows::core::{HSTRING, w};

/// How often a brief flash flashes.
const BRIEF: u32 = 3;

/// Names this module's subclass of a window among others'.
const SUBCLASS: usize = 0x6B79_7562;

/// A picture over a taskbar button's icon.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overlay {
    /// Its width and its height in pixels.
    pub size: u16,
    /// Its pixels, row by row from the top: red, green, blue and alpha, the
    /// colours not multiplied by it.
    pub rgba: Vec<u8>,
    /// What it says, for a screen reader.
    pub text: String,
}

thread_local! {
    /// What this thread's windows show, for when Windows makes a button
    /// anew.
    static SHOWN: RefCell<Vec<(isize, Rc<Overlay>)>> = const { RefCell::new(Vec::new()) };
}

/// Shows `overlay` over the icon of `window`'s taskbar button, or nothing,
/// and again whenever Windows makes the button anew, as it does after
/// Explorer has restarted. Before there is a button nothing is seen, and it
/// comes with the button.
///
/// # Errors
///
/// When there is no such window on this thread, the pixels are not `size` by
/// `size`, or the taskbar cannot be reached.
pub fn set_overlay(window: isize, overlay: Option<Overlay>) -> io::Result<()> {
    if overlay
        .as_ref()
        .is_some_and(|o| o.rgba.len() != usize::from(o.size) * usize::from(o.size) * 4)
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    listen(window)?;
    let overlay = overlay.map(Rc::new);
    SHOWN.with_borrow_mut(|shown| {
        shown.retain(|(of, _)| *of != window);
        shown.extend(overlay.clone().map(|overlay| (window, overlay)));
    });
    show(window, overlay.as_deref())
}

/// Flashes `window`'s taskbar button: a few times, or `until_opened`, that
/// is until the window comes to the foreground.
pub fn flash(window: isize, until_opened: bool) {
    if until_opened {
        flash_window(window, FLASHW_TRAY | FLASHW_TIMERNOFG, 0);
    } else {
        flash_window(window, FLASHW_TRAY, BRIEF);
    }
}

/// Ends the flashing of `window`'s taskbar button and takes its highlight
/// away.
pub fn stop_flash(window: isize) {
    flash_window(window, FLASHW_STOP, 0);
    // That call leaves the button as lit as it is at the moment. The
    // taskbar takes the light off a button it shows as the active one.
    // Without a taskbar there is no light.
    let _unlit = unlight(window);
}

/// Has the taskbar show `window`'s button as the active one, and then that
/// of the window that is in front. Neither window is activated.
#[expect(unsafe_code, reason = "Win32 taskbar button (D35, D832)")]
fn unlight(window: isize) -> io::Result<()> {
    let taskbar = taskbar()?;
    // SAFETY: `taskbar` is a live interface that `HrInit` was called on, and
    // it checks the window.
    unsafe { taskbar.ActivateTab(hwnd(window)) }?;
    // SAFETY: a plain read.
    let in_front = unsafe { GetForegroundWindow() };
    // SAFETY: as above; the handle is null when no window is in front.
    unsafe { taskbar.ActivateTab(in_front) }?;
    Ok(())
}

const fn hwnd(window: isize) -> HWND {
    HWND(std::ptr::without_provenance_mut(window.cast_unsigned()))
}

#[expect(unsafe_code, reason = "Win32 taskbar button (D35, D832)")]
fn flash_window(window: isize, how: FLASHWINFO_FLAGS, times: u32) {
    let Ok(size) = u32::try_from(size_of::<FLASHWINFO>()) else {
        return;
    };
    let info = FLASHWINFO {
        cbSize: size,
        hwnd: hwnd(window),
        dwFlags: how,
        uCount: times,
        dwTimeout: 0,
    };
    // SAFETY: `info` is a FLASHWINFO with its size set, read during the call.
    // The handle may be any: the call checks it. It answers whether the
    // window was active before, which nobody asks.
    let _was_active = unsafe { FlashWindowEx(&raw const info) };
}

/// The message Windows sends to a window whose taskbar button it has made.
#[expect(unsafe_code, reason = "Win32 registered message (D35, D832)")]
fn button_created() -> u32 {
    static MESSAGE: OnceLock<u32> = OnceLock::new();
    *MESSAGE.get_or_init(|| {
        // SAFETY: the name is a static string that ends in a zero.
        unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) }
    })
}

/// Has [`heard`] called for `window`'s messages. Asked again it changes
/// nothing.
#[expect(unsafe_code, reason = "Win32 window subclass (D35, D832)")]
fn listen(window: isize) -> io::Result<()> {
    // SAFETY: `heard` has the signature of a SUBCLASSPROC, lives as long as
    // the process and takes no data. The call refuses a handle that is no
    // window of this thread.
    let done = unsafe { SetWindowSubclass(hwnd(window), Some(heard), SUBCLASS, 0) };
    if done.as_bool() {
        Ok(())
    } else {
        Err(io::ErrorKind::NotFound.into())
    }
}

/// Shows a window's picture again when its button was made anew, and passes
/// every message on.
#[expect(unsafe_code, reason = "Win32 window subclass (D35, D832)")]
unsafe extern "system" fn heard(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _id: usize,
    _data: usize,
) -> LRESULT {
    let of = window.0.addr().cast_signed();
    if message == WM_NCDESTROY {
        SHOWN.with_borrow_mut(|shown| shown.retain(|(shown, _)| *shown != of));
        // SAFETY: the window exists while it is told this, and the pair of
        // function and number is the one `listen` gave.
        let _removed = unsafe { RemoveWindowSubclass(window, Some(heard), SUBCLASS) };
    } else if message != 0 && message == button_created() {
        // Copied out first: the call below may let other messages in.
        let overlay = SHOWN.with_borrow(|shown| {
            let own = shown.iter().find(|(shown, _)| *shown == of);
            own.map(|(_, overlay)| Rc::clone(overlay))
        });
        if let Some(overlay) = overlay {
            let _shown_or_not = show(of, Some(&overlay));
        }
    }
    // SAFETY: these are the message's own values, unchanged, passed on from
    // within the subclass procedure, as each of them must be.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}

/// The shell's taskbar.
#[expect(unsafe_code, reason = "Win32 taskbar button (D35, D832)")]
fn taskbar() -> io::Result<ITaskbarList3> {
    // SAFETY: a plain COM activation of the shell's own class; where COM is
    // not running it is an error.
    let taskbar: ITaskbarList3 =
        unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER) }?;
    // SAFETY: `taskbar` is a live interface, which asks for this call before
    // any other.
    unsafe { taskbar.HrInit() }?;
    Ok(taskbar)
}

#[expect(unsafe_code, reason = "Win32 taskbar button (D35, D832)")]
fn show(window: isize, overlay: Option<&Overlay>) -> io::Result<()> {
    let taskbar = taskbar()?;
    let icon = overlay.map(Icon::new).transpose()?;
    let handle = icon.as_ref().map_or_else(HICON::default, |icon| icon.0);
    let text = HSTRING::from(overlay.map_or("", |overlay| overlay.text.as_str()));
    // SAFETY: the icon is live, or null to take the picture away, and the
    // text ends in a zero; the shell copies both during the call and checks
    // the window.
    unsafe { taskbar.SetOverlayIcon(hwnd(window), handle, &text) }?;
    Ok(())
}

/// `rgba` in the order Windows has a pixel's bytes in.
fn blue_first(rgba: &[u8]) -> Vec<u8> {
    let mut bytes = rgba.to_vec();
    for pixel in bytes.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    bytes
}

/// An icon of this process, destroyed when dropped.
struct Icon(HICON);

impl Icon {
    #[expect(unsafe_code, reason = "Win32 icon (D35, D832)")]
    fn new(overlay: &Overlay) -> io::Result<Self> {
        let colours = blue_first(&overlay.rgba);
        let size = usize::from(overlay.size);
        if colours.len() != size * size * 4 {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        // One bit a pixel, in rows of whole 16-bit words. Windows goes by
        // the alpha of a 32-bit icon and not by this.
        let mask = vec![0_u8; size.div_ceil(16) * 2 * size];
        let side = i32::from(overlay.size);
        // SAFETY: `colours` holds `side` rows of `side` pixels of 32 bits
        // and `mask` as many rows of bits, both checked or made to size
        // above; the call copies them.
        let icon = unsafe { CreateIcon(None, side, side, 1, 32, mask.as_ptr(), colours.as_ptr()) }?;
        Ok(Self(icon))
    }
}

impl Drop for Icon {
    #[expect(unsafe_code, reason = "Win32 icon (D35, D832)")]
    fn drop(&mut self) {
        // SAFETY: the icon came from CreateIcon, nobody else has it, and it
        // is destroyed once.
        let _destroyed = unsafe { DestroyIcon(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, WINDOW_EX_STYLE, WINDOW_STYLE,
    };
    use windows::core::w;

    use super::{Overlay, SHOWN, blue_first, button_created, listen, set_overlay};

    fn overlay() -> Overlay {
        Overlay {
            size: 16,
            rgba: vec![200; 16 * 16 * 4],
            text: "1 unread message".to_owned(),
        }
    }

    #[expect(unsafe_code, reason = "a hidden window of the test's own")]
    fn window() -> HWND {
        // SAFETY: a system class, no parent and no data.
        unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("a test's window"),
                WINDOW_STYLE(0),
                0,
                0,
                10,
                10,
                None,
                None,
                None,
                None,
            )
        }
        .expect("a window")
    }

    #[test]
    fn a_picture_s_red_and_blue_change_places() {
        assert_eq!(
            blue_first(&[1, 2, 3, 4, 5, 6, 7, 8]),
            [3, 2, 1, 4, 7, 6, 5, 8]
        );
    }

    /// The picture is kept for a button made later, and only as long as its
    /// window lives.
    #[test]
    #[expect(unsafe_code, reason = "a hidden window of the test's own")]
    fn a_window_s_picture_goes_with_it() {
        let window = window();
        let of = window.0.addr().cast_signed();
        // The answer depends on whether the machine has a taskbar.
        let _shown = set_overlay(of, Some(overlay()));
        assert_eq!(SHOWN.with_borrow(Vec::len), 1);
        // SAFETY: the window is this thread's, and the message has no data.
        unsafe { SendMessageW(window, button_created(), None, None) };
        assert_eq!(SHOWN.with_borrow(Vec::len), 1);
        // SAFETY: the window is this thread's, and nobody uses it after.
        unsafe { DestroyWindow(window) }.expect("it is there");
        assert_eq!(SHOWN.with_borrow(Vec::len), 0);
        assert!(listen(of).is_err(), "no such window any more");
    }

    #[test]
    fn a_picture_of_another_size_is_refused() {
        let wrong = Overlay {
            size: 17,
            ..overlay()
        };
        let refused = set_overlay(0, Some(wrong)).expect_err("too few pixels");
        assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
    }
}
