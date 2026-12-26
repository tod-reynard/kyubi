// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! A received file that plays while it still arrives: which bytes of an answer
//! are new, what the process that plays it may have, and when the file counts
//! as whole and as the one that was sent.
//!
//! Part of component 168 of
//! [verification.md](../../../../docs/verification.md), "The playing process",
//! properties PL-10 to PL-14, for rule 4 of
//! [privacy-and-security.md, Received media](../../../../docs/privacy-and-security.md#received-media).
//! The shell fetches the file from its first byte on, keeps what arrives in
//! memory as it came, and asks:
//!
//! - [`Arriving::new`] before it fetches anything.
//! - [`Arriving::came`] with the length of each piece, for the part of it to
//!   put behind what is there.
//! - [`Arriving::broke`] when the connection broke off and the file is asked
//!   for again, which starts from its first byte, and [`Arriving::lost`] when
//!   nobody asks again.
//! - [`Arriving::ended`] when the answer ended where the server says it ends,
//!   with whether all that is there has the hash the event gives.
//! - [`Arriving::share`] for each request of the process.
//! - [`Arriving::facts`] for what
//!   [`file_permit`](crate::received::file_permit) asks of the file.
use vstd::prelude::*;

#[cfg(verus_only)]
use super::spec_share;
use super::{Share, share};
use crate::decoding::MOST_FILE_BYTES;
use crate::key_pool::AcctId;
use crate::received::{HashCheck, ReceivedFacts};

verus! {

/// What has become of a file that is being fetched.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Loading {
    /// More of it is expected.
    Coming,
    /// All of it is here, and it is the one that was sent, as far as that can
    /// be known: a file that came without encryption has no hash.
    Whole,
    /// The rest will not come. What is here still plays.
    Lost,
    /// It is larger than anything a confined process gets.
    TooLarge,
    /// It does not have the hash that its event gives.
    Altered,
}

/// What to do with a piece of an answer.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Taken {
    /// So many bytes at its start are here already, or are not wanted.
    pub skip: usize,
    /// So many after them go behind what is here.
    pub take: usize,
}

/// A file that is being fetched. It can't be copied, since a copy would go on
/// giving bytes after the file was found altered; what fetches it and what
/// plays it share this one.
///
/// ```compile_fail,E0599
/// use kyubi_core::playing::arriving::Arriving;
/// fn copy(file: &Arriving) -> Arriving {
///     Arriving::clone(file)
/// }
/// ```
pub struct Arriving {
    encrypted: bool,
    /// How many bytes are here, from the first on.
    here: u64,
    /// How many of them the answer that arrives now has given.
    passed: u64,
    loading: Loading,
}

/// What the shell tells of a file, for what is said of a whole fetch.
pub ghost enum News {
    /// [`Arriving::came`].
    Came(usize),
    /// [`Arriving::broke`].
    Broke,
    /// [`Arriving::lost`].
    Lost,
    /// [`Arriving::ended`].
    Ended(bool),
}

impl Arriving {
    /// Whether its event gives a hash for it.
    pub closed spec fn encrypted(self) -> bool {
        self.encrypted
    }

    /// How many of its bytes are here, from the first on.
    pub closed spec fn here(self) -> nat {
        self.here as nat
    }

    /// How many of these the answer that arrives now has given.
    pub closed spec fn passed(self) -> nat {
        self.passed as nat
    }

    /// What has become of it.
    pub closed spec fn loading(self) -> Loading {
        self.loading
    }

    /// An answer never gave more than is here, and never more is here than a
    /// process gets.
    #[verifier::type_invariant]
    pub closed spec fn fits(self) -> bool {
        self.passed <= self.here <= MOST_FILE_BYTES
    }

