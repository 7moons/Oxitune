//! Plugin registries: an `index.json` signed with minisign (Ed25519) by the
//! registry's own key, listing each plugin's archive URL and SHA-256. A
//! registry that also has an SLH-DSA key (`crypto/software.rs`) signs
//! `index.json.slhdsa` too, and then both signatures are required, as are
//! the index's `sequence` and `expires`.
//!
//! Oxitune comes with one registry, the official one (`official()`, its key
//! built in; the user can hide it), and the user can add others (URL +
//! public key). The official one also needs the SLH-DSA signature to install
//! anything. Nothing from a registry is used unless the signatures check
//! out with those keys, and no archive is unpacked unless its SHA-256 matches
//! the signed index.

use crate::crypto::software;
use crate::crypto::tls::{self, Policy};
use serde::{Deserialize, Serialize};

pub const INDEX_FORMAT: u32 = 1;
const MAX_INDEX_BYTES: usize = 2 * 1024 * 1024;
const MAX_ARCHIVE_BYTES: usize = super::manifest::MAX_PLUGIN_BYTES as usize;
const FETCH_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(20);

/// The official registry (github.com/7moons/oxitune-plugins, published on GitHub Pages).
pub const OFFICIAL_URL: &str = "https://7moons.github.io/oxitune-plugins/index.json";
/// Its minisign key (`minisign.pub` in that repo, key id 2254F07B14D10D3E).
/// Only the registry's release workflow holds the secret half.
pub const OFFICIAL_KEY: &str = "RWQ+DdEUe/BUIiUnj3ovEvBOs/mbG7mVy+1yR0/0VqkAAKX/36+pTw34";

pub fn official() -> Registry {
    let public_key = std::iter::once(&OFFICIAL_KEY).chain(software::OFFICIAL_PQ_KEYS).copied().collect::<Vec<_>>().join(" ");
    Registry { url: OFFICIAL_URL.into(), public_key, name: String::new(), allow_classical: false, official: true }
}

/// The official registry installs nothing in a build without its SLH-DSA key:
/// minisign alone is not enough for it.
pub fn install_allowed(reg: &Registry) -> Result<(), String> {
    if reg.official && keys(&reg.public_key)?.1.is_empty() {
        return Err("plugins.error.noProductionKey".into());
    }
    Ok(())
}

/// A registry: the official one or one the user added.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Registry {
    /// `https://…/index.json`; the signature is at `…/index.json.minisig`.
    pub url: String,
    /// The minisign public key (the `RW…` line, or the whole key file).
    pub public_key: String,
    #[serde(default)]
    pub name: String,
    /// The user's explicit exception: this registry signs with minisign
    /// (Ed25519) only. Without it, a registry needs an SLH-DSA key.
    #[serde(default)]
    pub allow_classical: bool,
    /// Built in, never read from the state file (a stored registry can't
    /// claim to be the official one).
    #[serde(default, skip_deserializing)]
    pub official: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IndexEntry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub api_version: u32,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub permissions: Vec<String>,
    /// `https://` URL of the `.tar.gz`.
    pub url: String,
    /// Lower-case hex SHA-256 of the archive.
    pub sha256: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryIndex {
    pub format: u32,
    #[serde(default)]
    pub name: String,
    /// Grows with every published index; an older one is refused (rollback).
    /// Required when the registry has an SLH-DSA key, as is `expires`.
    #[serde(default)]
    pub sequence: Option<u64>,
    /// Unix seconds after which the index is refused (freeze).
    #[serde(default)]
    pub expires: Option<u64>,
    pub plugins: Vec<IndexEntry>,
}

/// The minisign key and the SLH-DSA keys, if the text names any. A malformed
/// post-quantum key is an error, never ignored.
pub(crate) fn keys(text: &str) -> Result<(String, Vec<software::PqKey>), String> {
    let bad = || "plugins.error.badKey".to_string();
    let (minisign, pq) = software::split_keys(text);
    software::minisign_key(&minisign).ok_or_else(bad)?;
    let pq = pq.iter().map(|k| software::PqKey::parse(k).ok_or_else(bad)).collect::<Result<_, _>>()?;
    Ok((minisign, pq))
}

/// A user's registry without a post-quantum key is used only under the
/// explicit exception. (The official one without a key can be listed but
/// installs nothing, see `install_allowed`.)
pub fn require_pq(reg: &Registry) -> Result<(), String> {
    if !reg.official && !reg.allow_classical && keys(&reg.public_key)?.1.is_empty() {
        return Err("plugins.error.pqRequired".into());
    }
    Ok(())
}

