use crate::crypto::release::{check_artifact, is_newer, unix_now, verify_release, Artifact};
use crate::crypto::{software, tls};
use serde::Serialize;
use tauri::{AppHandle, Manager};
use tauri_plugin_updater::{Update, Updater, UpdaterExt};

/// The updater with Oxitune's TLS policy: manifest and installers come from
/// GitHub Pages, which does post-quantum key exchange.
fn updater(app: &AppHandle) -> Result<Updater, String> {
    app.updater_builder()
        .configure_client(|client| client.use_preconfigured_tls(tls::https_config(tls::Policy::PqRequired)))
        // Newer or not is decided from the signed version, in `verified_update`.
        .version_comparator(|_, _| true)
        .build()
        .map_err(|e| e.to_string())
}

/// Highest release version seen, so a later answer can't offer an older one.
const FLOOR_FILE: &str = "update_floor";

/// The newest update, verified up to (not including) its bytes.
async fn verified_update(app: &AppHandle) -> Result<Option<(Update, Artifact)>, String> {
    if software::UPDATE_PQ_KEYS.is_empty() {
        return Err("This build has no post-quantum update key; download new versions by hand".into());
    }
    // Every answer is looked at, newer or not: an expired or unsigned one
    // must be an error, not "up to date".
    let Some(update) = updater(app)?.check().await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let platform = format!("{}-{}", update.target, std::env::consts::ARCH);
    let release = verify_release(
        software::UPDATE_PQ_KEYS,
        &update.raw_json,
        &update.version,
        &platform,
        update.download_url.as_str(),
        unix_now(),
    )?;
    let current = semver::Version::parse(&update.current_version).map_err(|e| e.to_string())?;
    let floor_path = app.path().app_data_dir().map_err(|e| e.to_string())?.join(FLOOR_FILE);
    let floor = std::fs::read_to_string(&floor_path).ok().and_then(|s| semver::Version::parse(s.trim()).ok());
    let newer = is_newer(&release.version, &current, floor.as_ref())?;
    if floor.is_none_or(|f| release.version > f) {
        if let Err(e) = crate::secure_fs::write_private(&floor_path, release.version.to_string().as_bytes()) {
            log::warn!("[Oxitune] couldn't remember the newest release: {e}");
        }
    }
    Ok(newer.then_some((update, release.artifact)))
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
    Ok(verified_update(app).await?.map(|(u, _)| UpdateInfo {
        version: u.version.clone(),
        current_version: u.current_version.clone(),
        body: u.body.clone(),
        date: u.date.map(|d| d.to_string()),
    }))
}

/// Downloads and installs the latest available update, then restarts the app.
/// No-ops with an error if no update is currently available.
pub async fn install_update(app: &AppHandle) -> Result<(), String> {
    let (update, artifact) = verified_update(app).await?.ok_or_else(|| "No update is available".to_string())?;

    // `download` checks the minisign signature. It has no size limit of its
    // own, so stop it once it passes the signed size.
    let (too_big, mut stop) = tokio::sync::oneshot::channel();
    let (mut too_big, mut received, limit) = (Some(too_big), 0u64, artifact.size);
    let download = update.download(
        move |chunk_len, _total_len| {
            received += chunk_len as u64;
            if received > limit {
                if let Some(stop) = too_big.take() {
                    let _ = stop.send(());
                }
            }
        },
        || {},
    );
    let bytes = tokio::select! {
        biased;
        Ok(()) = &mut stop => return Err("Update refused: the download is larger than the signed file".into()),
        bytes = download => bytes.map_err(|e| e.to_string())?,
    };
    // The same buffer is checked and installed.
    check_artifact(&artifact, &bytes)?;
    update.install(bytes).map_err(|e| e.to_string())?;

    app.request_restart();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The webview must not reach the updater plugin's own commands, which
    /// skip the checks above.
    #[test]
    fn test_updater_plugin_is_not_exposed_to_the_webview() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("capabilities");
        for file in std::fs::read_dir(dir).unwrap() {
            let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
            assert!(!text.contains("updater:"));
        }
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
