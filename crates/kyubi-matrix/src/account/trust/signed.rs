// SPDX-FileCopyrightText: 2027 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Keys and signatures as Kyubi reads them itself (D1414): what a signed
//! object says is read from the very bytes whose signature was checked, and
//! that check and every public key here are `aws-lc-rs`'s, where matrix-sdk
//! has `ed25519-dalek`'s.

use aws_lc_rs::agreement::{PrivateKey, X25519};
use aws_lc_rs::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};
use kyubi_core::own_master::{Key, NamedKey, only_key};
use kyubi_core::trust_chain::{Checked, Says};
use matrix_sdk::ruma::CanonicalJsonValue;
use matrix_sdk::ruma::serde::Base64;
use matrix_sdk::ruma::serde::base64::Standard;
use serde::Serialize;
use serde_json::{Map, Value};
use zeroize::Zeroizing;

/// A key of these bytes.
pub(super) fn key(bytes: [u8; 32]) -> Key {
    let (words, _) = bytes.as_chunks::<8>();
    let word = |at: usize| words.get(at).map_or(0, |word| u64::from_be_bytes(*word));
    Key {
        a: word(0),
        b: word(1),
        c: word(2),
        d: word(3),
    }
}

/// The bytes of a key.
pub(super) fn bytes(key: Key) -> [u8; 32] {
    let mut all = [0; 32];
    let (words, _) = all.as_chunks_mut::<8>();
    for (to, from) in words.iter_mut().zip([key.a, key.b, key.c, key.d]) {
        *to = from.to_be_bytes();
    }
    all
}

/// The key that Base64 spells, if it spells one.
pub(super) fn spelled(text: &str) -> Option<Key> {
    let read = Base64::<Standard>::parse(text).ok()?;
    read.as_bytes().try_into().ok().map(key)
}

/// The 32 bytes of a secret that Base64 spells.
fn secret(text: &str) -> Option<Zeroizing<[u8; 32]>> {
    let read = Base64::<Standard>::parse(text).ok()?;
    let read = Zeroizing::new(read.into_inner());
    read.as_slice().try_into().ok().map(Zeroizing::new)
}

/// The Ed25519 public key that a private one gives, from its Base64.
pub(super) fn signs_as(private: &str) -> Option<Key> {
    let pair = Ed25519KeyPair::from_seed_unchecked(secret(private)?.as_slice()).ok()?;
    pair.public_key().as_ref().try_into().ok().map(key)
}

/// The Curve25519 public key that a private one gives, from its Base64.
pub(super) fn opens_as(private: &str) -> Option<Key> {
    let private = PrivateKey::from_private_key(&X25519, secret(private)?.as_slice()).ok()?;
    let public = private.compute_public_key().ok()?;
    public.as_ref().try_into().ok().map(key)
}

/// A signed object: the bytes its signatures are over, and what those bytes
/// say.
pub(super) struct Signed {
    bytes: String,
    says: Map<String, Value>,
    signatures: Map<String, Value>,
}

impl Signed {
    /// Reads `object`; `None` where it is no object of canonical JSON.
    pub(super) fn read(object: &impl Serialize) -> Option<Self> {
        let Value::Object(mut whole) = serde_json::to_value(object).ok()? else {
            return None;
        };
        let signatures = match whole.remove("signatures") {
            Some(Value::Object(signatures)) => signatures,
            _ => Map::new(),
        };
        whole.remove("unsigned");
        let bytes = CanonicalJsonValue::try_from(Value::Object(whole))
            .ok()?
            .to_string();
        let says = serde_json::from_str(&bytes).ok()?;
        Some(Self {
            bytes,
            says,
            signatures,
        })
    }

    /// The text under `name`.
    fn text(&self, name: &str) -> Option<&str> {
        self.says.get(name)?.as_str()
    }

    /// Whether `by`, as a key of `user`, signed these bytes.
    fn signed_by(&self, user: &str, by: Key) -> bool {
        let Some(theirs) = self.signatures.get(user).and_then(Value::as_object) else {
            return false;
        };
        theirs.iter().any(|(name, signature)| {
            name.strip_prefix("ed25519:").and_then(spelled) == Some(by)
                && signature.as_str().is_some_and(|text| {
                    Base64::<Standard>::parse(text).is_ok_and(|signature| {
                        UnparsedPublicKey::new(&ED25519, bytes(by))
                            .verify(self.bytes.as_bytes(), signature.as_bytes())
                            .is_ok()
                    })
                })
        })
    }

