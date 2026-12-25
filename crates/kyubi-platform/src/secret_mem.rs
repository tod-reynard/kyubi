// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys in memory the system does not write to its page file (D639;
//! [privacy-and-security.md](../../../docs/privacy-and-security.md#keys-in-memory)).
//!
//! A [`SecretKey`] lives in a page that the operating system was asked to
//! keep in memory, to leave out of a crash's dump, and, on Linux, to give to
//! no child process. The keys share pages, since a process may lock little
//! memory: on Windows its working set bounds it, and on older Linux systems
//! 64 KiB. Where the system refuses, a key lies in ordinary memory of the same
//! kind and works all the same, and [`all_locked`] says so.
//!
//! This holds the copy kyubi keeps. A cipher at work, SQLite and matrix-sdk
//! have their own, and a laptop that hibernates writes all of its memory.

use std::fmt;
use std::ops::Deref;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, PoisonError};

use zeroize::Zeroize as _;

/// The bytes of one key.
type Bytes = [u8; 32];

/// How many keys are given room at once: 16 KiB, one page on Apple's
/// processors and four elsewhere. An account takes about six, so no more is
/// needed until there are some eighty accounts.
const KEYS: usize = 512;

/// The room for that many keys.
type Page = [Bytes; KEYS];

/// The places for keys that hold none, all zero. Places are never given back
/// to the system: a process has as many as it once had keys.
static FREE: Mutex<Vec<Place>> = Mutex::new(Vec::new());

/// Whether the system refused to lock a page.
static REFUSED: AtomicBool = AtomicBool::new(false);

/// A place for a key, in a page that is there until the process ends.
struct Place(NonNull<Bytes>);

// SAFETY: a `Place` is the only one of its bytes, which no thread owns: the
// memory comes from the system or is leaked, and lasts as long as the process.
#[expect(unsafe_code, reason = "a pointer to memory of its own")]
unsafe impl Send for Place {}

// SAFETY: through a shared `Place` its bytes are only read.
#[expect(unsafe_code, reason = "a pointer to memory of its own")]
unsafe impl Sync for Place {}

impl Place {
    /// A place that holds no key.
    fn free() -> Self {
        let mut free = FREE.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(place) = free.pop() {
                return place;
            }
            free.extend(new_page().iter_mut().map(|place| Self(place.into())));
        }
    }

    #[expect(unsafe_code, reason = "a pointer to memory of its own")]
    fn bytes(&self) -> &Bytes {
        // SAFETY: the pointer comes from a `&'static mut` to initialised
        // bytes that was given up for it, and this is its only `Place`. The
        // borrow of `self` keeps `bytes_mut` away.
        unsafe { self.0.as_ref() }
    }

    #[expect(unsafe_code, reason = "a pointer to memory of its own")]
    fn bytes_mut(&mut self) -> &mut Bytes {
        // SAFETY: as in `bytes`, and `self` is borrowed alone.
        unsafe { self.0.as_mut() }
    }
}

/// A new page of zeros, locked if the system allows it.
fn new_page() -> &'static mut Page {
    let (page, locked) =
        locked_page().unwrap_or_else(|| (Box::leak(Box::new([[0; 32]; KEYS])), false));
    if !locked {
        REFUSED.store(true, Ordering::Relaxed);
    }
    page
}

/// A page from the system, and whether it is locked; `None` when the system
/// gives none.
#[cfg(unix)]
fn locked_page() -> Option<(&'static mut Page, bool)> {
    let (page, locked) = crate::unix::locked_pages(size_of::<Page>()).ok()?;
    Some((as_page(page), locked))
}

/// As on Unix.
#[cfg(windows)]
fn locked_page() -> Option<(&'static mut Page, bool)> {
    let (page, locked) = crate::windows::locked_pages(size_of::<Page>()).ok()?;
    Some((as_page(page), locked))
}

/// New memory of the system as a page.
#[expect(unsafe_code, reason = "memory straight from the system")]
fn as_page(memory: NonNull<u8>) -> &'static mut Page {
    // SAFETY: the caller got `size_of::<Page>()` readable and writable bytes
    // of zeros at a page boundary, which nobody else has and which are never
    // given back. A `Page` is bytes, for which every value is valid and every
    // address aligned.
    unsafe { memory.cast::<Page>().as_mut() }
}

/// Whether every key so far lies in memory the system does not page out. It
/// can turn to no later, when a further page is needed.
#[must_use]
pub fn all_locked() -> bool {
    !REFUSED.load(Ordering::Relaxed)
}

/// A 32-byte key, zeroed when it is dropped.
///
/// Its comparison takes a time that depends on the bytes, so it is for two
/// keys of our own, never for one that somebody else offers.
pub struct SecretKey(Place);

impl SecretKey {
    /// A key that `fill` writes in place, starting from zeros.
    ///
    /// # Errors
    ///
    /// What `fill` returns.
    pub fn filled<E>(fill: impl FnOnce(&mut [u8; 32]) -> Result<(), E>) -> Result<Self, E> {
        // Made before `fill` runs, so that it is wiped if that fails.
        let mut key = Self(Place::free());
        fill(key.0.bytes_mut())?;
        Ok(key)
    }

    /// A copy of `bytes`, which the caller zeroes.
    #[must_use]
    pub fn copied(bytes: &[u8; 32]) -> Self {
        let mut key = Self(Place::free());
        key.0.bytes_mut().copy_from_slice(bytes);
        key
    }
}

impl Deref for SecretKey {
    type Target = [u8; 32];

    fn deref(&self) -> &[u8; 32] {
        self.0.bytes()
    }
}

impl Clone for SecretKey {
    fn clone(&self) -> Self {
        Self::copied(self)
    }
}

impl PartialEq for SecretKey {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl Eq for SecretKey {}

impl Drop for SecretKey {
    fn drop(&mut self) {
        self.0.bytes_mut().zeroize();
        let place = Place(self.0.0);
        FREE.lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(place);
    }
}

impl fmt::Debug for SecretKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretKey(..)")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key whose making fails leaves nothing in its place, which is free again.
    #[test]
    fn a_key_that_was_not_finished_is_wiped() {
        let mut at = None;
        let failed = SecretKey::filled(|bytes| {
            bytes.fill(7);
            at = Some(NonNull::from(bytes));
            Err("no")
        });
        assert_eq!(failed.err(), Some("no"));
        let free = FREE.lock().unwrap_or_else(PoisonError::into_inner);
        let place = free.iter().find(|place| Some(place.0) == at);
        assert_eq!(place.map(Place::bytes), Some(&[0; 32]));
    }
}
