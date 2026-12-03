//! Signatures on software Oxitune downloads (plugin registry indexes and app
//! updates).
//!
//! Two independent detached signatures over the same bytes: minisign
//! (Ed25519, what publishers sign today) and SLH-DSA-SHA2-256s (FIPS 205,
//! hash-based, so it doesn't share a hard problem with the lattice
//! algorithms used elsewhere). When a publisher has an SLH-DSA key, **both**
//! must verify: a missing post-quantum signature is a failure, never a reason
//! to fall back. App updates and the official registry require both. This is a verification policy over two standard signatures,
//! not a combined signature scheme.
//!
//! Signing: `scripts/pq-sign.sh`.

use super::{allow, Algorithm};
use base64::{engine::general_purpose::STANDARD, Engine};
use fips205::slh_dsa_sha2_256s as slh;
use fips205::traits::{SerDes, Verifier};

/// How an SLH-DSA public key is written next to a minisign key.
pub const PQ_KEY_PREFIX: &str = "slh-dsa-sha2-256s:";
/// FIPS 205 context strings: a signature for one purpose is no good for
/// another.
pub const REGISTRY_CONTEXT: &[u8] = b"oxitune-registry-v1";
pub const UPDATE_CONTEXT: &[u8] = b"oxitune-update-v1";

/// The public halves of the production SLH-DSA keys
/// (`slh-dsa-sha2-256s:<base64>`), for app updates and for the official
/// plugin registry: two independent key pairs, generated offline
/// (`docs/updates.md`). A list so a key can be rotated: ship a build that
/// trusts the old and the new one, switch signing, then ship one without the
/// old key (that is also how a key is revoked).
///
/// **An empty list disables the mechanism** (no in-app updates, no installs
/// from the official registry): there is no fallback to Ed25519 alone, and
/// the release workflow refuses to build (`scripts/pq-sign.sh gate`).
pub const UPDATE_PQ_KEYS: &[&str] = &[
    "slh-dsa-sha2-256s:ACoHChX1eYyKZjknMADYhQvpAwlxPPzWP/pRSDtdmecUAWOjGqIVtynFM/8OunbQjd7b0vvWZu/CgLMcL2rqTA==",
];
pub const OFFICIAL_PQ_KEYS: &[&str] = &[
    "slh-dsa-sha2-256s:mZERRKUln0hdkALE/fuK5vrecxri5xVvYlGyTGjpd2/1GZeWyoaMjadxGY8/QuvPwF6d1K4Qke1emNvCn7wvZw==",
];

pub struct PqKey(slh::PublicKey);

impl PqKey {
    pub fn parse(text: &str) -> Option<Self> {
        let raw = STANDARD.decode(text.trim().strip_prefix(PQ_KEY_PREFIX)?).ok()?;
        slh::PublicKey::try_from_bytes(raw.as_slice().try_into().ok()?).ok().map(Self)
    }

    pub fn verify(&self, data: &[u8], signature: &[u8], context: &[u8]) -> bool {
        let Ok(signature) = <&[u8; slh::SIG_LEN]>::try_from(signature) else {
            return false;
        };
        allow(Algorithm::SlhDsaSha2_256s) && self.0.verify(data, signature, context)
    }
}

/// Splits a publisher's key text into the minisign key and the SLH-DSA keys
/// written beside it.
pub fn split_keys(text: &str) -> (String, Vec<String>) {
    let mut pq = Vec::new();
    let lines: Vec<String> = text
        .lines()
        .filter_map(|line| {
            let kept: Vec<&str> = line
                .split(' ')
                .filter(|word| {
                    let is_pq = word.starts_with(PQ_KEY_PREFIX);
                    if is_pq {
                        pq.push(word.to_string());
                    }
                    !is_pq
                })
                .collect();
            let line = kept.join(" ").trim().to_string();
            (!line.is_empty()).then_some(line)
        })
        .collect();
    (lines.join("\n"), pq)
}

pub fn minisign_key(text: &str) -> Option<minisign_verify::PublicKey> {
    let text = text.trim();
    if text.contains('\n') {
        minisign_verify::PublicKey::decode(text).ok()
    } else {
        minisign_verify::PublicKey::from_base64(text).ok()
    }
}

