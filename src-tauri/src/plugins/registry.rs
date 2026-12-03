//! Plugin registries: an `index.json` signed with minisign (Ed25519) by the
//! registry's own key, listing each plugin's archive URL and SHA-256. A
//! registry that also has an SLH-DSA key (`crypto/software.rs`) signs
//! `index.json.slhdsa` too, and then both signatures are required.
//!
//! Oxitune comes with one registry, the official one (`official()`, its key
//! built in; the user can hide it), and the user can add others (URL +
//! public key). Nothing from a registry is used unless the signature checks
//! out with that key, and no archive is unpacked unless its SHA-256 matches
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

/// The official registry's SLH-DSA key (`slh-dsa-sha2-256s:<base64>`).
///
/// **Documented exception while `None`:** the registry publishes only a
/// minisign signature. Setting it makes `index.json.slhdsa` mandatory.
pub const OFFICIAL_PQ_KEY: Option<&str> = None;

pub fn official() -> Registry {
    let public_key = OFFICIAL_PQ_KEY.map_or_else(|| OFFICIAL_KEY.to_string(), |pq| format!("{OFFICIAL_KEY} {pq}"));
    Registry { url: OFFICIAL_URL.into(), public_key, name: String::new(), official: true }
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
    pub plugins: Vec<IndexEntry>,
}

/// The minisign key and the SLH-DSA key, if the text names one. A malformed
/// post-quantum key is an error, never ignored.
fn keys(text: &str) -> Result<(String, Option<software::PqKey>), String> {
    let bad = || "plugins.error.badKey".to_string();
    let (minisign, pq) = software::split_keys(text);
    software::minisign_key(&minisign).ok_or_else(bad)?;
    let pq = pq.map(|k| software::PqKey::parse(&k).ok_or_else(bad)).transpose()?;
    Ok((minisign, pq))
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
    if let Some(pq) = pq {
        if !pq_signature.is_some_and(|s| pq.verify(index, s, software::REGISTRY_CONTEXT)) {
            return Err(bad());
        }
    }
    let parsed: RegistryIndex = serde_json::from_slice(index).map_err(|_| "plugins.error.badIndex".to_string())?;
    if parsed.format != INDEX_FORMAT {
        return Err("plugins.error.badIndex".into());
    }
    for e in &parsed.plugins {
        let https = url::Url::parse(&e.url).is_ok_and(|u| u.scheme() == "https");
        let hex = e.sha256.len() == 64 && e.sha256.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b));
        if !super::manifest::is_valid_id(&e.id) || !https || !hex || semver::Version::parse(&e.version).is_err() {
            return Err("plugins.error.badIndex".into());
        }
    }
    Ok(parsed)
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
    // The official registry is on GitHub Pages, which does post-quantum TLS;
    // a user's own registry may be anywhere.
    let policy = if reg.official { Policy::PqRequired } else { Policy::ClassicalException };
    let index = get_capped(&reg.url, MAX_INDEX_BYTES, policy).await?;
    let sig = get_capped(&format!("{}.minisig", reg.url), 4096, policy).await?;
    let pq_sig = match keys(&reg.public_key)?.1 {
        Some(_) => Some(get_capped(&format!("{}.slhdsa", reg.url), 64 * 1024, policy).await?),
        None => None,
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
        let good = Registry { url: "https://example.com/index.json".into(), public_key: key(), name: String::new(), official: false };
        assert!(validate_registry(&good).is_ok());
        assert!(validate_registry(&Registry { url: "http://example.com/index.json".into(), ..good.clone() }).is_err());
        assert!(validate_registry(&Registry { public_key: "nope".into(), ..good }).is_err());
    }
}
