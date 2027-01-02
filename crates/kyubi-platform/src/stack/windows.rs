// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! On Windows the asking thread stops the other, copies its stack and lets it
//! go on, and then walks the copy.
//!
//! The copy is what makes this safe: the stopped thread may hold any lock, the
//! heap's or the loader's among them, and walking a stack takes some of these.
//! So between [`SuspendThread`] and [`ResumeThread`] nothing is allocated,
//! logged or looked up. The way is that of Chromium's sampling profiler
//! (`base/profiler/stack_copier.cc`, read for the method; no code is taken from
//! it): addresses in the registers and the copy that point into the stack are
//! made to point into the copy.

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::sync::OnceLock;

use windows::Win32::Foundation::{
    CloseHandle, DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, HMODULE,
};
use windows::Win32::System::Diagnostics::Debug::{
    SYMOPT_DEFERRED_LOADS, SymGetOptions, SymInitializeW, SymLoadModuleExW, SymSetOptions,
    SymSetSearchPathW,
};
use windows::Win32::System::LibraryLoader::{
    GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS, GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
    GetModuleFileNameW, GetModuleHandleExW, GetModuleHandleW,
};
use windows::Win32::System::ProcessStatus::{GetModuleInformation, MODULEINFO};
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentThread, GetCurrentThreadId, GetCurrentThreadStackLimits,
};
use windows::core::PCWSTR;

use super::{Place, file_name};
use crate::windows::win_err;

/// The longest path of a program file that is read, in UTF-16 units.
const PATH_MOST: usize = 1024;

/// A thread of this process: a handle of its own, and where its stack is.
#[derive(Debug)]
pub(super) struct Thread {
    handle: HANDLE,
    id: u32,
    #[cfg(target_arch = "x86_64")]
    stack: std::ops::Range<usize>,
}

// SAFETY: a thread's handle may be used from any thread, and the rest is
// numbers.
#[expect(unsafe_code, reason = "a handle that any thread may use (D35, D1160)")]
unsafe impl Send for Thread {}
// SAFETY: as above; no call here changes the handle.
#[expect(unsafe_code, reason = "a handle that any thread may use (D35, D1160)")]
unsafe impl Sync for Thread {}

impl Drop for Thread {
    #[expect(unsafe_code, reason = "Win32 handle (D35, D1160)")]
    fn drop(&mut self) {
        // SAFETY: the handle is this value's own, and not used again.
        let _closed = unsafe { CloseHandle(self.handle) };
    }
}

impl Thread {
    /// The calling thread.
    #[expect(unsafe_code, reason = "Win32 thread handle (D35, D1160)")]
    pub(super) fn this() -> io::Result<Self> {
        // SAFETY: takes nothing, and hands out a constant.
        let process = unsafe { GetCurrentProcess() };
        // SAFETY: takes nothing, and hands out a constant.
        let thread = unsafe { GetCurrentThread() };
        // SAFETY: takes nothing and cannot fail.
        let id = unsafe { GetCurrentThreadId() };
        let mut handle = HANDLE::default();
        // SAFETY: both handles are this process's own, and `handle` is
        // writable. The copy names this thread from every other, with the
        // rights of the original, which are all.
        unsafe {
            DuplicateHandle(
                process,
                thread,
                process,
                &raw mut handle,
                0,
                false,
                DUPLICATE_SAME_ACCESS,
            )
        }
        .map_err(|e| win_err(&e))?;
        let (mut low, mut high) = (0, 0);
        // SAFETY: both are writable.
        unsafe { GetCurrentThreadStackLimits(&raw mut low, &raw mut high) };
        Ok(Self {
            handle,
            id,
            #[cfg(target_arch = "x86_64")]
            stack: low..high,
        })
    }

    /// [`super::Watched::calls`].
    #[expect(unsafe_code, reason = "Win32 thread query (D35, D1160)")]
    pub(super) fn calls(&self) -> io::Result<Vec<usize>> {
        // SAFETY: takes nothing and cannot fail.
        if unsafe { GetCurrentThreadId() } == self.id {
            // It would stop itself for good.
            return Err(io::ErrorKind::InvalidInput.into());
        }
        #[cfg(target_arch = "x86_64")]
        {
            walk::calls(self.handle, &self.stack)
        }
        #[cfg(not(target_arch = "x86_64"))]
        {
            Err(io::ErrorKind::Unsupported.into())
        }
    }
}