    /// PL-10 to PL-13. What the news does to a file.
    pub closed spec fn spec_after(self, news: News) -> Arriving {
        if self.loading != Loading::Coming {
            self
        } else {
            match news {
                News::Came(len) => {
                    let passed = self.passed + len;
                    if passed <= self.here {
                        Arriving { passed: passed as u64, ..self }
                    } else if passed <= MOST_FILE_BYTES {
                        Arriving { passed: passed as u64, here: passed as u64, ..self }
                    } else {
                        Arriving { loading: Loading::TooLarge, ..self }
                    }
                },
                News::Broke => Arriving { passed: 0, ..self },
                News::Lost => Arriving { loading: Loading::Lost, ..self },
                News::Ended(same) => Arriving {
                    loading: if self.passed < self.here {
                        Loading::Lost
                    } else if self.encrypted && !same {
                        Loading::Altered
                    } else {
                        Loading::Whole
                    },
                    ..self
                },
            }
        }
    }

    /// A file after all the news of it.
    pub open spec fn spec_run(self, news: Seq<News>) -> Arriving
        decreases news.len(),
    {
        if news.len() == 0 {
            self
        } else {
            self.spec_run(news.drop_last()).spec_after(news.last())
        }
    }

    /// A file of which nothing is here yet. `declared` is the size its event
    /// gives, which may be wrong.
    ///
    /// - PL-13: one that is said to be too large is not fetched at all.
    /// - PL-14: no precondition, never panics.
    pub fn new(encrypted: bool, declared: Option<u64>) -> (r: Arriving)
        ensures
            r.encrypted() == encrypted,
            r.here() == 0,
            r.passed() == 0,
            r.loading() == (if declared is Some && declared->0 > 536_870_912 {
                Loading::TooLarge
            } else {
                Loading::Coming
            }),
    {
        let loading = match declared {
            Some(size) if size > MOST_FILE_BYTES => Loading::TooLarge,
            _ => Loading::Coming,
        };
        Arriving { encrypted, here: 0, passed: 0, loading }
    }

    /// A piece of `len` bytes arrived: says which of them to put behind what
    /// is here.
    ///
    /// - PL-10: exactly those that no answer gave before, so that the bytes
    ///   here are the first of the file, each once, whatever broke off.
    /// - PL-13: no more than a process may get; the piece that would make it
    ///   more is left out and ends the fetch.
    /// - PL-14: no precondition, never panics, never overflows.
    pub fn came(&mut self, len: usize) -> (r: Taken)
        ensures
            *final(self) == old(self).spec_after(News::Came(len)),
            r.skip + r.take == len,
            final(self).here() == old(self).here() + r.take,
            old(self).loading() != Loading::Coming ==> r.take == 0,
            // PL-10. Where an answer goes on past what is here, only what is
            // past it is taken.
            r.take > 0 ==> {
                &&& old(self).passed() + r.skip == old(self).here()
                &&& final(self).passed() == final(self).here()
            },
            old(self).loading() == Loading::Coming && r.take == 0 && len > 0 ==> {
                ||| old(self).passed() + len <= old(self).here()
                ||| old(self).passed() + len > 536_870_912 && final(self).loading()
                    == Loading::TooLarge
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        if !matches!(self.loading, Loading::Coming) {
            return Taken { skip: len, take: 0 };
        }
        let again = self.here - self.passed;
        if len as u64 <= again {
            self.passed += len as u64;
            return Taken { skip: len, take: 0 };
        }
        #[expect(clippy::cast_possible_truncation, reason = "it is less than `len`")]
        let skip = again as usize;
        let take = len - skip;
        if take as u64 > MOST_FILE_BYTES - self.here {
            self.loading = Loading::TooLarge;
            return Taken { skip: len, take: 0 };
        }
        let here = self.here + take as u64;
        *self = Arriving { here, passed: here, ..*self };
        Taken { skip, take }
    }

    /// The connection broke off, and the file is asked for again.
    ///
    /// - PL-10: the next piece is the first of the file.
    /// - PL-14: no precondition, never panics.
    pub fn broke(&mut self)
        ensures
            *final(self) == old(self).spec_after(News::Broke),
            final(self).here() == old(self).here(),
            final(self).loading() == old(self).loading(),
            old(self).loading() == Loading::Coming ==> final(self).passed() == 0,
    {
        proof {
            use_type_invariant(&*self);
        }
        if matches!(self.loading, Loading::Coming) {
            self.passed = 0;
        }
    }

