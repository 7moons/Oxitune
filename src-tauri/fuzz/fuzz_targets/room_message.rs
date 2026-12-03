//! Everything a stranger can send to a room: sealed messages, LAN lines,
//! discovery beacons, a signed plaintext (as a member with the code could
//! send it) and a typed room code.
#![no_main]
#![allow(dead_code, unused_imports)]

#[path = "../../src/crypto/mod.rs"]
mod crypto;
#[path = "../../src/secure_fs.rs"]
mod secure_fs;
#[path = "../../src/sync_crypto.rs"]
mod sync_crypto;
/// Stand-in for the app's message type, which pulls in the whole app.
mod sync_room {
    #[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
    pub enum WireMessage {
        Heartbeat { user_id: String },
    }
}

use libfuzzer_sys::fuzz_target;
use std::sync::{Arc, OnceLock};
use sync_crypto::{Identity, RoomCipher};

fn cipher() -> &'static RoomCipher {
    static CIPHER: OnceLock<RoomCipher> = OnceLock::new();
    CIPHER.get_or_init(|| RoomCipher::new(&format!("OXI-{}", "A".repeat(52)), Arc::new(Identity::generate())))
}

fuzz_target!(|data: &[u8]| {
    let _ = cipher().open_msg(data);
    let _ = cipher().open_beacon(data);
    let _ = cipher().open_signed(data);
    if let Ok(text) = std::str::from_utf8(data) {
        let _ = cipher().open_line(text);
        if let Ok(code) = sync_crypto::parse_room_code(text) {
            assert_eq!(sync_crypto::parse_room_code(&code).as_deref(), Ok(code.as_str()));
        }
    }
});