/// The copy of a stack and the walk over it.
#[cfg(target_arch = "x86_64")]
mod walk {
    use std::io;
    use std::ops::Range;

    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::System::Diagnostics::Debug::{
        CONTEXT, CONTEXT_FULL_AMD64, GetThreadContext, RtlLookupFunctionEntry, RtlVirtualUnwind,
        UNW_FLAG_NHANDLER,
    };
    use windows::Win32::System::Threading::{ResumeThread, SuspendThread};
    use zeroize::Zeroize as _;

    use crate::stack::MOST_CALLS;
    use crate::windows::win_err;

    /// How much of a stack is copied at most. A window's thread has one
    /// megabyte unless the program's file asks for more.
    const MOST_STACK: usize = 16 << 20;

    /// The size of an address on the stack.
    const WORD: usize = size_of::<u64>();

    /// The registers of a thread, at the alignment the system asks for, which
    /// the declaration in `windows` lacks.
    #[repr(C, align(16))]
    struct Registers(CONTEXT);

    /// They may hold a part of a text or a key, as the stack may.
    impl Drop for Registers {
        #[expect(unsafe_code, reason = "a write that is not left out (D35, D1160)")]
        fn drop(&mut self) {
            // SAFETY: this value's own, aligned and writable.
            unsafe { std::ptr::write_volatile(&raw mut self.0, CONTEXT::default()) };
            std::sync::atomic::compiler_fence(std::sync::atomic::Ordering::SeqCst);
        }
    }

    /// Two words of a stack, which begins at a multiple of sixteen: some
    /// registers are saved there with instructions that ask for it.
    #[repr(C, align(16))]
    #[derive(Clone, Copy, Default)]
    struct Pair([u64; 2]);

    /// The copy of a stack, wiped when it is dropped.
    struct Copied {
        pairs: Vec<Pair>,
        /// Where the original begins and ends.
        from: Range<usize>,
    }

    impl Drop for Copied {
        fn drop(&mut self) {
            for pair in &mut self.pairs {
                pair.0.zeroize();
            }
        }
    }

    impl Copied {
        /// Where the copy is.
        fn here(&self) -> Range<usize> {
            let start = self.pairs.as_ptr().expose_provenance();
            start..start + self.from.len()
        }

        /// The address in the copy for one in the original's stack, and any
        /// other as it is.
        fn moved(&self, address: u64) -> u64 {
            match usize::try_from(address) {
                Ok(there) if self.from.contains(&there) => {
                    (there - self.from.start + self.here().start) as u64
                }
                _ => address,
            }
        }
    }

