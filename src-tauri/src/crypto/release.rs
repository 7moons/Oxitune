//! The signed description of an app release: what the SLH-DSA signature in
//! the update manifest covers, and the checks against rollback, freeze and
//! mix-and-match. The updater (`updater.rs`) applies them.

use super::software::{self, PqKey};
use super::hash;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Deserialize;

/// Clock difference tolerated on a release's `issued` time.
const MAX_ISSUE_SKEW_SECS: u64 = 24 * 3600;
/// A release document can't be made to live (and so be replayable) longer.
const MAX_RELEASE_LIFETIME_SECS: u64 = 400 * 24 * 3600;
pub(crate) fn unix_now() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// What the SLH-DSA signature covers: the manifest's `release` string, made
/// by `scripts/pq-sign.sh release`. It ties the version, every platform's file
/// name, size and hash, and an expiry together, so none of them can be mixed
/// with another release's.
#[derive(Deserialize)]
struct Release {
    format: u32,
    product: String,
    version: String,
    issued: u64,
    expires: u64,
    platforms: std::collections::HashMap<String, Artifact>,
}

#[derive(Deserialize, Debug)]
pub(crate) struct Artifact {
    file: String,
    sha384: String,
    pub(crate) size: u64,
}

pub(crate) struct SignedRelease {
    pub(crate) version: semver::Version,
    /// When this information was signed.
    pub(crate) issued: u64,
    /// The entry for the file the updater would download.
    pub(crate) artifact: Artifact,
}

/// Verifies the manifest's signed release against what the updater is about
/// to do: `version` it announced, `platform` it runs on (`<os>-<arch>`) and
/// the `url` it would download. Anything missing or different is an error.
pub(crate) fn verify_release(
    keys: &[&str],
    manifest: &serde_json::Value,
    version: &str,
    platform: &str,
    url: &str,
    now: u64,
) -> Result<SignedRelease, String> {
    let refused = |why: &str| format!("Update refused: {why}");
    if keys.is_empty() {
        return Err(refused("this build has no post-quantum update key; download new versions by hand"));
    }
    let text = manifest["release"].as_str().ok_or_else(|| refused("no signed release information"))?;
    let signature = manifest["release_signature"]
        .as_str()
        .and_then(|s| STANDARD.decode(s).ok())
        .ok_or_else(|| refused("no post-quantum signature"))?;
    let signed = keys
        .iter()
        .filter_map(|k| PqKey::parse(k))
        .any(|k| k.verify(text.as_bytes(), &signature, software::UPDATE_CONTEXT));
    if !signed {
        return Err(refused("wrong post-quantum signature"));
    }
    let mut release: Release = serde_json::from_str(text).map_err(|_| refused("unreadable release information"))?;
    if release.format != 1 || release.product != "oxitune" {
        return Err(refused("unknown release format"));
    }
    if release.issued > now + MAX_ISSUE_SKEW_SECS || release.expires.saturating_sub(release.issued) > MAX_RELEASE_LIFETIME_SECS {
        return Err(refused("implausible release dates (check the clock)"));
    }
    if release.expires <= now {
        return Err(refused("the release information has expired"));
    }
    let signed_version = semver::Version::parse(&release.version).map_err(|_| refused("bad version"))?;
    if semver::Version::parse(version).ok().as_ref() != Some(&signed_version) {
        return Err(refused("version differs from the signed one"));
    }
    let file = url.rsplit('/').next().unwrap_or_default();
    let key = release
        .platforms
        .iter()
        .find(|(key, a)| a.file == file && (key.as_str() == platform || key.starts_with(&format!("{platform}-"))))
        .map(|(key, _)| key.clone())
        .ok_or_else(|| refused("the file is not part of this release for this system"))?;
    let artifact = release.platforms.remove(&key).ok_or_else(|| refused("no file"))?;
    Ok(SignedRelease { version: signed_version, issued: release.issued, artifact })
}

/// The bytes about to be installed are the ones the release names.
pub(crate) fn check_artifact(artifact: &Artifact, bytes: &[u8]) -> Result<(), String> {
    let matches = bytes.len() as u64 == artifact.size && hash::to_hex(&hash::sha384(&[bytes])) == artifact.sha384;
    matches.then_some(()).ok_or_else(|| "Update refused: the download is not the signed file".into())
}

/// The newest signed release information seen so far: the highest version
/// and the latest signing time (the two only move up).
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Floor {
    pub(crate) version: semver::Version,
    pub(crate) issued: u64,
}

