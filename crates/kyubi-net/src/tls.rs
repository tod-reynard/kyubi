// SPDX-FileCopyrightText: 2026 The Kyubi contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! The TLS configuration every client is built with, and the one thing a
//! user can change in it: which key exchange it offers (D720,
//! [privacy-and-security.md](../../docs/privacy-and-security.md#http2-and-tls)).
//!
//! reqwest has no option for the key exchange groups, so the
//! configuration is built here and handed to it whole. All the rest is what
//! reqwest 0.13.5 builds for itself from the options matrix-sdk sets
//! (`ClientBuilder::build` in `src/async_impl/client.rs`), because it shows
//! in the `ClientHello` (D23): the aws-lc-rs provider, TLS 1.3 and 1.2, SNI,
//! and ALPN `h2` and `http/1.1`. The golden test in `kyubi-e2e`
//! (`tests/tls.rs`) holds both values to that.

use std::sync::Arc;

use rustls::RootCertStore;
use rustls::client::danger::ServerCertVerifier;
use rustls::client::{ClientConfig, WebPkiServerVerifier};
use rustls::crypto::CryptoProvider;

use crate::{ClientError, Verifier};

/// Which key exchange a client's TLS handshakes offer
/// (`network.connections.key_exchange`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum KeyExchange {
    /// rustls's own default since 0.23.49: X25519MLKEM768, then P-384,
    /// X25519 and P-256, with key shares for the first two. A server that
    /// knows the hybrid takes it in the first round trip, and one that does
    /// not takes a classical group.
    #[default]
    PostQuantum,
    /// The same without the hybrid, so with a key share for P-384 alone. The
    /// hybrid is not even listed: a server that prefers it would ask for its
    /// share, and the second message would be the long one that this value is
    /// there to avoid.
    Classical,
}

/// The aws-lc-rs provider with the key exchange groups of `offer`.
fn provider(offer: KeyExchange) -> Arc<CryptoProvider> {
    let mut provider = rustls::crypto::aws_lc_rs::default_provider();
    match offer {
        KeyExchange::PostQuantum => {}
        KeyExchange::Classical => provider
            .kx_groups
            .retain(|group| !group.name().post_quantum_secure()),
    }
    Arc::new(provider)
}

/// The TLS configuration of a client with `offer` and `verifier`.
pub(crate) fn config(offer: KeyExchange, verifier: Verifier) -> Result<ClientConfig, ClientError> {
    let provider = provider(offer);
    let checks: Arc<dyn ServerCertVerifier> = match verifier {
        Verifier::Platform => Arc::new(
            rustls_platform_verifier::Verifier::new(Arc::clone(&provider))
                .map_err(ClientError::Tls)?,
        ),
        Verifier::BundledRoots => WebPkiServerVerifier::builder_with_provider(
            Arc::new(bundled_roots()?),
            Arc::clone(&provider),
        )
        .build()
        .map_err(ClientError::Roots)?,
    };
    with_verifier(provider, checks)
}

fn with_verifier(
    provider: Arc<CryptoProvider>,
    checks: Arc<dyn ServerCertVerifier>,
) -> Result<ClientConfig, ClientError> {
    let mut config = ClientConfig::builder_with_provider(provider)
        .with_protocol_versions(&[&rustls::version::TLS13, &rustls::version::TLS12])
        .map_err(ClientError::Tls)?
        // Named so because it takes any verifier; both of `config`'s check
        // the certificate and the host name.
        .dangerous()
        .with_custom_certificate_verifier(checks)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    Ok(config)
}