    /// The `keys` of a cross-signing key for `usage`; empty where it is for
    /// something else. An entry that is no Ed25519 key has no place in one,
    /// and then none of them counts.
    pub(super) fn cross_signing_keys(&self, usage: &str) -> Vec<NamedKey> {
        let meant = self
            .says
            .get("usage")
            .and_then(Value::as_array)
            .is_some_and(|all| all.iter().any(|one| one.as_str() == Some(usage)));
        let Some(keys) = self.says.get("keys").and_then(Value::as_object) else {
            return Vec::new();
        };
        if !meant {
            return Vec::new();
        }
        let read = keys.iter().map(|(name, value)| {
            Some(NamedKey {
                name: name.strip_prefix("ed25519:").and_then(spelled),
                key: spelled(value.as_str()?)?,
            })
        });
        read.collect::<Option<_>>().unwrap_or_default()
    }

    /// The user the bytes name.
    pub(super) fn user(&self) -> Option<&str> {
        self.text("user_id")
    }

    /// The device's key of this algorithm.
    fn device_key(&self, algorithm: &str) -> Option<Key> {
        let name = format!("{algorithm}:{}", self.text("device_id")?);
        spelled(self.says.get("keys")?.get(name)?.as_str()?)
    }
}

/// A [`Says`] that keeps its texts.
enum Said {
    SelfSigning {
        user: String,
        key: Key,
    },
    UserSigning {
        user: String,
        key: Key,
    },
    Master {
        user: String,
        key: Key,
    },
    Device {
        user: String,
        device: String,
        signing: Key,
        agreement: Key,
    },
    Backup {
        key: Key,
    },
}

impl Said {
    fn says(&self) -> Says<'_> {
        match *self {
            Said::SelfSigning { ref user, key } => Says::SelfSigning { user, key },
            Said::UserSigning { ref user, key } => Says::UserSigning { user, key },
            Said::Master { ref user, key } => Says::Master { user, key },
            Said::Device {
                ref user,
                ref device,
                signing,
                agreement,
            } => Says::Device {
                user,
                device,
                signing,
                agreement,
            },
            Said::Backup { key } => Says::Backup { key },
        }
    }
}

/// The signatures that held, for the core's `trust_chain`. Nothing gets in
/// but by [`Signed::signed_by`].
#[derive(Default)]
pub(super) struct Held(Vec<(Key, Said)>);

impl Held {
    /// The self-signing key in `signed`, where `master` of `user` signed it.
    /// What is kept names the user that the bytes name, so a key that is
    /// somebody else's by them leads nowhere in the core.
    pub(super) fn self_signing(&mut self, user: &str, master: Key, signed: &Signed) -> Option<Key> {
        let key = only_key(&signed.cross_signing_keys("self_signing"))?;
        let named = signed.user()?;
        signed.signed_by(user, master).then(|| {
            self.0.push((
                master,
                Said::SelfSigning {
                    user: named.to_owned(),
                    key,
                },
            ));
            key
        })
    }

    /// The user-signing key in `signed`, likewise.
    pub(super) fn user_signing(&mut self, user: &str, master: Key, signed: &Signed) -> Option<Key> {
        let key = only_key(&signed.cross_signing_keys("user_signing"))?;
        let named = signed.user()?;
        signed.signed_by(user, master).then(|| {
            self.0.push((
                master,
                Said::UserSigning {
                    user: named.to_owned(),
                    key,
                },
            ));
            key
        })
    }

    /// The master key in `signed`, where `by`, the user-signing key of
    /// `user`, signed it.
    pub(super) fn master(&mut self, user: &str, by: Key, signed: &Signed) {
        let key = only_key(&signed.cross_signing_keys("master"));
        if let (Some(key), Some(named)) = (key, signed.user())
            && signed.signed_by(user, by)
        {
            let user = named.to_owned();
            self.0.push((by, Said::Master { user, key }));
        }
    }

    /// The device in `signed`, where `by`, the self-signing key of `user`,
    /// signed it.
    pub(super) fn device(&mut self, user: &str, by: Key, signed: &Signed) {
        if let Some(signing) = signed.device_key("ed25519")
            && let Some(agreement) = signed.device_key("curve25519")
            && let (Some(named), Some(device)) = (signed.user(), signed.text("device_id"))
            && signed.signed_by(user, by)
        {
            self.0.push((
                by,
                Said::Device {
                    user: named.to_owned(),
                    device: device.to_owned(),
                    signing,
                    agreement,
                },
            ));
        }
    }

    /// The public key of a backup in `signed`, where `by`, the master key of
    /// `user`, signed it. The key is returned whoever signed it.
    pub(super) fn backup(&mut self, user: &str, by: Option<Key>, signed: &Signed) -> Option<Key> {
        let key = spelled(signed.text("public_key")?)?;
        if let Some(by) = by
            && signed.signed_by(user, by)
        {
            self.0.push((by, Said::Backup { key }));
        }
        Some(key)
    }

    /// As the core takes them.
    pub(super) fn checked(&self) -> Vec<Checked<'_>> {
        self.0
            .iter()
            .map(|(by, said)| Checked {
                by: *by,
                says: said.says(),
            })
            .collect()
    }
}