    /// The rest will not come: it was not to be had, however often it was
    /// asked for.
    ///
    /// - PL-12: what is here still plays.
    /// - PL-14: no precondition, never panics.
    pub fn lost(&mut self)
        ensures
            *final(self) == old(self).spec_after(News::Lost),
            final(self).here() == old(self).here(),
            final(self).loading() == (if old(self).loading() == Loading::Coming {
                Loading::Lost
            } else {
                old(self).loading()
            }),
    {
        proof {
            use_type_invariant(&*self);
        }
        if matches!(self.loading, Loading::Coming) {
            self.loading = Loading::Lost;
        }
    }

    /// The answer ended where the server says that it ends. `same` says
    /// whether all that is here has the hash that the event gives; of a file
    /// without one it is not looked at.
    ///
    /// - PL-11: the file is whole exactly if this answer gave all that is
    ///   here and nothing speaks against its hash. An answer that ends before
    ///   what another gave is not believed.
    /// - PL-14: no precondition, never panics.
    pub fn ended(&mut self, same: bool)
        ensures
            *final(self) == old(self).spec_after(News::Ended(same)),
            final(self).here() == old(self).here(),
            old(self).loading() != Loading::Coming ==> *final(self) == *old(self),
            old(self).loading() == Loading::Coming ==> {
                &&& final(self).loading() == Loading::Whole <==> old(self).passed() == old(
                    self,
                ).here() && (old(self).encrypted() ==> same)
                &&& final(self).loading() == Loading::Altered <==> old(self).passed() == old(
                    self,
                ).here() && old(self).encrypted() && !same
                &&& final(self).loading() == Loading::Lost <==> old(self).passed() < old(
                    self,
                ).here()
            },
    {
        proof {
            use_type_invariant(&*self);
        }
        if matches!(self.loading, Loading::Coming) {
            self.loading = if self.passed < self.here {
                Loading::Lost
            } else if self.encrypted && !same {
                Loading::Altered
            } else {
                Loading::Whole
            };
        }
    }

    /// PL-12. What the process may have.
    pub closed spec fn spec_share(self, at: u64, most: u32) -> Option<Share> {
        match self.loading {
            Loading::Coming => Some(spec_share(self.here, false, at, most)),
            Loading::Whole => Some(spec_share(self.here, true, at, most)),
            Loading::Lost => Some(spec_share(self.here, true, at, most)),
            Loading::TooLarge | Loading::Altered => None,
        }
    }

    /// Decides what the process gets that asked for bytes from `at` and may
    /// have `most`. `None` is never: nothing of the file is given any more, and
    /// the talk with it ends.
    ///
    /// - PL-6: only bytes that are here, from where it asked.
    /// - PL-12: none at all of a file that was altered or is too large. Before
    ///   the hash was compared it gets what is here. It is told of the end once
    ///   the file is whole, or once no more of it comes, so that it gives what
    ///   it holds back.
    /// - PL-14: no precondition, never panics, never overflows.
    pub fn share(&self, at: u64, most: u32) -> (r: Option<Share>)
        ensures
            r == self.spec_share(at, most),
            self.loading() == Loading::Altered || self.loading() == Loading::TooLarge ==> r is None,
            r is None <==> {
                ||| self.loading() == Loading::Altered
                ||| self.loading() == Loading::TooLarge
            },
            r == Some(Share::NoMore) <==> (self.loading() == Loading::Whole || self.loading()
                == Loading::Lost) && at >= self.here(),
            r matches Some(Share::Bytes { len }) ==> 0 < len <= most && at + len <= self.here(),
            r == Some(Share::Wait) ==> most == 0 || self.loading() == Loading::Coming && at
                >= self.here(),
    {
        match self.loading {
            Loading::Coming => Some(share(self.here, false, at, most)),
            Loading::Whole | Loading::Lost => Some(share(self.here, true, at, most)),
            _ => None,
        }
    }

    /// What has become of the file.
    pub fn state(&self) -> (r: Loading)
        ensures
            r == self.loading(),
    {
        self.loading
    }

