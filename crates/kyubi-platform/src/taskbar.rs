// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! A window's button in the Windows taskbar: the picture over its icon and
//! its flashing (D832), and the tasks in the menu of the program's icon
//! ([`set_tasks`], D1341). What it shows and when it flashes the caller has
//! decided.
//!
//! A window is named by its `HWND` as a number. Windows checks it on every
//! call here, so that one that is gone is an error and nothing worse. The
//! calls belong on the thread that made the window, where COM is running.

use std::cell::RefCell;
use std::io;
use std::path::Path;
use std::rc::Rc;
use std::sync::OnceLock;

use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::Storage::EnhancedStorage::PKEY_Title;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::Win32::UI::Shell::Common::{IObjectArray, IObjectCollection};
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::Win32::UI::Shell::{
    DefSubclassProc, DestinationList, EnumerableObjectCollection, ICustomDestinationList,
    IShellLinkW, ITaskbarList3, RemoveWindowSubclass, SetWindowSubclass, ShellLink, TaskbarList,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateIcon, DestroyIcon, FLASHW_STOP, FLASHW_TIMERNOFG, FLASHW_TRAY, FLASHWINFO,
    FLASHWINFO_FLAGS, FlashWindowEx, HICON, RegisterWindowMessageW, WM_NCDESTROY,
};
use windows::core::{GUID, HSTRING, Interface, w};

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

/// Ends the flashing of `window`'s taskbar button. The button may stay lit
/// until the window is opened: the one way known to take the light off, to
/// tell the taskbar which button is the active one, changes what a click on
/// other programs' buttons does (B843).
pub fn stop_flash(window: isize) {
    flash_window(window, FLASHW_STOP, 0);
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

/// An entry in the menu of the program's icon, which starts the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Task {
    /// What the menu calls it.
    pub title: &'static str,
    /// The one argument the program is started with: a flag, without a space
    /// or a quote. Windows shows no task that has none.
    pub argument: &'static str,
}

/// Puts `tasks`, and nothing else, into the menu that Windows shows for the
/// icon of the application `app_id`, on the taskbar and in the Start menu,
/// also while it does not run. Each starts `program`. Windows keeps them in a
/// file of the user's.
///
/// COM runs for the length of the call on the thread that makes it, which
/// should not be one that draws: the list is written to the disk.
///
/// # Errors
///
/// When an argument is no plain flag, or the shell does not take the list.
pub fn set_tasks(app_id: &str, program: &Path, tasks: &[Task]) -> io::Result<()> {
    let plain = |argument: &str| {
        argument.starts_with("--") && !argument.contains(|c: char| c.is_whitespace() || c == '"')
    };
    if !tasks.iter().all(|task| plain(task.argument)) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let _com = Com::start();
    write_tasks(app_id, program, tasks).map_err(|e| crate::windows::win_err(&e))
}

/// A new object of the shell's own class `class`.
#[expect(unsafe_code, reason = "Win32 jump list (D35, D1341)")]
fn made<T: Interface>(class: &GUID) -> windows::core::Result<T> {
    // SAFETY: a plain COM activation; where COM is not running it is an error.
    unsafe { CoCreateInstance(class, None, CLSCTX_INPROC_SERVER) }
}

/// What the menu has for `task`.
#[expect(unsafe_code, reason = "Win32 jump list (D35, D1341)")]
fn entry(program: &HSTRING, task: &Task) -> windows::core::Result<IShellLinkW> {
    let link: IShellLinkW = made(&ShellLink)?;
    let argument = HSTRING::from(task.argument);
    let title = PROPVARIANT::from(task.title);
    // SAFETY: `link` is live and copies the string, which ends in a zero.
    unsafe { link.SetPath(program) }?;
    // SAFETY: as above.
    unsafe { link.SetArguments(&argument) }?;
    // SAFETY: as above.
    unsafe { link.SetIconLocation(program, 0) }?;
    let store: IPropertyStore = link.cast()?;
    // SAFETY: `store` is live, and the key and the value are read in the call.
    unsafe { store.SetValue(&PKEY_Title, &raw const title) }?;
    // SAFETY: `store` is live.
    unsafe { store.Commit() }?;
    Ok(link)
}