/// Whether `new` may replace the pinned key `old` in place: the same minisign
/// key and every SLH-DSA key kept (adding one starts a rotation). Anything
/// else means removing the registry and adding it again.
pub fn keeps_pinned_key(old: &str, new: &str) -> bool {
    let split = |text: &str| {
        let (minisign, pq) = software::split_keys(text);
        (minisign.lines().last().unwrap_or_default().to_string(), pq)
    };
    let ((old_minisign, old_pq), (new_minisign, new_pq)) = (split(old), split(new));
    old_minisign == new_minisign && old_pq.iter().all(|k| new_pq.contains(k))
}

pub fn validate_registry(reg: &Registry) -> Result<(), String> {
    let url = url::Url::parse(&reg.url).map_err(|_| "plugins.error.badRegistryUrl".to_string())?;
    if url.scheme() != "https" {
        return Err("plugins.error.badRegistryUrl".into());
    }
    keys(&reg.public_key).map(|_| ())
}

/// Checks `signature` (a `.minisig` file) over `index`, and `pq_signature`
/// when the key has an SLH-DSA half, then parses the index. Refuses unknown
/// formats and malformed entries.
pub fn verify_index(index: &[u8], signature: &str, pq_signature: Option<&[u8]>, key: &str) -> Result<RegistryIndex, String> {
    if index.len() > MAX_INDEX_BYTES {
        return Err("plugins.error.badIndex".into());
    }
    let (minisign, pq) = keys(key)?;
    let bad = || "plugins.error.badSignature".to_string();
    if !software::verify_minisign(index, signature, &minisign) {
        return Err(bad());
    }
    if !pq.is_empty() && !pq_signature.is_some_and(|s| pq.iter().any(|k| k.verify(index, s, software::REGISTRY_CONTEXT))) {
        return Err(bad());
    }
    let parsed: RegistryIndex = serde_json::from_slice(index).map_err(|_| "plugins.error.badIndex".to_string())?;
    if parsed.format != INDEX_FORMAT {
        return Err("plugins.error.badIndex".into());
    }
    check_freshness(&parsed, !pq.is_empty(), crate::crypto::release::unix_now())?;
    for e in &parsed.plugins {
        let https = url::Url::parse(&e.url).is_ok_and(|u| u.scheme() == "https");
        let hex = e.sha256.len() == 64 && e.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !super::manifest::is_valid_id(&e.id) || !https || !hex || semver::Version::parse(&e.version).is_err() {
            return Err("plugins.error.badIndex".into());
        }
    }
    Ok(parsed)
}

fn check_freshness(index: &RegistryIndex, required: bool, now: u64) -> Result<(), String> {
    if (required && (index.sequence.is_none() || index.expires.is_none())) || index.expires.is_some_and(|e| e <= now) {
        return Err("plugins.error.staleIndex".into());
    }
    Ok(())
}

fn client(policy: Policy) -> Result<reqwest::Client, String> {
    tls::http(policy)
        .timeout(FETCH_TIMEOUT)
        .https_only(true)
        .build()
        .map_err(|e| e.to_string())
}

async fn get_capped(url: &str, cap: usize, policy: Policy) -> Result<Vec<u8>, String> {
    let mut res = client(policy)?
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|_| "plugins.error.network".to_string())?;
    let mut body = Vec::new();
    while let Some(chunk) = res.chunk().await.map_err(|_| "plugins.error.network".to_string())? {
        if body.len() + chunk.len() > cap {
            return Err("plugins.error.tooBig".into());
        }
        body.extend_from_slice(&chunk);
    }
    Ok(body)
}

/// Downloads and verifies a registry's index.
pub async fn fetch_index(reg: &Registry) -> Result<RegistryIndex, String> {
    validate_registry(reg)?;
    require_pq(reg)?;
    // The official registry is on GitHub Pages, which does post-quantum TLS;
    // a user's own registry may be anywhere.
    let policy = if reg.official { Policy::PqRequired } else { Policy::ClassicalException };
    let index = get_capped(&reg.url, MAX_INDEX_BYTES, policy).await?;
    let sig = get_capped(&format!("{}.minisig", reg.url), 4096, policy).await?;
    let pq_sig = match keys(&reg.public_key)?.1.is_empty() {
        false => Some(get_capped(&format!("{}.slhdsa", reg.url), 64 * 1024, policy).await?),
        true => None,
    };
    verify_index(&index, &String::from_utf8_lossy(&sig), pq_sig.as_deref(), &reg.public_key)
}