    /// Stops the thread `handle` and copies its registers and what it uses of
    /// its stack, which lies in `stack`.
    #[expect(unsafe_code, reason = "Win32 calls on a stopped thread (D35, D1160)")]
    fn copy(handle: HANDLE, stack: &Range<usize>) -> io::Result<(Box<Registers>, Copied)> {
        // In one place from here on, so that wiping it leaves no other copy.
        let mut registers = Box::new(Registers(CONTEXT {
            ContextFlags: CONTEXT_FULL_AMD64,
            ..CONTEXT::default()
        }));
        // All that is needed is there before the thread stops. Pages that are
        // not written to cost nothing.
        let most = stack.len().min(MOST_STACK).div_ceil(size_of::<Pair>());
        let mut pairs: Vec<Pair> = Vec::with_capacity(most);

        // SAFETY: the handle has every right to its thread, which is not this
        // one.
        let stopped = unsafe { SuspendThread(handle) };
        if stopped == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        // From here to `ResumeThread` nothing may take a lock: no allocation,
        // no log, no panic.
        //
        // SAFETY: the thread is stopped, and `registers` is writable, aligned
        // and says which registers are asked for.
        let read = unsafe { GetThreadContext(handle, &raw mut registers.0) };
        let mut start = 0;
        let mut count = 0;
        if read.is_ok() {
            #[expect(
                clippy::cast_possible_truncation,
                reason = "an address has the size of a pointer"
            )]
            let used_from = registers.0.Rsp as usize;
            // Down to a multiple of sixteen, which is in the same page.
            start = used_from & !(size_of::<Pair>() - 1);
            if stack.contains(&start) && stack.end - start <= most * size_of::<Pair>() {
                count = (stack.end - start) / size_of::<Pair>();
                // SAFETY: from the stack's pointer to its end every page is
                // there, and the thread that writes to it is stopped; `pairs`
                // has room for `most`, which `count` does not pass.
                unsafe {
                    std::ptr::copy_nonoverlapping(
                        std::ptr::with_exposed_provenance::<Pair>(start),
                        pairs.as_mut_ptr(),
                        count,
                    );
                }
            }
        }
        // SAFETY: undoes the one `SuspendThread` above.
        let resumed = unsafe { ResumeThread(handle) };

        // SAFETY: the first `count` were written above, or `count` is 0.
        unsafe { pairs.set_len(count) };
        let copied = Copied {
            pairs,
            from: start..start + count * size_of::<Pair>(),
        };
        read.map_err(|e| win_err(&e))?;
        if resumed == u32::MAX {
            return Err(io::Error::last_os_error());
        }
        if count == 0 {
            // It runs on another stack than its own, as a fiber does.
            return Err(io::ErrorKind::Unsupported.into());
        }
        Ok((registers, copied))
    }

    /// Makes what points into the original's stack point into the copy.
    fn move_over(registers: &mut Registers, copied: &mut Copied) {
        for at in 0..copied.pairs.len() {
            let Some(Pair([first, second])) = copied.pairs.get(at).copied() else {
                break;
            };
            let moved = Pair([copied.moved(first), copied.moved(second)]);
            if let Some(pair) = copied.pairs.get_mut(at) {
                *pair = moved;
            }
        }
        let registers = &mut registers.0;
        for register in [
            &mut registers.Rsp,
            &mut registers.Rbp,
            &mut registers.Rbx,
            &mut registers.Rsi,
            &mut registers.Rdi,
            &mut registers.R12,
            &mut registers.R13,
            &mut registers.R14,
            &mut registers.R15,
        ] {
            *register = copied.moved(*register);
        }
    }

    /// The word at `address` of the copy.
    fn word(copied: &Copied, address: u64) -> Option<u64> {
        let offset = usize::try_from(address)
            .ok()?
            .checked_sub(copied.here().start)?;
        let pair = copied.pairs.get(offset / size_of::<Pair>())?;
        pair.0.get(offset % size_of::<Pair>() / WORD).copied()
    }

    /// The calls of the thread `handle`, whose stack lies in `stack`.
    #[expect(unsafe_code, reason = "Win32 unwinder (D35, D1160)")]
    pub(super) fn calls(handle: HANDLE, stack: &Range<usize>) -> io::Result<Vec<usize>> {
        let (mut registers, mut copied) = copy(handle, stack)?;
        move_over(&mut registers, &mut copied);
        let here = copied.here();
        let mut calls = Vec::new();
        while calls.len() < MOST_CALLS {
            let at = registers.0.Rip;
            let top = registers.0.Rsp;
            let in_copy = usize::try_from(top).is_ok_and(|top| here.contains(&top));
            if at == 0 || !in_copy {
                break;
            }
            calls.push(usize::try_from(at).unwrap_or(0));
            let mut base = 0;
            // SAFETY: looks the address up in the tables of the loaded files,
            // and `base` is writable.
            let entry = unsafe { RtlLookupFunctionEntry(at, &raw mut base, None) };
            if entry.is_null() {
                // A function without an entry uses no stack, so what it returns
                // to is on top; only the innermost can be one.
                let Some(back) = word(&copied, top).filter(|_| calls.len() == 1) else {
                    break;
                };
                registers.0.Rip = back;
                registers.0.Rsp = top + WORD as u64;
                continue;
            }
            let mut handler_data = std::ptr::null_mut();
            let mut frame = 0;
            // SAFETY: the entry belongs to `at` in the file at `base`, which
            // stays loaded: kyubi unloads none. The registers are aligned, and
            // what they say of the stack is in the copy.
            unsafe {
                RtlVirtualUnwind(
                    UNW_FLAG_NHANDLER,
                    base,
                    at,
                    entry,
                    &raw mut registers.0,
                    &raw mut handler_data,
                    &raw mut frame,
                    None,
                )
            };
            if registers.0.Rsp <= top {
                // A stack only shrinks on the way out.
                break;
            }
        }
        Ok(calls)
    }
}