#[expect(unsafe_code, reason = "Win32 jump list (D35, D1341)")]
fn write_tasks(app_id: &str, program: &Path, tasks: &[Task]) -> windows::core::Result<()> {
    let app_id = HSTRING::from(app_id);
    let program = HSTRING::from(program);
    let entries: IObjectCollection = made(&EnumerableObjectCollection)?;
    for task in tasks {
        let entry = entry(&program, task)?;
        // SAFETY: both are live, and `entries` keeps `entry` by a count of its
        // own.
        unsafe { entries.AddObject(&entry) }?;
    }
    let list: ICustomDestinationList = made(&DestinationList)?;
    // SAFETY: `list` is live, as in each call below, and copies the string,
    // which ends in a zero.
    unsafe { list.SetAppID(&app_id) }?;
    let mut slots = 0;
    // What the user took off the list is never a task.
    // SAFETY: `slots` is a number to write to.
    let _taken_off: IObjectArray = unsafe { list.BeginList(&raw mut slots) }?;
    // SAFETY: `entries` is live.
    unsafe { list.AddUserTasks(&entries) }?;
    // SAFETY: it ends what `BeginList` began.
    unsafe { list.CommitList() }
}

/// COM on this thread, until dropped.
struct Com(bool);

impl Com {
    #[expect(unsafe_code, reason = "COM for a thread (D35, D1341)")]
    fn start() -> Self {
        // SAFETY: the call takes no pointer. It fails where the thread has COM
        // of another kind already, which serves as well and is not ended here.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    #[expect(unsafe_code, reason = "COM for a thread (D35, D1341)")]
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: it ends the one start that this value stands for, on the
            // same thread, after every interface made since is gone.
            unsafe { CoUninitialize() };
        }
    }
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
    use windows::Win32::UI::Shell::{DestinationList, ICustomDestinationList};
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, SendMessageW, WINDOW_EX_STYLE, WINDOW_STYLE,
    };
    use windows::core::{HSTRING, w};

    use super::{
        Com, Overlay, SHOWN, Task, blue_first, button_created, listen, made, set_overlay, set_tasks,
    };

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

    /// Takes the list of the application `app_id` away.
    #[expect(unsafe_code, reason = "the test's own list")]
    fn delete_tasks(app_id: &str) {
        let _com = Com::start();
        let list: ICustomDestinationList = made(&DestinationList).expect("the shell");
        // SAFETY: `list` is live, and the string ends in a zero.
        unsafe { list.DeleteList(&HSTRING::from(app_id)) }.expect("it goes");
    }

    /// The files in which Windows keeps programs' lists, that hold `text`.
    fn lists_with(text: &str) -> usize {
        let roaming = std::env::var_os("APPDATA").expect("a user's folder");
        let lists =
            std::path::Path::new(&roaming).join("Microsoft\\Windows\\Recent\\CustomDestinations");
        let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        std::fs::read_dir(lists)
            .into_iter()
            .flatten()
            .filter_map(|file| std::fs::read(file.ok()?.path()).ok())
            .filter(|bytes| bytes.windows(wide.len()).any(|part| part == wide))
            .count()
    }

    /// D1341: Windows takes the tasks, keeps them in a file, has one list for
    /// a program however often it is written, and lets go of it.
    #[test]
    fn the_icon_s_menu_is_kept_and_taken_away() {
        let app_id = format!("Kyubi.Test.{}", std::process::id());
        let argument: &'static str = Box::leak(format!("--test-{app_id}").into_boxed_str());
        let task = Task {
            title: "Choose a profile",
            argument,
        };
        let program = std::env::current_exe().expect("this test's file");
        for _ in 0..2 {
            set_tasks(&app_id, &program, &[task]).expect("the shell takes it");
            assert_eq!(lists_with(argument), 1);
        }
        delete_tasks(&app_id);
        assert_eq!(lists_with(argument), 0);
        for argument in ["", "choose", "--two words", "--a\"b"] {
            let task = Task { argument, ..task };
            let refused = set_tasks(&app_id, &program, &[task]).expect_err("no plain flag");
            assert_eq!(refused.kind(), std::io::ErrorKind::InvalidInput);
        }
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