pub fn sha256_hex(data: &[u8]) -> String {
    crate::crypto::hash::sha256_hex(data)
}

/// Downloads an archive and checks it against the signed SHA-256.
pub async fn fetch_archive(entry: &IndexEntry) -> Result<Vec<u8>, String> {
    // Archives are release files, usually on github.com; the signed hash is
    // what protects them.
    let data = get_capped(&entry.url, MAX_ARCHIVE_BYTES, Policy::ClassicalException).await?;
    check_archive(&data, entry)?;
    Ok(data)
}

pub fn check_archive(data: &[u8], entry: &IndexEntry) -> Result<(), String> {
    if sha256_hex(data) == entry.sha256 {
        Ok(())
    } else {
        Err("plugins.error.badChecksum".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/registry");

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{FIXTURES}/{name}")).unwrap()
    }

    fn key() -> String {
        String::from_utf8(fixture("test.pub")).unwrap()
    }

    /// A built and signed registry (`index.json`, `.minisig`, `.slhdsa` and
    /// `key.txt` with both public keys), checked as the app would. For the
    /// registry repository before publishing, and `scripts/release-rehearsal.sh`.
    #[test]
    #[ignore = "needs OXITUNE_REGISTRY_DIR"]
    fn rehearsal_registry_directory_verifies() {
        let dir = std::path::PathBuf::from(std::env::var("OXITUNE_REGISTRY_DIR").expect("OXITUNE_REGISTRY_DIR"));
        let read = |f: &str| std::fs::read(dir.join(f)).unwrap();
        let text = |f: &str| String::from_utf8(read(f)).unwrap();
        let index = verify_index(&read("index.json"), &text("index.json.minisig"), Some(&read("index.json.slhdsa")), &text("key.txt")).unwrap();
        println!("registry: sequence {:?}, {} plugins verify", index.sequence, index.plugins.len());
    }

    #[test]
    fn test_signed_index_verifies_with_the_registry_key() {
        let index = verify_index(&fixture("index.json"), &String::from_utf8(fixture("index.json.minisig")).unwrap(), None, &key()).unwrap();
        assert_eq!(index.plugins.len(), 1);
        let entry = &index.plugins[0];
        assert_eq!(entry.id, "app.oxitune.example-theme");
        // The key file's bare `RW…` line works too.
        let bare = key().lines().nth(1).unwrap().to_string();
        assert!(verify_index(&fixture("index.json"), &String::from_utf8(fixture("index.json.minisig")).unwrap(), None, &bare).is_ok());
    }

    #[test]
    fn test_tampered_index_or_other_key_is_refused() {
        let sig = String::from_utf8(fixture("index.json.minisig")).unwrap();
        let mut index = fixture("index.json");
        let pos = index.iter().position(|b| *b == b'1').unwrap();
        index[pos] = b'2';
        assert_eq!(verify_index(&index, &sig, None, &key()).unwrap_err(), "plugins.error.badSignature");
        let other = "RWQf6LRCGA9i53mlYecO4IzT51TGPpvWucNSCh1CBM0QTaLn73Y7GFO3";
        assert!(verify_index(&fixture("index.json"), &sig, None, other).is_err());
        assert_eq!(verify_index(&fixture("index.json"), "garbage", None, &key()).unwrap_err(), "plugins.error.badSignature");
        assert_eq!(verify_index(&fixture("index.json"), &sig, None, "not a key").unwrap_err(), "plugins.error.badKey");
    }

    #[test]
    fn test_archive_must_match_the_signed_checksum() {
        let sig = String::from_utf8(fixture("index.json.minisig")).unwrap();
        let index = verify_index(&fixture("index.json"), &sig, None, &key()).unwrap();
        let archive = fixture("app.oxitune.example-theme-1.0.0.tar.gz");
        assert!(check_archive(&archive, &index.plugins[0]).is_ok());
        let mut changed = archive.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert_eq!(check_archive(&changed, &index.plugins[0]).unwrap_err(), "plugins.error.badChecksum");
    }

    /// A configured post-quantum key makes its signature mandatory: no
    /// falling back to the minisign signature alone.
    #[test]
    fn test_pq_key_requires_the_pq_signature() {
        let sig = String::from_utf8(fixture("index.json.minisig")).unwrap();
        let pq_key = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pqc/slh.pub")).unwrap();
        let both = format!("{}\n{}", key().trim(), pq_key.trim());
        let index = fixture("index.json");
        let refused = Err("plugins.error.badSignature".to_string());
        assert_eq!(verify_index(&index, &sig, None, &both), refused);
        assert_eq!(verify_index(&index, &sig, Some(&[0; 29792]), &both), refused);
        // A real SLH-DSA signature, but over another file.
        let other = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pqc/message.txt.slhdsa")).unwrap();
        assert_eq!(verify_index(&index, &sig, Some(&other), &both), refused);
        let bad_key = format!("{} slh-dsa-sha2-256s:AAAA", key().lines().nth(1).unwrap());
        assert_eq!(verify_index(&index, &sig, None, &bad_key), Err("plugins.error.badKey".to_string()));
    }

    #[test]
    fn test_registries_must_be_https_with_a_real_key() {
        let good = Registry { url: "https://example.com/index.json".into(), public_key: key(), name: String::new(), allow_classical: false, official: false };
        assert!(validate_registry(&good).is_ok());
        assert!(validate_registry(&Registry { url: "http://example.com/index.json".into(), ..good.clone() }).is_err());
        assert!(validate_registry(&Registry { public_key: "nope".into(), ..good }).is_err());
    }

    #[test]
    fn test_a_stale_or_unversioned_index_is_refused() {
        let index = |sequence, expires| RegistryIndex { format: 1, name: String::new(), sequence, expires, plugins: vec![] };
        assert!(check_freshness(&index(Some(1), Some(100)), true, 99).is_ok());
        // Freeze: expired, whether or not the registry has a PQ key.
        assert!(check_freshness(&index(Some(1), Some(100)), true, 100).is_err());
        assert!(check_freshness(&index(None, Some(100)), false, 100).is_err());
        // With a PQ key both fields are required.
        assert!(check_freshness(&index(None, Some(100)), true, 0).is_err());
        assert!(check_freshness(&index(Some(1), None), true, 0).is_err());
        assert!(check_freshness(&index(None, None), false, 0).is_ok());
    }

    #[test]
    fn test_the_official_registry_needs_its_pq_key_to_install() {
        let minisign_only = Registry { public_key: OFFICIAL_KEY.into(), ..official() };
        assert_eq!(install_allowed(&minisign_only), Err("plugins.error.noProductionKey".into()));
        // A registry the user added is their own trust decision.
        assert!(install_allowed(&Registry { official: false, ..minisign_only }).is_ok());
    }

    #[test]
    fn test_a_users_registry_needs_a_pq_key_unless_the_user_makes_an_exception() {
        let classical = Registry { url: "https://example.com/index.json".into(), public_key: key(), name: String::new(), allow_classical: false, official: false };
        assert_eq!(require_pq(&classical).unwrap_err(), "plugins.error.pqRequired");
        assert!(require_pq(&Registry { allow_classical: true, ..classical.clone() }).is_ok());
        let pq = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/pqc/slh.pub")).unwrap();
        let hybrid = format!("{} {}", key().trim().lines().last().unwrap(), pq.trim());
        assert!(require_pq(&Registry { public_key: hybrid, ..classical }).is_ok());
        // Entries stored by 0.4.x carry no exception.
        let stored: Registry = serde_json::from_str(r#"{"url":"https://example.com/index.json","public_key":"RWx"}"#).unwrap();
        assert!(!stored.allow_classical);
    }

    #[test]
    fn test_a_pinned_key_can_only_be_strengthened_in_place() {
        let (a, b) = ("slh-dsa-sha2-256s:AAAA", "slh-dsa-sha2-256s:BBBB");
        assert!(keeps_pinned_key("RWx", "RWx"));
        assert!(keeps_pinned_key("RWx", &format!("RWx {a}")), "gains a PQ key");
        assert!(keeps_pinned_key(&format!("RWx {a}"), &format!("RWx {a} {b}")), "rotation announced");
        assert!(keeps_pinned_key("untrusted comment: k\nRWx", "RWx"));
        assert!(!keeps_pinned_key(&format!("RWx {a}"), "RWx"), "PQ dropped");
        assert!(!keeps_pinned_key(&format!("RWx {a}"), &format!("RWx {b}")), "PQ swapped");
        assert!(!keeps_pinned_key("RWx", "RWy"));
    }
}
