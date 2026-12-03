use crate::crypto::release::{check_artifact, is_newer, unix_now, verify_release, Artifact, Floor};
use crate::crypto::{software, tls};
use serde::Serialize;
use std::path::Path;
use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_updater::{Update, UpdaterBuilder, UpdaterExt};

/// The updater with Oxitune's TLS policy: manifest and installers come from
/// GitHub Pages, which does post-quantum key exchange.
fn updater_builder<R: Runtime>(app: &AppHandle<R>) -> UpdaterBuilder {
    app.updater_builder()
        .configure_client(|client| client.use_preconfigured_tls(tls::https_config(tls::Policy::PqRequired)))
        // Newer or not is decided from the signed version, in `verify_offered`.
        .version_comparator(|_, _| true)
}

/// Newest release information seen, so a later answer can't offer older.
const FLOOR_FILE: &str = "update_floor";

/// Checks the offered update against its signed release information and what
/// was seen before. `Some` is what to download; `None`: up to date.
fn verify_offered(keys: &[&str], update: &Update, floor_path: &Path, clock: u64) -> Result<Option<Artifact>, String> {
    let floor = std::fs::read_to_string(floor_path).ok().and_then(|s| Floor::parse(&s));
    let platform = format!("{}-{}", update.target, std::env::consts::ARCH);
    let release = verify_release(
        keys,
        &update.raw_json,
        &update.version,
        &platform,
        update.download_url.as_str(),
        Floor::time(floor.as_ref(), clock),
    )?;
    let current = semver::Version::parse(&update.current_version).map_err(|e| e.to_string())?;
    let newer = is_newer(&release, &current, floor.as_ref())?;
    let raised = Floor::raised(floor.as_ref(), &release);
    if floor.as_ref() != Some(&raised) {
        if let Err(e) = crate::secure_fs::write_private(floor_path, raised.to_text().as_bytes()) {
            log::warn!("[Oxitune] couldn't remember the newest release: {e}");
        }
    }
    Ok(newer.then_some(release.artifact))
}

/// The newest update, verified up to (not including) its bytes.
async fn verified_update(app: &AppHandle) -> Result<Option<(Update, Artifact)>, String> {
    if software::UPDATE_PQ_KEYS.is_empty() {
        return Err("This build has no post-quantum update key; download new versions by hand".into());
    }
    // Every answer is looked at, newer or not: an expired or unsigned one
    // must be an error, not "up to date".
    let updater = updater_builder(app).build().map_err(|e| e.to_string())?;
    let Some(update) = updater.check().await.map_err(|e| e.to_string())? else {
        return Ok(None);
    };
    let floor_path = app.path().app_data_dir().map_err(|e| e.to_string())?.join(FLOOR_FILE);
    let artifact = verify_offered(software::UPDATE_PQ_KEYS, &update, &floor_path, unix_now())?;
    Ok(artifact.map(|artifact| (update, artifact)))
}