    /// What is known of the file when something is to be done with it.
    ///
    /// - PL-11: it counts as whole and as compared only once it is, and as
    ///   altered for ever once it was found so. It is never one that is still
    ///   being sent.
    /// - PL-14: no precondition, never panics.
    pub fn facts(&self, acct: AcctId, file: u64) -> (r: ReceivedFacts)
        ensures
            r.acct == acct,
            r.file == file,
            !r.pending,
            r.encrypted == self.encrypted(),
            r.whole <==> self.loading() == Loading::Whole,
            r.hash == HashCheck::Matched <==> self.loading() == Loading::Whole && self.encrypted(),
            r.hash == HashCheck::Mismatched <==> self.loading() == Loading::Altered,
    {
        ReceivedFacts {
            acct,
            file,
            pending: false,
            encrypted: self.encrypted,
            whole: matches!(self.loading, Loading::Whole),
            hash: match self.loading {
                Loading::Altered => HashCheck::Mismatched,
                Loading::Whole if self.encrypted => HashCheck::Matched,
                _ => HashCheck::NotChecked,
            },
        }
    }
}

/// PL-11. Once a file is whole, lost, too large or altered, no news changes
/// anything about it.
pub proof fn lemma_pl11_what_ended_stays(file: Arriving, news: Seq<News>)
    requires
        file.loading() != Loading::Coming,
    ensures
        file.spec_run(news) == file,
    decreases news.len(),
{
    if news.len() > 0 {
        lemma_pl11_what_ended_stays(file, news.drop_last());
    }
}

/// PL-10. News never takes a byte away that is here.
pub proof fn lemma_pl10_what_is_here_stays(file: Arriving, news: Seq<News>)
    requires
        file.fits(),
    ensures
        file.spec_run(news).fits(),
        file.here() <= file.spec_run(news).here(),
    decreases news.len(),
{
    if news.len() > 0 {
        lemma_pl10_what_is_here_stays(file, news.drop_last());
    }
}

/// PL-10 to PL-13 in values. A file of 100 bytes with a hash: 40 arrive, the
/// connection breaks, and the second answer brings 30 and 70. It is whole if
/// the hash is right, altered if not, and lost if the second answer ends after
/// 30. A file of 512 MiB is whole, and one byte more is too large.
pub proof fn lemma_pl10_a_fetch_in_values(file: Arriving, large: Arriving)
    requires
        file.encrypted() && file.here() == 0 && file.passed() == 0 && file.loading()
            == Loading::Coming,
        large.here() == 536_870_912 && large.passed() == 536_870_912 && large.loading()
            == Loading::Coming && !large.encrypted(),
    ensures
        ({
            let broken = file.spec_after(News::Came(40)).spec_after(News::Broke);
            let short = broken.spec_after(News::Came(30));
            let all = short.spec_after(News::Came(70));
            &&& broken.here() == 40 && broken.passed() == 0
            &&& short.here() == 40 && short.passed() == 30
            &&& all.here() == 100 && all.passed() == 100
            &&& short.spec_after(News::Ended(true)).loading() == Loading::Lost
            &&& all.spec_after(News::Ended(true)).loading() == Loading::Whole
            &&& all.spec_after(News::Ended(false)).loading() == Loading::Altered
            &&& all.spec_share(90, 16) == Some(Share::Bytes { len: 10 })
            &&& all.spec_share(100, 16) == Some(Share::Wait)
            &&& all.spec_after(News::Ended(true)).spec_share(100, 16) == Some(Share::NoMore)
            &&& all.spec_after(News::Ended(false)).spec_share(0, 16) is None
            &&& all.spec_after(News::Lost).spec_share(0, 16) == Some(Share::Bytes { len: 16 })
            &&& all.spec_after(News::Lost).spec_share(100, 16) == Some(Share::NoMore)
        }),
        large.spec_after(News::Ended(false)).loading() == Loading::Whole,
        large.spec_after(News::Came(1)).loading() == Loading::TooLarge,
        large.spec_after(News::Came(1)).here() == 536_870_912,
{
}

} // verus!
