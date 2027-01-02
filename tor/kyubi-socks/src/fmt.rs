// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later
//! `Debug` and `Display` for the crate's types, outside `verus!` (D30).
//!
//! Impls only: each names a variant or writes a length, and decides nothing.
//! A username, a password, a slot's ID and a destination's host and port never
//! reach the output. The first two are the helper's secrets, an ID ties log
//! lines to one account's connections, and a destination names the server an
//! account talks to, so their impls write a kind or a length instead, or that
//! something was left out.
use crate::creds::{Credential, CredentialMap, MapError, Slot, SlotKind};
use crate::handshake::{Authorized, ConnectOutcome, Handshake, Phase, Step};
use crate::host::Host;
use core::fmt;

/// Writes a variant's name, for the plain enums.
macro_rules! debug_variants {
    ($ty:ty { $($variant:ident),+ $(,)? }) => {
        impl fmt::Debug for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(match self {
                    $(<$ty>::$variant => stringify!($variant),)+
                })
            }
        }
    };
}

debug_variants!(SlotKind {
    Account,
    Throwaway,
    PerDestination
});
debug_variants!(MapError {
    UsernameLength,
    PasswordLength,
    DuplicateUsername,
    DuplicateSlot,
});
debug_variants!(ConnectOutcome {
    Connected,
    HostUnreachable,
    Failed
});

impl fmt::Display for MapError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::UsernameLength => "a username is empty or longer than 255 bytes",
            Self::PasswordLength => "a password is empty or longer than 255 bytes",
            Self::DuplicateUsername => "two credentials have the same username",
            Self::DuplicateSlot => "two credentials name the same slot",
        })
    }
}

impl core::error::Error for MapError {}

// The kind and never the ID: the helper's messages name no slot.
impl fmt::Debug for Slot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Slot")
            .field("kind", &self.kind)
            .finish_non_exhaustive()
    }
}

// The lengths and never the bytes: these are the helper's secrets.
impl fmt::Debug for Credential {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Credential")
            .field("username_len", &self.username.len())
            .field("password_len", &self.password.len())
            .field("slot", &self.slot)
            .finish()
    }
}

impl fmt::Debug for CredentialMap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CredentialMap").finish_non_exhaustive()
    }
}

// The kind of address and, for a name, its length: a destination names the
// server an account talks to, whether it is a domain or an address.
impl fmt::Debug for Host {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::V4(_) => f.write_str("V4"),
            Self::Domain(name) => f.debug_struct("Domain").field("len", &name.len()).finish(),
            Self::V6(_) => f.write_str("V6"),
        }
    }
}

impl fmt::Debug for Phase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Greeting => f.write_str("Greeting"),
            Self::Methods(len) => f.debug_tuple("Methods").field(len).finish(),
            Self::AuthHeader => f.write_str("AuthHeader"),
            Self::Username(len) => f.debug_tuple("Username").field(len).finish(),
            Self::PasswordLength => f.write_str("PasswordLength"),
            Self::Password(len) => f.debug_tuple("Password").field(len).finish(),
            Self::Request => f.write_str("Request"),
            Self::AddrV4 => f.write_str("AddrV4"),
            Self::AddrV6 => f.write_str("AddrV6"),
            Self::DomainLength => f.write_str("DomainLength"),
            Self::Domain(len) => f.debug_tuple("Domain").field(len).finish(),
            Self::Port => f.write_str("Port"),
            Self::Done => f.write_str("Done"),
        }
    }
}

impl fmt::Debug for Authorized {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Authorized")
            .field("slot", &self.slot())
            .field("host", self.host())
            .finish_non_exhaustive()
    }
}

// A reply's bytes are protocol constants; their count is enough.
impl fmt::Debug for Step {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Need(count) => f.debug_tuple("Need").field(count).finish(),
            Self::Reply(bytes) => f.debug_struct("Reply").field("len", &bytes.len()).finish(),
            Self::Connect(authorized) => f.debug_tuple("Connect").field(authorized).finish(),
            Self::Close(bytes) => f.debug_struct("Close").field("len", &bytes.len()).finish(),
        }
    }
}

impl fmt::Debug for Handshake {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Handshake")
            .field("phase", &self.phase())
            .finish_non_exhaustive()
    }
}

/// Names a type of the specification and writes none of its ghost fields.
macro_rules! debug_model {
    ($($ty:ty => $name:literal),+ $(,)?) => {
        $(
            impl fmt::Debug for $ty {
                fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                    f.debug_struct($name).finish_non_exhaustive()
                }
            }
        )+
    };
}

debug_model!(
    crate::host::HostModel => "HostModel",
    crate::creds::EntryModel => "EntryModel",
    crate::handshake::Model => "Model",
    crate::handshake::Grant => "Grant",
    crate::handshake::StepModel => "StepModel",
    crate::handshake::Outcome => "Outcome",
    crate::handshake::Fed => "Fed",
    crate::handshake::Issue => "Issue",
    crate::handshake::Trace => "Trace",
);
