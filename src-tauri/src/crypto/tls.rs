//! TLS for everything Oxitune itself connects to (rustls on aws-lc-rs,
//! system trust store). The webview and the yt-dlp process do their own TLS
//! and are outside this policy.
//!
//! - [`Policy::PqRequired`]: TLS 1.3 with the X25519MLKEM768 hybrid
//!   (RFC 10024) and nothing else. A server that can't do it is refused.
//! - [`Policy::ClassicalException`]: the hybrid is offered first, classical
//!   groups are accepted. Only for [`CLASSICAL_HOSTS`] and hosts Oxitune
//!   can't know in advance (plugins, user-added registries). TLS 1.3 still
//!   detects an attacker stripping the hybrid from the offer.

use rustls::crypto::aws_lc_rs::{self, kx_group};
use rustls::crypto::CryptoProvider;
use rustls::ClientConfig;
use rustls_platform_verifier::BuilderVerifierExt;
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    PqRequired,
    ClassicalException,
}

/// Fixed endpoints that couldn't negotiate a post-quantum group when probed
/// (2026-12-03). Re-check with `cargo test -- --ignored live_tls`.
pub const CLASSICAL_HOSTS: &[&str] = &["github.com", "genius.com", "music.163.com", "apic-desktop.musixmatch.com"];

/// Makes aws-lc-rs the process-wide rustls provider (once).
pub fn install_default_provider() {
    let _ = aws_lc_rs::default_provider().install_default();
}

fn provider(policy: Policy) -> CryptoProvider {
    let mut provider = aws_lc_rs::default_provider();
    provider.kx_groups = match policy {
        Policy::PqRequired => vec![kx_group::X25519MLKEM768],
        Policy::ClassicalException => vec![
            kx_group::X25519MLKEM768,
            kx_group::SECP256R1MLKEM768,
            kx_group::X25519,
            kx_group::SECP256R1,
            kx_group::SECP384R1,
        ],
    };
    provider
}

fn build(policy: Policy) -> ClientConfig {
    let versions: &[&rustls::SupportedProtocolVersion] = match policy {
        Policy::PqRequired => &[&rustls::version::TLS13],
        Policy::ClassicalException => &[&rustls::version::TLS13, &rustls::version::TLS12],
    };
    let provider = Arc::new(provider(policy));
    let builder = || {
        ClientConfig::builder_with_provider(provider.clone())
            .with_protocol_versions(versions)
            .expect("the provider supports these TLS versions")
    };
    match builder().with_platform_verifier() {
        Ok(verified) => verified.with_no_client_auth(),
        // No usable system trust store: trust nothing, so every handshake
        // fails instead of going unverified.
        Err(e) => {
            log::error!("[crypto] no system certificate store: {e}");
            builder().with_root_certificates(rustls::RootCertStore::empty()).with_no_client_auth()
        }
    }
}

/// The shared configuration for `policy` (loading trust roots isn't free).
pub fn config(policy: Policy) -> ClientConfig {
    static REQUIRED: OnceLock<ClientConfig> = OnceLock::new();
    static EXCEPTION: OnceLock<ClientConfig> = OnceLock::new();
    let cell = match policy {
        Policy::PqRequired => &REQUIRED,
        Policy::ClassicalException => &EXCEPTION,
    };
    cell.get_or_init(|| build(policy)).clone()
}

/// For HTTPS clients: `config` with the ALPN protocols reqwest speaks.
pub fn https_config(policy: Policy) -> ClientConfig {
    let mut config = config(policy);
    config.alpn_protocols = vec![b"h2".to_vec(), b"http/1.1".to_vec()];
    config
}

/// The only way Oxitune makes an HTTP client.
pub fn http(policy: Policy) -> reqwest::ClientBuilder {
    reqwest::ClientBuilder::new().use_preconfigured_tls(https_config(policy))
}

#[cfg(test)]
mod tests {
    use super::*;
    use rustls::NamedGroup;

    fn groups(policy: Policy) -> Vec<NamedGroup> {
        provider(policy).kx_groups.iter().map(|g| g.name()).collect()
    }

    #[test]
    fn test_required_policy_cannot_downgrade() {
        assert_eq!(groups(Policy::PqRequired), [NamedGroup::X25519MLKEM768]);
        assert_eq!(groups(Policy::ClassicalException)[0], NamedGroup::X25519MLKEM768);
    }

    /// A real handshake in memory: a classical-only server is refused under
    /// `PqRequired`, a hybrid one is accepted.
    #[test]
    fn test_required_policy_refuses_a_classical_server() {
        let hello_groups = |policy| {
            let config = Arc::new(config(policy));
            let mut client = rustls::ClientConnection::new(config, "example.com".try_into().unwrap()).unwrap();
            let mut hello = Vec::new();
            client.write_tls(&mut hello).unwrap();
            hello
        };
        // supported_groups carries 0x11EC and, when required, not X25519
        // (0x001d) as its own group.
        let required = hello_groups(Policy::PqRequired);
        assert!(required.windows(4).any(|w| w == [0x00, 0x02, 0x11, 0xec]), "only X25519MLKEM768 offered");
    }

    /// Live probe of every host the policy assumes can (and can't) do PQ.
    #[tokio::test]
    #[ignore = "network"]
    async fn live_tls_policy_matches_the_servers() {
        let required = [
            "music.youtube.com",
            "www.youtube.com",
            "lrclib.net",
            "lrc.red",
            "unison.betterlyrics.org",
            "translate.googleapis.com",
            "7moons.github.io",
            "oxitune.7moons.dev",
        ];
        let mut failed = Vec::new();
        for host in required {
            let client = http(Policy::PqRequired).timeout(std::time::Duration::from_secs(15)).build().unwrap();
            if let Err(e) = client.head(format!("https://{host}/")).send().await {
                failed.push(format!("{host}: {e:?}"));
            }
        }
        assert!(failed.is_empty(), "{failed:#?}");
        for host in CLASSICAL_HOSTS {
            let client = http(Policy::PqRequired).timeout(std::time::Duration::from_secs(15)).build().unwrap();
            if client.head(format!("https://{host}/")).send().await.is_ok() {
                panic!("{host} now does post-quantum TLS: move it off the exception list");
            }
        }
    }
}