/// Has the system's reader of symbols, which `backtrace` asks, know the
/// program's own file and no other, and look for its symbols beside it and
/// nowhere else. Says whether it does.
///
/// Left to itself it would look along `_NT_SYMBOL_PATH`, which may name a
/// server, and wherever a library's file says that its symbols were built: a
/// report would ask the network for names (D16, D20).
pub(super) fn names_are_ready() -> bool {
    static READY: OnceLock<bool> = OnceLock::new();
    *READY.get_or_init(|| own_symbols().is_some())
}

#[expect(unsafe_code, reason = "Win32 symbol reader (D35, D1160)")]
fn own_symbols() -> Option<()> {
    const SEPARATOR: u16 = b'\\' as u16;
    // SAFETY: takes nothing, and hands out a constant.
    let process = unsafe { GetCurrentProcess() };
    // SAFETY: without a name it is the program's own file, loaded for good.
    let program = unsafe { GetModuleHandleW(None) }.ok()?;
    let mut path = [0; PATH_MOST];
    // SAFETY: the module is loaded, and the call writes at most the buffer.
    let length = unsafe { GetModuleFileNameW(Some(program), &mut path) };
    let length = usize::try_from(length).ok().filter(|n| *n < PATH_MOST)?;
    let end = path.get(..length)?.iter().rposition(|c| *c == SEPARATOR)?;
    let mut beside = path.get(..end)?.to_vec();
    beside.push(0);
    let folder = PCWSTR(beside.as_ptr());
    let mut about = MODULEINFO::default();
    // SAFETY: both handles are of this process, and `about` is writable and has
    // the size that is given.
    unsafe {
        GetModuleInformation(
            process,
            program,
            &raw mut about,
            u32::try_from(size_of::<MODULEINFO>()).ok()?,
        )
    }
    .ok()?;
    // SAFETY: takes nothing and cannot fail.
    let options = unsafe { SymGetOptions() };
    // As `backtrace` sets them.
    //
    // SAFETY: takes a number. What these calls share with others is guarded by
    // `READY`: nothing in kyubi asks for names but through `super::names`.
    unsafe { SymSetOptions(options | SYMOPT_DEFERRED_LOADS) };
    // SAFETY: the folder ends with a zero and outlives the call. `backtrace`
    // finds this done and adds only the loaded files' folders to the path.
    let begun = unsafe { SymInitializeW(process, folder, false) };
    if begun.is_err() {
        // Something else began it, with the files it found. Only the standard
        // library does, where `RUST_BACKTRACE` asks it to print a stack.
        //
        // SAFETY: as above.
        unsafe { SymSetSearchPathW(process, folder) }.ok()?;
        return Some(());
    }
    // SAFETY: the path ends with a zero, since `length` is less than the
    // buffer's, and outlives the call; the rest is numbers.
    let loaded = unsafe {
        SymLoadModuleExW(
            process,
            None,
            PCWSTR(path.as_ptr()),
            PCWSTR::null(),
            about.lpBaseOfDll.addr() as u64,
            about.SizeOfImage,
            None,
            None,
        )
    };
    (loaded != 0).then_some(())
}

/// [`super::place`].
#[expect(unsafe_code, reason = "Win32 query of the loaded files (D35, D1160)")]
pub(super) fn place(address: usize) -> Option<Place> {
    let mut module = HMODULE::default();
    // SAFETY: with FROM_ADDRESS the name is an address, which is only looked
    // up; `module` is writable. The count of its users stays as it is: kyubi
    // unloads no library.
    unsafe {
        GetModuleHandleExW(
            GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
            PCWSTR(std::ptr::without_provenance(address)),
            &raw mut module,
        )
    }
    .ok()?;
    let mut path = [0; PATH_MOST];
    // SAFETY: the module is loaded, and the call writes at most the buffer.
    let length = unsafe { GetModuleFileNameW(Some(module), &mut path) };
    let path = path.get(..usize::try_from(length).ok()?)?;
    let base = module.0.cast::<c_void>().addr();
    Some(Place {
        module: file_name(Path::new(&String::from_utf16_lossy(path)))?,
        offset: address.checked_sub(base)?,
    })
}