/// The Mozilla root store `webpki-root-certs` bundles.
fn bundled_roots() -> Result<RootCertStore, ClientError> {
    let mut roots = RootCertStore::empty();
    for der in webpki_root_certs::TLS_SERVER_ROOT_CERTS {
        roots.add(der.clone()).map_err(ClientError::Tls)?;
    }
    Ok(roots)
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::Arc;

    use aws_lc_rs::rand::SystemRandom;
    use aws_lc_rs::signature::{ECDSA_P256_SHA256_ASN1_SIGNING, EcdsaKeyPair};
    use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
    use rustls::crypto::CryptoProvider;
    use rustls::crypto::aws_lc_rs::kx_group;
    use rustls::pki_types::{CertificateDer, PrivatePkcs8KeyDer, ServerName, UnixTime};
    use rustls::server::{ClientHello, ResolvesServerCert};
    use rustls::sign::CertifiedKey;
    use rustls::{
        ClientConnection, DigitallySignedStruct, HandshakeKind, NamedGroup, ProtocolVersion,
        ServerConfig, ServerConnection, SignatureScheme, SupportedProtocolVersion,
    };

    use super::{ClientConfig, KeyExchange, config, provider, with_verifier};
    use crate::Verifier;

    /// Takes any certificate, so that a test server needs none that a root
    /// signed. The key exchange is settled before a certificate is sent.
    #[derive(Debug)]
    struct AnyCertificate(Arc<CryptoProvider>);

    impl ServerCertVerifier for AnyCertificate {
        fn verify_server_cert(
            &self,
            _end_entity: &CertificateDer<'_>,
            _intermediates: &[CertificateDer<'_>],
            _server_name: &ServerName<'_>,
            _ocsp_response: &[u8],
            _now: UnixTime,
        ) -> Result<ServerCertVerified, rustls::Error> {
            Ok(ServerCertVerified::assertion())
        }

        fn verify_tls12_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn verify_tls13_signature(
            &self,
            _message: &[u8],
            _cert: &CertificateDer<'_>,
            _dss: &DigitallySignedStruct,
        ) -> Result<HandshakeSignatureValid, rustls::Error> {
            Ok(HandshakeSignatureValid::assertion())
        }

        fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
            self.0.signature_verification_algorithms.supported_schemes()
        }
    }

    /// One fresh key under a certificate that nothing reads.
    #[derive(Debug)]
    struct OneKey(Arc<CertifiedKey>);

    impl OneKey {
        fn new() -> Self {
            let pkcs8 =
                EcdsaKeyPair::generate_pkcs8(&ECDSA_P256_SHA256_ASN1_SIGNING, &SystemRandom::new())
                    .expect("a key pair");
            let key = rustls::crypto::aws_lc_rs::sign::any_ecdsa_type(
                &PrivatePkcs8KeyDer::from(pkcs8.as_ref().to_vec()).into(),
            )
            .expect("a signing key");
            Self(Arc::new(CertifiedKey::new(
                vec![CertificateDer::from(vec![0])],
                key,
            )))
        }
    }

    impl ResolvesServerCert for OneKey {
        fn resolve(&self, _hello: ClientHello<'_>) -> Option<Arc<CertifiedKey>> {
            Some(Arc::clone(&self.0))
        }
    }

    /// A server that knows `groups`, the one it likes best first.
    fn server(
        groups: &[&'static dyn rustls::crypto::SupportedKxGroup],
        versions: &[&'static SupportedProtocolVersion],
    ) -> Arc<ServerConfig> {
        let mut provider = rustls::crypto::aws_lc_rs::default_provider();
        provider.kx_groups = groups.to_vec();
        Arc::new(
            ServerConfig::builder_with_provider(Arc::new(provider))
                .with_protocol_versions(versions)
                .expect("a server's versions")
                .with_no_client_auth()
                .with_cert_resolver(Arc::new(OneKey::new())),
        )
    }

    /// What one finished handshake came to.
    #[derive(Debug, PartialEq, Eq)]
    struct Agreed {
        version: ProtocolVersion,
        group: NamedGroup,
        /// Whether the server had to ask for another key share.
        second_round: bool,
        /// Whether all that the client sent at once fits well inside one
        /// packet.
        short: bool,
    }

    /// A client that takes any certificate.
    fn trusting(offer: KeyExchange) -> ClientConfig {
        let provider = provider(offer);
        let any = Arc::new(AnyCertificate(Arc::clone(&provider)));
        with_verifier(provider, any).expect("a client's configuration")
    }

    /// Runs the handshake in memory until nothing more is said or the client
    /// refuses. Gives the client, why it refused, and the length of the most
    /// it sent at once.
    fn shake(
        client: ClientConfig,
        server: &Arc<ServerConfig>,
    ) -> (ClientConnection, Option<rustls::Error>, usize) {
        let name = ServerName::try_from("tls.test").expect("a name");
        let mut client = ClientConnection::new(Arc::new(client), name).expect("a client");
        let mut server = ServerConnection::new(Arc::clone(server)).expect("a server");
        let mut longest = 0;
        for _flight in 0..8 {
            let mut wire = Vec::new();
            while client.wants_write() {
                client.write_tls(&mut wire).expect("the client writes");
            }
            longest = longest.max(wire.len());
            let mut wire = io::Cursor::new(wire);
            while server.read_tls(&mut wire).expect("the server reads") > 0 {
                server.process_new_packets().expect("the server goes on");
            }
            let mut wire = Vec::new();
            while server.wants_write() {
                server.write_tls(&mut wire).expect("the server writes");
            }
            let mut wire = io::Cursor::new(wire);
            while client.read_tls(&mut wire).expect("the client reads") > 0 {
                if let Err(refusal) = client.process_new_packets() {
                    return (client, Some(refusal), longest);
                }
            }
        }
        (client, None, longest)
    }

    /// What `offer` and `server` agree on.
    fn agree(offer: KeyExchange, server: &Arc<ServerConfig>) -> Agreed {
        let (client, refusal, longest) = shake(trusting(offer), server);
        assert_eq!(refusal, None);
        assert!(!client.is_handshaking());
        Agreed {
            version: client.protocol_version().expect("a version"),
            group: client
                .negotiated_key_exchange_group()
                .expect("a group")
                .name(),
            second_round: client.handshake_kind() == Some(HandshakeKind::FullWithHelloRetryRequest),
            short: longest < 1_000,
        }
    }

    const BOTH: &[&SupportedProtocolVersion] = &[&rustls::version::TLS13, &rustls::version::TLS12];

    fn groups(order: KeyExchange) -> Vec<NamedGroup> {
        let config = config(order, Verifier::BundledRoots).expect("a configuration");
        config
            .crypto_provider()
            .kx_groups
            .iter()
            .map(|group| group.name())
            .collect()
    }

    /// D720: the default is rustls's own, and `classical` is that without the
    /// hybrid.
    #[test]
    fn the_groups_are_rustls_own_with_or_without_the_hybrid() {
        use NamedGroup::{X25519, X25519MLKEM768, secp256r1, secp384r1};
        assert_eq!(KeyExchange::default(), KeyExchange::PostQuantum);
        assert_eq!(
            groups(KeyExchange::PostQuantum),
            [X25519MLKEM768, secp384r1, X25519, secp256r1]
        );
        assert_eq!(
            groups(KeyExchange::Classical),
            [secp384r1, X25519, secp256r1]
        );
    }

    /// Each server a client may meet, and what comes of it with each value.
    /// With `classical` no message is long, not even to a server that likes
    /// the hybrid best: that is what the value is for.
    #[test]
    fn every_server_connects_with_either_value() {
        use KeyExchange::{Classical, PostQuantum};
        use NamedGroup::{X25519, X25519MLKEM768, secp256r1, secp384r1};
        let tls12: &[&SupportedProtocolVersion] = &[&rustls::version::TLS12];
        let hybrid = server(
            &[
                kx_group::X25519MLKEM768,
                kx_group::X25519,
                kx_group::SECP256R1,
                kx_group::SECP384R1,
            ],
            BOTH,
        );
        let common = server(
            &[kx_group::X25519, kx_group::SECP256R1, kx_group::SECP384R1],
            BOTH,
        );
        let x25519 = server(&[kx_group::X25519], BOTH);
        let p256 = server(&[kx_group::SECP256R1], BOTH);
        let old = server(&[kx_group::X25519, kx_group::SECP256R1], tls12);
        for (what, server, version, offer, group, second_round) in [
            ("hybrid", &hybrid, 3, PostQuantum, X25519MLKEM768, false),
            ("hybrid", &hybrid, 3, Classical, secp384r1, false),
            ("common", &common, 3, PostQuantum, secp384r1, false),
            ("common", &common, 3, Classical, secp384r1, false),
            ("X25519", &x25519, 3, PostQuantum, X25519, true),
            ("X25519", &x25519, 3, Classical, X25519, true),
            ("P-256", &p256, 3, PostQuantum, secp256r1, true),
            ("P-256", &p256, 3, Classical, secp256r1, true),
            ("TLS 1.2", &old, 2, PostQuantum, X25519, false),
            ("TLS 1.2", &old, 2, Classical, X25519, false),
        ] {
            assert_eq!(
                agree(offer, server),
                Agreed {
                    version: if version == 3 {
                        ProtocolVersion::TLSv1_3
                    } else {
                        ProtocolVersion::TLSv1_2
                    },
                    group,
                    second_round,
                    short: offer == Classical,
                },
                "{what} {offer:?}"
            );
        }
    }

    /// What a client is built with checks certificates: neither verifier
    /// takes one that no root signed.
    #[test]
    fn a_certificate_no_root_signed_is_refused() {
        let server = server(&[kx_group::X25519], BOTH);
        for verifier in [Verifier::Platform, Verifier::BundledRoots] {
            // A machine without any root gives no platform verifier at all.
            let Ok(client) = config(KeyExchange::default(), verifier) else {
                assert_eq!(verifier, Verifier::Platform);
                continue;
            };
            let (_client, refusal, _longest) = shake(client, &server);
            assert!(
                matches!(refusal, Some(rustls::Error::InvalidCertificate(_))),
                "{verifier:?}: {refusal:?}"
            );
        }
    }

    /// Tor and proxy clients get rustls's own verifier, which fetches
    /// nothing; the platform's may ask a CA outside the route (Q76). The
    /// configuration shows its verifier in `Debug` output alone.
    #[test]
    fn the_bundled_roots_never_come_with_the_platform_verifier() {
        let shown =
            |verifier| config(KeyExchange::default(), verifier).map(|config| format!("{config:?}"));
        let bundled = shown(Verifier::BundledRoots).expect("a configuration");
        assert!(bundled.contains("verifier: WebPkiServerVerifier"));
        if let Ok(platform) = shown(Verifier::Platform) {
            assert!(!platform.contains("verifier: WebPkiServerVerifier"));
        }
    }
}
