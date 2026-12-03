//! Opt-in telemetry: one small event a day to the project's self-hosted Umami
//! (docs/telemetry.md). Off by default; nothing leaves unless the user turns
//! it on.
//!
//! The report has no identifier of any kind: only what [`Report`] lists.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;

/// Caddy publishes Umami's collect endpoint here (7moons.dev repository).
pub const ENDPOINT: &str = "https://oxitune.7moons.dev/_u/api/send";
/// The id of the "Oxitune app" website in Umami. Not a secret: it only says
/// where an event belongs. Empty: nothing is sent.
pub const WEBSITE_ID: &str = "202ad547-3b7c-4b48-8847-76bf9bf41488";

const DAY_FILE: &str = "telemetry_day";
const FIRST_CHECK: Duration = Duration::from_secs(20);
const RECHECK: Duration = Duration::from_secs(6 * 60 * 60);

#[derive(Debug, Clone, Serialize)]
pub struct Report {
    pub version: String,
    pub os: &'static str,
    pub arch: &'static str,
    /// The language of the interface (`en` or `pl`), not the system locale.
    pub language: &'static str,
}

impl Report {
    pub fn current(version: &str) -> Self {
        Self {
            version: version.to_string(),
            os: std::env::consts::OS,
            arch: std::env::consts::ARCH,
            language: match crate::i18n::lang() {
                crate::i18n::Lang::Pl => "pl",
                crate::i18n::Lang::En => "en",
            },
        }
    }
}

/// The request body, in the shape Umami's `/api/send` takes.
pub fn payload(website_id: &str, report: &Report) -> serde_json::Value {
    serde_json::json!({
        "type": "event",
        "payload": {
            "website": website_id,
            "hostname": "oxitune-app",
            "url": "/app",
            "language": report.language,
            "name": "app-start",
            "data": { "version": report.version, "os": report.os, "arch": report.arch },
        }
    })
}

/// A website id is a UUID; anything else counts as not configured.
fn is_website_id(id: &str) -> bool {
    id.len() == 36
        && id.char_indices().all(|(i, c)| match i {
            8 | 13 | 18 | 23 => c == '-',
            _ => c.is_ascii_hexdigit(),
        })
}

pub fn configured() -> bool {
    is_website_id(WEBSITE_ID)
}

/// Whether an event goes out now: the user said yes, there is somewhere to
/// send it over TLS, and none was sent today.
fn should_send(enabled: bool, endpoint: &str, website_id: &str, last_day: Option<u64>, today: u64) -> bool {
    enabled && endpoint.starts_with("https://") && is_website_id(website_id) && last_day != Some(today)
}

fn today() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs() / 86_400).unwrap_or(0)
}

fn read_day(path: &Path) -> Option<u64> {
    std::fs::read_to_string(path).ok()?.trim().parse().ok()
}

async fn send(report: &Report) -> Result<(), String> {
    // Umami drops requests whose user agent looks like a script's.
    let agent = format!("Mozilla/5.0 ({}; {}) Oxitune/{}", report.os, report.arch, report.version);
    let client = crate::crypto::tls::http(crate::crypto::tls::Policy::PqRequired)
        .user_agent(agent)
        // The report goes to this address and nowhere else.
        .redirect(reqwest::redirect::Policy::none())
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| e.to_string())?;
    let response = client.post(ENDPOINT).json(&payload(WEBSITE_ID, report)).send().await.map_err(|e| e.to_string())?;
    if response.status().is_success() {
        Ok(())
    } else {
        Err(format!("HTTP {}", response.status().as_u16()))
    }
}

/// Checks now and then; the setting is read each time, so turning it off
/// takes effect without a restart.
pub fn start(version: String, state: Arc<crate::AppState>) {
    let day_file: Option<PathBuf> = state.config_manager.config_path().parent().map(|d| d.join(DAY_FILE));
    let Some(day_file) = day_file else { return };
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let enabled = state.config_manager.load().telemetry_enabled;
            let day = today();
            if should_send(enabled, ENDPOINT, WEBSITE_ID, read_day(&day_file), day) {
                match send(&Report::current(&version)).await {
                    Ok(()) => {
                        if let Err(e) = std::fs::write(&day_file, day.to_string()) {
                            log::warn!("couldn't note that telemetry was sent: {e}");
                        }
                    }
                    Err(e) => log::info!("telemetry not sent: {e}"),
                }
            }
            tokio::time::sleep(RECHECK).await;
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "0f1e2d3c-4b5a-6978-8a9b-0c1d2e3f4a5b";

    #[test]
    fn test_nothing_is_sent_without_consent_address_or_id() {
        let ok = "https://example.test/send";
        assert!(should_send(true, ok, ID, None, 10));
        assert!(should_send(true, ok, ID, Some(9), 10), "a new day");
        assert!(!should_send(false, ok, ID, None, 10), "not opted in");
        assert!(!should_send(true, "", ID, None, 10));
        assert!(!should_send(true, "http://example.test/send", ID, None, 10), "no plain HTTP");
        assert!(!should_send(true, ok, "", None, 10), "no website id");
        assert!(!should_send(true, ok, "not-an-id", None, 10));
        assert!(!should_send(true, ok, ID, Some(10), 10), "once a day");
    }

    /// Adding a field means changing docs/telemetry.md, the Settings text,
    /// the website and this test.
    #[test]
    fn test_the_payload_carries_exactly_what_is_documented() {
        let report = Report { version: "1.2.3".into(), os: "windows", arch: "x86_64", language: "pl" };
        assert_eq!(
            payload(ID, &report),
            serde_json::json!({
                "type": "event",
                "payload": {
                    "website": ID, "hostname": "oxitune-app", "url": "/app", "language": "pl",
                    "name": "app-start",
                    "data": { "version": "1.2.3", "os": "windows", "arch": "x86_64" }
                }
            })
        );
    }

    #[test]
    fn test_the_default_is_off() {
        assert!(configured(), "the release has somewhere to send to");
        assert!(!crate::config::AppConfig::default().telemetry_enabled);
    }
}