/// Checks a `.minisig` file over `data`. Legacy (non-prehashed) signatures
/// are Ed25519 by the same key too.
pub fn verify_minisign(data: &[u8], signature: &str, key: &str) -> bool {
    let Some(key) = minisign_key(key) else {
        return false;
    };
    let Ok(signature) = minisign_verify::Signature::decode(signature) else {
        return false;
    };
    allow(Algorithm::Ed25519) && key.verify(data, &signature, true).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/fixtures/pqc/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// Interop: a signature made by OpenSSL via `scripts/pq-sign.sh`.
    #[test]
    fn test_slh_dsa_signature_from_openssl_verifies_only_as_made() {
        let key = PqKey::parse(&String::from_utf8(fixture("slh.pub")).unwrap()).unwrap();
        let msg = fixture("message.txt");
        let sig = fixture("message.txt.slhdsa");
        assert!(key.verify(&msg, &sig, REGISTRY_CONTEXT));
        assert!(!key.verify(&msg, &sig, UPDATE_CONTEXT), "wrong purpose");
        assert!(!key.verify(b"changed", &sig, REGISTRY_CONTEXT));
        assert!(!key.verify(&msg, &sig[1..], REGISTRY_CONTEXT));
        let mut bad = sig.clone();
        bad[100] ^= 1;
        assert!(!key.verify(&msg, &bad, REGISTRY_CONTEXT));
    }

    #[test]
    #[ignore = "benchmark: cargo test -- --ignored --nocapture bench_"]
    fn bench_slh_dsa_verify() {
        let key = PqKey::parse(&String::from_utf8(fixture("slh.pub")).unwrap()).unwrap();
        let (msg, sig) = (fixture("message.txt"), fixture("message.txt.slhdsa"));
        const N: u32 = 50;
        let start = std::time::Instant::now();
        (0..N).for_each(|_| assert!(key.verify(&msg, &sig, REGISTRY_CONTEXT)));
        println!("SLH-DSA-SHA2-256s verify {:?}, signature {} bytes", start.elapsed() / N, sig.len());
    }

    /// The checks over a whole installer. `OXITUNE_BENCH_DIR` holds
    /// `big.bin`, `big.bin.minisig` and `minisign.pub` (throwaway key).
    #[test]
    #[ignore = "benchmark: needs OXITUNE_BENCH_DIR"]
    fn bench_artifact_verify() {
        let dir = std::path::PathBuf::from(std::env::var("OXITUNE_BENCH_DIR").expect("OXITUNE_BENCH_DIR"));
        let read = |f: &str| std::fs::read(dir.join(f)).unwrap();
        let data = read("big.bin");
        let text = |f: &str| String::from_utf8(read(f)).unwrap();
        let (sig, key) = (text("big.bin.minisig"), text("minisign.pub"));
        let start = std::time::Instant::now();
        assert!(verify_minisign(&data, &sig, &key));
        let minisign = start.elapsed();
        let start = std::time::Instant::now();
        std::hint::black_box(crate::crypto::hash::sha384(&[&data]));
        println!("{} MiB: minisign {minisign:?}, SHA-384 {:?}", data.len() >> 20, start.elapsed());
    }

    #[test]
    fn test_keys_split_and_bad_pq_keys_are_refused() {
        let pq = format!("{PQ_KEY_PREFIX}AAAA");
        assert_eq!(split_keys(&format!("RWabc {pq} {pq}")), ("RWabc".into(), vec![pq.clone(), pq.clone()]));
        assert_eq!(split_keys(&format!("untrusted comment: x\nRWabc\n{pq}\n")), ("untrusted comment: x\nRWabc".into(), vec![pq.clone()]));
        assert_eq!(split_keys("RWabc"), ("RWabc".into(), vec![]));
        assert!(PqKey::parse(&pq).is_none());
        assert!(PqKey::parse("RWabc").is_none());
    }

    /// A key that doesn't parse would silently disable the mechanism, and one
    /// key for both purposes would defeat their separation.
    #[test]
    fn test_configured_production_keys_parse_and_are_independent() {
        assert!(UPDATE_PQ_KEYS.iter().chain(OFFICIAL_PQ_KEYS).all(|k| PqKey::parse(k).is_some()));
        assert!(UPDATE_PQ_KEYS.iter().all(|k| !OFFICIAL_PQ_KEYS.contains(k)));
    }
}
