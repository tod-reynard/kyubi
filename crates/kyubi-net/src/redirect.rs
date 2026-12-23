// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Every client's redirect policy: each hop asks `kyubi-core`
//! ([`kyubi_core::egress::redirect_hop`], EG-16 to EG-20;
//! [privacy-and-security.md](../../docs/privacy-and-security.md#the-one-http-client-constructor)).
//!
//! The closure converts the attempt into plain data (each URL split into
//! scheme, host and port by the URL library, EX-5; the number of URLs the
//! chain has requested so far) and carries out the answer. It decides
//! nothing itself. A custom policy replaces reqwest's own limit of ten
//! hops, so the limit is the core's too (EG-18).
//!
//! A refused hop fails the request with [`HopRefused`], whose text names
//! the rule and never a host. reqwest 0.13.5 wraps it in its own redirect
//! error, which carries the URL of the hop's origin (`error::redirect` in
//! `src/error.rs`), as its default policy's `TooManyRedirects` does.

use std::fmt;

use kyubi_core::egress::{EgressPermit, HopAnswer, redirect_hop};
use kyubi_core::network::UrlParts;
use reqwest::Url;
use reqwest::redirect::{Attempt, Policy};

/// The redirect policy of a client built for `permit`: the permit moves into
/// the closure, so every hop is judged against the route the client was
/// built for.
pub(crate) fn policy(permit: EgressPermit) -> Policy {
    Policy::custom(move |attempt: Attempt<'_>| {
        let answer = ask(&permit, attempt.previous(), attempt.url());
        if answer.follow {
            attempt.follow()
        } else {
            attempt.error(HopRefused::from(answer))
        }
    })
}

/// The core's answer for one hop from the last URL of `previous` to `next`.
fn ask(permit: &EgressPermit, previous: &[Url], next: &Url) -> HopAnswer {
    let from = previous.last().and_then(parts);
    let to = parts(next);
    redirect_hop(permit, from.as_ref(), to.as_ref(), previous.len())
}

/// A URL as the core reads it, or `None` when it has no host (EG-19 then
/// refuses the hop).
fn parts(url: &Url) -> Option<UrlParts> {
    Some(UrlParts {
        scheme: url.scheme().to_owned(),
        host: url.host_str()?.to_owned(),
        port: url.port(),
    })
}

/// A redirect hop the core refused, by the rules it broke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HopRefused {
    /// A URL of the hop did not split into scheme and host (EG-19).
    pub unsplit: bool,
    /// The hop went from `https` to `http` off an onion host (EG-16).
    pub downgrade: bool,
    /// The hop went from an onion host to one that is none (EG-25).
    pub off_onion: bool,
    /// The hop began or ended on an onion host written with a dot after
    /// it, which kyubi and Tor read as different hosts (EG-28).
    pub onion_trailing_dot: bool,
    /// An isolated slot's hop went to another host (EG-17).
    pub other_host: bool,
    /// The chain was longer than the core's limit (EG-18).
    pub too_many: bool,
}

impl From<HopAnswer> for HopRefused {
    fn from(answer: HopAnswer) -> Self {
        let r = answer.refusals;
        Self {
            unsplit: r.unsplit,
            downgrade: r.downgrade,
            off_onion: r.off_onion,
            onion_trailing_dot: r.onion_trailing_dot,
            other_host: r.other_host,
            too_many: r.too_many,
        }
    }
}

impl fmt::Display for HopRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("redirect refused:")?;
        let rules = [
            (self.unsplit, " no scheme or host"),
            (self.downgrade, " https to http"),
            (self.off_onion, " off an onion host"),
            (
                self.onion_trailing_dot,
                " an onion host with a dot after it",
            ),
            (self.other_host, " another host on an isolated slot"),
            (self.too_many, " too many hops"),
        ];
        for (broken, text) in rules {
            if broken {
                f.write_str(text)?;
            }
        }
        Ok(())
    }
}

impl std::error::Error for HopRefused {}

#[cfg(test)]
mod tests {
    use kyubi_core::egress::{Destination, EgressSettings, NetworkPolicy, Stage, Transport, route};

    use super::*;

    fn direct() -> EgressPermit {
        route(
            NetworkPolicy::Direct,
            Destination::Homeserver,
            Transport::Tcp,
            Stage::Account,
            false,
            EgressSettings {
                third_party_on: false,
                require_tor: false,
                ipv4_only: false,
            },
        )
        .expect("a homeserver request is allowed")
    }

    fn url(text: &str) -> Url {
        Url::parse(text).expect("a valid URL")
    }

    #[test]
    fn a_downgrade_is_refused_and_named_without_a_host() {
        let answer = ask(
            &direct(),
            &[url("https://hs.test/_matrix/client/versions")],
            &url("http://hs.test/_matrix/client/versions"),
        );
        assert!(!answer.follow);
        let refused = HopRefused::from(answer);
        assert!(refused.downgrade);
        let text = refused.to_string();
        assert_eq!(text, "redirect refused: https to http");
        assert!(!text.contains("hs.test"));
    }

    #[test]
    fn a_hop_to_an_onion_host_over_http_and_a_same_scheme_hop_are_followed() {
        let permit = direct();
        let onion = ask(
            &permit,
            &[url("https://hs.test/")],
            &url("http://abcdefghijklmnopqrstuvwxyz234567abcdefghijklmnopqrstuv.onion/"),
        );
        assert!(onion.follow);
        let same = ask(&permit, &[url("https://a.test/")], &url("https://b.test/"));
        assert!(same.follow);
    }

    #[test]
    fn the_eleventh_hop_is_the_first_refused() {
        let permit = direct();
        let chain: Vec<Url> = (0..=10)
            .map(|i| url(&format!("https://hs.test/{i}")))
            .collect();
        assert!(ask(&permit, &chain[..10], &url("https://hs.test/next")).follow);
        let eleventh = ask(&permit, &chain, &url("https://hs.test/next"));
        assert!(!eleventh.follow);
        assert!(HopRefused::from(eleventh).too_many);
    }
}
