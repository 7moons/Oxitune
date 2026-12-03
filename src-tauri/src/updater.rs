use crate::crypto::software::{self, PqKey};
use crate::crypto::tls;
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use tauri::AppHandle;
use tauri_plugin_updater::{Updater, UpdaterExt};

/// The updater with Oxitune's TLS policy: manifest and installers come from
/// GitHub Pages, which does post-quantum key exchange.
fn updater(app: &AppHandle) -> Result<Updater, String> {
    app.updater_builder()
        .configure_client(|client| client.use_preconfigured_tls(tls::https_config(tls::Policy::PqRequired)))
        .build()
        .map_err(|e| e.to_string())
}

/// The second, post-quantum check of a downloaded installer: the
/// `slhdsa_signature` of the manifest entry that points at `url`. With no key
/// configured there is nothing to check (the documented exception in
/// `crypto/software.rs`); with one, a missing signature is a failure.
fn check_pq_signature(key: Option<&str>, manifest: &serde_json::Value, url: &str, bytes: &[u8]) -> Result<(), String> {
    let Some(key) = key else {
        return Ok(());
    };
    let refused = || "The update's post-quantum signature is missing or wrong".to_string();
    let key = PqKey::parse(key).ok_or_else(refused)?;
    let signature = manifest["platforms"]
        .as_object()
        .and_then(|platforms| platforms.values().find(|p| p["url"].as_str() == Some(url)))
        .or(Some(manifest))
        .and_then(|entry| entry["slhdsa_signature"].as_str())
        .and_then(|s| STANDARD.decode(s).ok())
        .ok_or_else(refused)?;
    key.verify(bytes, &signature, software::UPDATE_CONTEXT).then_some(()).ok_or_else(refused)
}

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct UpdateInfo {
    pub version: String,
    pub current_version: String,
    pub body: Option<String>,
    pub date: Option<String>,
}

/// Checks the configured update endpoint for a newer signed release.
/// Returns `None` when the running version is already current.
pub async fn check_for_update(app: &AppHandle) -> Result<Option<UpdateInfo>, String> {
    let update = updater(app)?.check().await.map_err(|e| e.to_string())?;

    Ok(update.map(|u| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        body: u.body.clone(),
        date: u.date.map(|d| d.to_string()),
    }))
}

/// Downloads and installs the latest available update, then restarts the app.
/// No-ops with an error if no update is currently available.
pub async fn install_update(app: &AppHandle) -> Result<(), String> {
    let update = updater(app)?
        .check()
        .await
        .map_err(|e| e.to_string())?
        .ok_or_else(|| "No update is available".to_string())?;

    // `download` checks the minisign signature.
    let bytes = update.download(|_chunk_len, _total_len| {}, || {}).await.map_err(|e| e.to_string())?;
    check_pq_signature(software::UPDATE_PQ_KEY, &update.raw_json, update.download_url.as_str(), &bytes)?;
    update.install(bytes).map_err(|e| e.to_string())?;

    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/fixtures/pqc/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn test_configured_pq_key_makes_the_signature_mandatory() {
        let key = String::from_utf8(fixture("slh.pub")).unwrap();
        let url = "https://example.com/app.AppImage";
        let bytes = fixture("message.txt");
        // Signed for the registry, so it must not pass as an update.
        let wrong_purpose = STANDARD.encode(fixture("message.txt.slhdsa"));
        let manifest = serde_json::json!({ "platforms": { "linux-x86_64": { "url": url, "slhdsa_signature": wrong_purpose } } });
        assert!(check_pq_signature(None, &manifest, url, &bytes).is_ok(), "no key: minisign only");
        assert!(check_pq_signature(Some(&key), &manifest, url, &bytes).is_err());
        assert!(check_pq_signature(Some(&key), &serde_json::json!({}), url, &bytes).is_err(), "missing");
        assert!(check_pq_signature(Some("nonsense"), &manifest, url, &bytes).is_err());
        let signed = serde_json::json!({ "slhdsa_signature": STANDARD.encode(fixture("update.txt.slhdsa")) });
        let key = String::from_utf8(fixture("update.pub")).unwrap();
        assert!(check_pq_signature(Some(&key), &signed, url, &bytes).is_ok());
        assert!(check_pq_signature(Some(&key), &signed, url, b"tampered").is_err());
    }

    /// Locks the wire contract with `src/ui/settings.ts`'s `UpdateInfo`
    /// interface: a field rename here silently breaks the Settings "update
    /// available" card (it reads `info.version`/`info.body` as plain JS
    /// object keys with no compiler to catch a mismatch on that side).
    #[test]
    fn update_info_serializes_with_the_field_names_settings_ts_expects() {
        let info = UpdateInfo {
            version: "1.2.3".to_string(),
            current_version: "1.0.0".to_string(),
            body: Some("Bug fixes".to_string()),
            date: Some("2026-01-01".to_string()),
        };

        let value = serde_json::to_value(&info).unwrap();
        assert_eq!(value["version"], "1.2.3");
        assert_eq!(value["current_version"], "1.0.0");
        assert_eq!(value["body"], "Bug fixes");
        assert_eq!(value["date"], "2026-01-01");
    }

    #[test]
    fn update_info_serializes_nulls_for_absent_body_and_date() {
        let info = UpdateInfo {
            version: "1.2.3".to_string(),
            current_version: "1.0.0".to_string(),
            body: None,
            date: None,
        };

        let value = serde_json::to_value(&info).unwrap();
        assert!(value["body"].is_null());
        assert!(value["date"].is_null());
    }
}