/// Downloads the update and returns the bytes only if both signatures hold.
async fn download_verified(update: &Update, artifact: &Artifact) -> Result<Vec<u8>, String> {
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
    check_artifact(artifact, &bytes)?;
    Ok(bytes)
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

    // The same buffer is checked and installed.
    let bytes = download_verified(&update, &artifact).await?;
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

    /// Check → signed release → download → both signatures, against a local
    /// server and the real updater plugin. Everything short of `install`.
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    mod end_to_end {
        use super::super::*;
        use base64::{engine::general_purpose::STANDARD, Engine};

        fn fixture(name: &str) -> Vec<u8> {
            std::fs::read(format!("{}/tests/fixtures/pqc/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
        }

        /// Serves a manifest offering the signed 9.1.0 and `body` as its file.
        async fn serve(signature_of: &str, body: Vec<u8>) -> (String, serde_json::Value) {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let mut manifest: serde_json::Value = serde_json::from_slice(&fixture("latest.json")).unwrap();
            manifest["platforms"] = serde_json::json!({ "linux-x86_64": {
                "url": format!("{base}/artifact.bin"),
                "signature": STANDARD.encode(fixture(signature_of)),
            }});
            let json = manifest.to_string();
            let app = axum::Router::new()
                .route("/latest.json", axum::routing::get(move || async move { json }))
                .route("/artifact.bin", axum::routing::get(move || async move { body }));
            tokio::spawn(async move { axum::serve(listener, app).await });
            (base, manifest)
        }

        async fn offered(base: &str) -> Update {
            let mut context = tauri::test::mock_context(tauri::test::noop_assets());
            context.config_mut().plugins.0.insert(
                "updater".into(),
                serde_json::json!({ "pubkey": STANDARD.encode(fixture("minisign.pub")), "endpoints": [], "dangerousInsecureTransportProtocol": true }),
            );
            context.package_info_mut().version = semver::Version::new(9, 0, 0);
            let app = tauri::test::mock_builder()
                .plugin(tauri_plugin_updater::Builder::new().build())
                .build(context)
                .unwrap();
            let url = format!("{base}/latest.json").parse().unwrap();
            let updater = updater_builder(app.handle()).endpoints(vec![url]).unwrap().build().unwrap();
            updater.check().await.unwrap().expect("an update is offered")
        }

        fn key() -> String {
            String::from_utf8(fixture("release.pub")).unwrap()
        }

        fn issued(manifest: &serde_json::Value) -> u64 {
            let text: serde_json::Value = serde_json::from_str(manifest["release"].as_str().unwrap()).unwrap();
            text["issued"].as_u64().unwrap()
        }

        /// What the app does before `install`.
        async fn fetch(signature_of: &str, body: Vec<u8>) -> Result<Vec<u8>, String> {
            let (base, manifest) = serve(signature_of, body).await;
            let update = offered(&base).await;
            let dir = tempfile::tempdir().unwrap();
            let floor = dir.path().join(FLOOR_FILE);
            let artifact = verify_offered(&[&key()], &update, &floor, issued(&manifest))?.expect("newer");
            download_verified(&update, &artifact).await
        }

        #[tokio::test]
        async fn test_only_the_signed_file_gets_as_far_as_install() {
            let good = fixture("artifact.bin");
            assert_eq!(fetch("artifact.bin.minisig", good.clone()).await.unwrap(), good);

            let mut changed = good.clone();
            changed[0] ^= 1;
            assert!(fetch("artifact.bin.minisig", changed).await.is_err(), "modified");

            // Another build the same minisign key really signed: Ed25519
            // accepts it, the post-quantum release information doesn't.
            let mixed = fetch("other.bin.minisig", fixture("other.bin")).await.unwrap_err();
            assert!(mixed.contains("not the signed file"), "{mixed}");

            let mut huge = good.clone();
            huge.resize(4 << 20, 0);
            let huge = fetch("artifact.bin.minisig", huge).await.unwrap_err();
            assert!(huge.contains("larger than the signed file"), "{huge}");
        }

        #[tokio::test]
        async fn test_expired_and_replayed_information_never_reaches_download() {
            let (base, manifest) = serve("artifact.bin.minisig", fixture("artifact.bin")).await;
            let update = offered(&base).await;
            let dir = tempfile::tempdir().unwrap();
            let floor = dir.path().join(FLOOR_FILE);
            let now = issued(&manifest);
            let refused = |r: Result<Option<Artifact>, String>| r.unwrap_err();

            assert!(verify_offered(&[], &update, &floor, now).is_err(), "no production key");
            assert!(refused(verify_offered(&[&key()], &update, &floor, now + 181 * 86400)).contains("expired"));
            assert!(!floor.exists(), "a refused answer moves nothing");

            assert!(verify_offered(&[&key()], &update, &floor, now).unwrap().is_some());
            let seen = Floor::parse(&std::fs::read_to_string(&floor).unwrap()).unwrap();
            assert_eq!((seen.version.to_string(), seen.issued), ("9.1.0".to_string(), now));

            std::fs::write(&floor, Floor { issued: now + 1, ..seen.clone() }.to_text()).unwrap();
            assert!(refused(verify_offered(&[&key()], &update, &floor, now)).contains("older release information"));
            std::fs::write(&floor, Floor { version: semver::Version::new(9, 2, 0), ..seen }.to_text()).unwrap();
            assert!(refused(verify_offered(&[&key()], &update, &floor, now)).contains("older than a release"));
        }
    }
}