impl Floor {
    /// `"<version> <issued>"`; 0.5 development builds wrote the version only.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let version = semver::Version::parse(words.next()?).ok()?;
        let issued = words.next().and_then(|w| w.parse().ok()).unwrap_or(0);
        Some(Self { version, issued })
    }

    pub(crate) fn to_text(&self) -> String {
        format!("{} {}", self.version, self.issued)
    }

    pub(crate) fn raised(floor: Option<&Floor>, release: &SignedRelease) -> Floor {
        match floor {
            Some(f) => Floor { version: f.version.clone().max(release.version.clone()), issued: f.issued.max(release.issued) },
            None => Floor { version: release.version.clone(), issued: release.issued },
        }
    }

    /// The time to judge expiry by: a clock set back before something that
    /// was already seen signed can't bring expired information back.
    pub(crate) fn time(floor: Option<&Floor>, clock: u64) -> u64 {
        clock.max(floor.map_or(0, |f| f.issued))
    }
}

/// Whether `release` is an upgrade; refuses one older than `floor`, and an
/// earlier signing of a release no newer than the floor (a replay).
pub(crate) fn is_newer(release: &SignedRelease, current: &semver::Version, floor: Option<&Floor>) -> Result<bool, String> {
    if let Some(f) = floor {
        if release.version < f.version && f.version > *current {
            return Err("Update refused: older than a release already seen".into());
        }
        if release.version <= f.version && release.issued < f.issued {
            return Err("Update refused: older release information than already seen".into());
        }
    }
    Ok(release.version > *current)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/fixtures/pqc/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// `release.json` and its signature were made by `scripts/pq-sign.sh
    /// release` (OpenSSL) over `artifact.bin`, version 9.1.0.
    const URL: &str = "https://example.com/updates/v9.1.0/artifact.bin";
    const PLATFORM: &str = "linux-x86_64";

    fn manifest() -> serde_json::Value {
        serde_json::from_slice(&fixture("latest.json")).unwrap()
    }

    fn release_key() -> String {
        String::from_utf8(fixture("release.pub")).unwrap()
    }

    fn issued() -> u64 {
        let text = manifest()["release"].as_str().unwrap().to_string();
        serde_json::from_str::<Release>(&text).unwrap().issued
    }

    fn check(manifest: &serde_json::Value, version: &str, platform: &str, url: &str, now: u64) -> Result<SignedRelease, String> {
        verify_release(&[&release_key()], manifest, version, platform, url, now)
    }

    /// What `scripts/release-rehearsal.sh` produced, checked as the app would.
    #[test]
    #[ignore = "run by scripts/release-rehearsal.sh"]
    fn rehearsal_release_directory_verifies() {
        let dir = std::path::PathBuf::from(std::env::var("OXITUNE_REHEARSAL_DIR").expect("OXITUNE_REHEARSAL_DIR"));
        let text = |f: &str| std::fs::read_to_string(dir.join(f)).unwrap();
        let manifest: serde_json::Value = serde_json::from_str(&text("latest.json")).unwrap();
        let (key, minisign) = (text("update.pub"), text("minisign.pub"));
        let version = manifest["version"].as_str().unwrap();
        for (platform, entry) in manifest["platforms"].as_object().unwrap() {
            let url = entry["url"].as_str().unwrap();
            let release = verify_release(&[key.trim()], &manifest, version, platform, url, unix_now()).unwrap();
            let data = std::fs::read(dir.join(url.rsplit('/').next().unwrap())).unwrap();
            check_artifact(&release.artifact, &data).unwrap();
            let signature = STANDARD.decode(entry["signature"].as_str().unwrap()).unwrap();
            assert!(software::verify_minisign(&data, &String::from_utf8(signature).unwrap(), &minisign));
            println!("{platform}: version {version} verifies");
        }
    }

    #[test]
    fn test_a_signed_release_names_the_exact_bytes() {
        let release = check(&manifest(), "9.1.0", PLATFORM, URL, issued()).unwrap();
        assert_eq!(release.version, semver::Version::new(9, 1, 0));
        let bytes = fixture("artifact.bin");
        assert!(check_artifact(&release.artifact, &bytes).is_ok());
        assert!(check_artifact(&release.artifact, &bytes[1..]).is_err());
        let mut changed = bytes.clone();
        changed[0] ^= 1;
        assert!(check_artifact(&release.artifact, &changed).is_err());
    }

    #[test]
    fn test_missing_or_wrong_post_quantum_signature_is_refused() {
        let now = issued();
        assert!(verify_release(&[], &manifest(), "9.1.0", PLATFORM, URL, now).is_err(), "no production key");
        let other = String::from_utf8(fixture("slh.pub")).unwrap();
        assert!(verify_release(&[&other], &manifest(), "9.1.0", PLATFORM, URL, now).is_err(), "other key");
        assert!(verify_release(&["nonsense"], &manifest(), "9.1.0", PLATFORM, URL, now).is_err());
        assert!(verify_release(&[&other, &release_key()], &manifest(), "9.1.0", PLATFORM, URL, now).is_ok(), "rotation");
        for field in ["release", "release_signature"] {
            let mut m = manifest();
            m.as_object_mut().unwrap().remove(field);
            assert!(check(&m, "9.1.0", PLATFORM, URL, now).is_err(), "missing {field}");
        }
        let mut m = manifest();
        m["release"] = m["release"].as_str().unwrap().replace("9.1.0", "9.9.0").into();
        assert!(check(&m, "9.9.0", PLATFORM, URL, now).is_err(), "edited");
        let mut m = manifest();
        m["release_signature"] = STANDARD.encode(fixture("message.txt.slhdsa")).into();
        assert!(check(&m, "9.1.0", PLATFORM, URL, now).is_err(), "signature for something else");
    }

    #[test]
    fn test_rollback_freeze_and_mix_and_match_are_refused() {
        let now = issued();
        assert!(check(&manifest(), "9.2.0", PLATFORM, URL, now).is_err(), "old release announced as newer");
        assert!(check(&manifest(), "9.1.0", "windows-x86_64", URL, now).is_err(), "other system's file");
        assert!(check(&manifest(), "9.1.0", PLATFORM, "https://example.com/other.bin", now).is_err());
        assert!(check(&manifest(), "9.1.0", PLATFORM, URL, now + MAX_RELEASE_LIFETIME_SECS).is_err(), "expired");
        assert!(check(&manifest(), "9.1.0", PLATFORM, URL, now - 2 * MAX_ISSUE_SKEW_SECS).is_err(), "from the future");

        let v = |s: &str| semver::Version::parse(s).unwrap();
        let signed = |version: &str, issued: u64| {
            let mut r = check(&manifest(), "9.1.0", PLATFORM, URL, now).unwrap();
            (r.version, r.issued) = (v(version), issued);
            r
        };
        let floor = |version: &str, issued| Floor { version: v(version), issued };
        let newer = |r: SignedRelease, current: &str, f: Option<Floor>| is_newer(&r, &v(current), f.as_ref());
        assert!(newer(signed("1.2.0", 100), "1.1.0", None).unwrap());
        assert!(!newer(signed("1.1.0", 100), "1.1.0", Some(floor("1.1.0", 100))).unwrap());
        assert!(!newer(signed("1.0.0", 100), "1.1.0", None).unwrap(), "downgrade");
        assert!(newer(signed("1.2.0", 100), "1.1.0", Some(floor("1.3.0", 100))).is_err(), "older than one seen");
        assert!(!newer(signed("1.3.0", 100), "1.4.0", Some(floor("1.3.0", 100))).unwrap(), "installed by hand past the floor");
        assert!(newer(signed("1.2.0", 99), "1.1.0", Some(floor("1.2.0", 100))).is_err(), "earlier signing replayed");
        assert!(newer(signed("1.2.0", 101), "1.1.0", Some(floor("1.2.0", 100))).unwrap(), "re-signed with a later expiry");
        assert!(newer(signed("1.3.0", 99), "1.1.0", Some(floor("1.2.0", 100))).unwrap(), "a newer version is not a replay");
    }

    #[test]
    fn test_the_floor_only_rises_and_outlasts_a_clock_set_back() {
        let release = check(&manifest(), "9.1.0", PLATFORM, URL, issued()).unwrap();
        let first = Floor::raised(None, &release);
        assert_eq!(Floor::parse(&first.to_text()), Some(first.clone()));
        assert_eq!(Floor::parse("9.0.0"), Some(Floor { version: semver::Version::new(9, 0, 0), issued: 0 }));
        assert_eq!(Floor::parse("junk"), None);
        let higher = Floor { version: semver::Version::new(10, 0, 0), issued: first.issued + 1000 };
        assert_eq!(Floor::raised(Some(&higher), &release), higher);

        // The clock says a year ago; something signed since has been seen.
        let long_after = Floor { version: first.version.clone(), issued: release.issued + MAX_RELEASE_LIFETIME_SECS };
        let clock = release.issued;
        assert!(check(&manifest(), "9.1.0", PLATFORM, URL, clock).is_ok());
        assert!(check(&manifest(), "9.1.0", PLATFORM, URL, Floor::time(Some(&long_after), clock)).is_err());
    }
}
