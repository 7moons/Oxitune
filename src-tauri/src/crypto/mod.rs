//! The one place Oxitune's cryptography is chosen. Everything else calls
//! this module; no other file names a crypto library (`tests` below enforces
//! it).
//!
//! - algorithms and whether they may be used: this file
//! - hashes: [`hash`]
//! - room keys, AEAD and install signatures: [`room`]
//! - signatures on downloaded software: [`software`]
//! - TLS: [`tls`]
//!
//! To retire an algorithm, set its [`Status`] to `Disabled`: every operation
//! asks [`allow`] first and fails closed.

pub mod hash;
pub mod release;
pub mod room;
pub mod software;
pub mod tls;

use parking_lot::Mutex;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Algorithm {
    MlDsa87,
    SlhDsaSha2_256s,
    /// minisign. Quantum-vulnerable; see [`Status::Transitional`].
    Ed25519,
    Aes256Gcm,
    HkdfSha384,
    Sha384,
    /// Fixed by formats Oxitune doesn't control or that are already signed.
    Sha256,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Approved,
    /// Quantum-vulnerable, still needed to verify what publishers sign today.
    /// Never the only check once a post-quantum key is configured.
    Transitional,
    Disabled,
}

impl Algorithm {
    /// The identifier used in data formats and key strings.
    pub const fn id(self) -> &'static str {
        match self {
            Self::MlDsa87 => "ml-dsa-87",
            Self::SlhDsaSha2_256s => "slh-dsa-sha2-256s",
            Self::Ed25519 => "ed25519",
            Self::Aes256Gcm => "aes-256-gcm",
            Self::HkdfSha384 => "hkdf-sha-384",
            Self::Sha384 => "sha-384",
            Self::Sha256 => "sha-256",
        }
    }

    pub const fn status(self) -> Status {
        match self {
            Self::Ed25519 => Status::Transitional,
            _ => Status::Approved,
        }
    }
}

static USAGE: Mutex<BTreeMap<Algorithm, u64>> = Mutex::new(BTreeMap::new());

/// Gate and monitor for every operation: `false` if `alg` is disabled,
/// otherwise counts the use and logs the first one of this run.
pub fn allow(alg: Algorithm) -> bool {
    if alg.status() == Status::Disabled {
        log::error!("[crypto] refused disabled algorithm {}", alg.id());
        return false;
    }
    let mut usage = USAGE.lock();
    let count = usage.entry(alg).or_insert(0);
    if *count == 0 {
        log::info!("[crypto] using {} ({:?})", alg.id(), alg.status());
    }
    *count += 1;
    true
}

/// How often each algorithm was used since the app started.
#[cfg(test)]
pub fn usage() -> BTreeMap<Algorithm, u64> {
    USAGE.lock().clone()
}

/// `N` bytes from the operating system's CSPRNG.
pub fn random<const N: usize>() -> [u8; N] {
    use aws_lc_rs::rand::SecureRandom;
    let mut out = [0u8; N];
    aws_lc_rs::rand::SystemRandom::new().fill(&mut out).expect("OS random number generator");
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    /// Drops inline `#[cfg(test)] mod name { … }` blocks (closed by a `}` in
    /// the first column). A `mod name;` declaration cuts nothing.
    fn without_test_modules(text: &str) -> String {
        let mut out = String::new();
        let (mut cfg_test, mut inside) = (false, false);
        for line in text.lines() {
            if inside {
                inside = line != "}";
                continue;
            }
            inside = cfg_test && line.starts_with("mod ") && line.ends_with('{');
            cfg_test = line == "#[cfg(test)]";
            out.push_str(line);
            out.push('\n');
        }
        out
    }

    #[test]
    fn test_the_guard_reads_code_after_a_test_module() {
        let text = "#[cfg(test)]\nmod a;\nfn x() {}\n#[cfg(test)]\nmod t {\n    y();\n}\nfn z() {}\n";
        let code = without_test_modules(text);
        assert!(code.contains("fn x") && code.contains("fn z") && !code.contains("y();"));
    }

    fn sources(dir: &Path, out: &mut Vec<(String, String)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                if path.file_name().is_some_and(|n| n != "crypto") {
                    sources(&path, out);
                }
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                out.push((path.display().to_string(), without_test_modules(&text)));
            }
        }
    }

    /// Crypto stays behind this module, and no HTTPS or MQTT client is built
    /// around the TLS policy.
    #[test]
    fn test_no_crypto_or_tls_clients_outside_this_module() {
        let mut files = Vec::new();
        sources(Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/src")), &mut files);
        assert!(files.len() > 30);
        let banned = [
            "aws_lc_rs::",
            "ring::",
            "fips205::",
            "minisign_verify::",
            "Client::new(",
            "Client::builder(",
            "Client::default(",
            "ClientBuilder::new(",
            "reqwest::get(",
            "tls_with_default_config",
            "TlsConfiguration::Native",
            "TlsConfiguration::Simple",
            "Transport::tls(",
            "danger_accept",
        ];
        for (path, code) in files {
            for word in banned {
                let hit = code.lines().any(|l| !l.trim_start().starts_with("//") && l.match_indices(word).any(|(i, _)| {
                    // `String::`, not `ring::`.
                    !l[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_')
                }));
                assert!(!hit, "{path} uses {word}: go through src/crypto");
            }
        }
    }

    #[test]
    fn test_use_is_counted() {
        let before = usage().get(&Algorithm::Sha384).copied().unwrap_or(0);
        assert!(allow(Algorithm::Sha384));
        assert!(usage()[&Algorithm::Sha384] > before);
    }

}
