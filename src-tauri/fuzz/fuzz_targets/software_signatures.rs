//! What an update or registry server controls: publisher key text, signature
//! files and the update manifest.
#![no_main]
#![allow(dead_code, unused_imports)]

#[path = "../../src/crypto/mod.rs"]
mod crypto;

use crypto::{release, software};
use libfuzzer_sys::fuzz_target;

const KEY: &str = include_str!("../../tests/fixtures/pqc/release.pub");

fuzz_target!(|data: &[u8]| {
    let key = software::PqKey::parse(KEY.trim());
    if let Some(key) = &key {
        assert!(!key.verify(b"fuzz", data, software::UPDATE_CONTEXT));
    }
    let Ok(text) = std::str::from_utf8(data) else { return };
    if let Some(floor) = release::Floor::parse(text) {
        assert_eq!(release::Floor::parse(&floor.to_text()), Some(floor));
    }
    let (minisign, pq) = software::split_keys(text);
    let _ = software::minisign_key(&minisign);
    for key in &pq {
        let _ = software::PqKey::parse(key);
    }
    let _ = software::verify_minisign(data, text, text);
    if let Ok(manifest) = serde_json::from_str(text) {
        let url = format!("https://example.com/{}", text.get(..20).unwrap_or(text));
        let _ = release::verify_release(&[KEY.trim()], &manifest, "9.1.0", "linux-x86_64", &url, 1_800_000_000);
    }
});
