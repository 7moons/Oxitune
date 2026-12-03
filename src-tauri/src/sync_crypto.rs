//! End-to-end protection for Listen Together (sync protocol 4). The
//! primitives live in `crypto/room.rs`; this is the wire format.
//!
//! **Room secret.** A room code is `OXI-` plus 52 characters of a 32-letter
//! alphabet: 260 random bits (`generate_room_code`), so even Grover search is
//! far out of reach. HKDF-SHA-384 derives the room key (AES-256-GCM) and the
//! public topic id from it with separate labels, so the topic id that brokers
//! and the LAN see says nothing usable about the key.
//!
//! **Who sent it.** Every install has its own ML-DSA-87 identity
//! (`~/.oxitune/sync_identity_mldsa87`, owner-only). The plaintext inside the
//! AEAD is `suite (1) || public key (2592) || signature (4627) || body
//! (JSON)`; the signature covers a domain label, the room's topic id, the
//! suite byte and the body, which holds a per-session id, a counter, a
//! timestamp and the message. A receiver learns the sender's `client_hash`
//! (SHA-384 of its public key) from the signature, never from a field it
//! could forge: the host binds each member id to the key it joined with, and
//! guests only accept host messages signed by the key they pinned for the
//! host (see `sync_room.rs`).
//!
//! **Replays.** Each sender keeps a random session id and a counter; a
//! receiver accepts each (session, counter) once, within a sliding window. A
//! new session must be within `MAX_CLOCK_SKEW` of the receiver's clock and
//! newer than everything accepted from that sender before, so an earlier
//! session cannot be switched back to. The state is shared by every cipher of
//! a room (`ReplayGuard`), across reconnects and handoffs, and each sender's
//! newest timestamp is kept on disk (`ReplayStore`) so a restarted app still
//! refuses what it saw. Limit: an app that never saw a recording (it wasn't
//! running, or was just installed) accepts one younger than `MAX_CLOCK_SKEW`
//! once.
//!
//! **No downgrade.** Protocol 4 shares no key, topic id or format with
//! protocol 3 (Ed25519, 130-bit codes), and nothing here reads the old one.
//!
//! What it does not do: anyone holding the code can read the room and join it
//! (the code is a bearer secret; approval is what stops strangers); there is
//! no forward secrecy within a room (a code that leaks later opens recorded
//! traffic of that room); a member who is kicked still knows the code, so can
//! keep reading until the room ends; a fresh joiner trusts the first host key
//! it sees (trust on first use), after that the host key is pinned.

use crate::crypto::{self, room};
use crate::sync_room::WireMessage;
use base64::{engine::general_purpose::STANDARD, Engine};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

/// Wire format version inside every signed body.
const WIRE_VERSION: u8 = 4;
/// Signature suite byte in front of every message. 1 = ML-DSA-87. A new
/// algorithm gets a new number; unknown ones are refused.
const SUITE_ML_DSA_87: u8 = 1;
const HEADER_LEN: usize = 1 + room::PUBLIC_KEY_LEN + room::SIGNATURE_LEN;
const HKDF_SALT: &[u8] = b"oxitune-listen-together-v4";
const SIGN_DOMAIN: &[u8] = b"oxitune-listen-together-v4/sig\0";
const AAD_PREFIX: &str = "oxitune-room-v4:";
/// The identity file in the data directory. Protocol 3 used `sync_identity`,
/// which is left untouched.
pub const IDENTITY_FILE: &str = "sync_identity_mldsa87";
/// How far a new sender session's timestamp may be from our clock.
const MAX_CLOCK_SKEW_MS: u64 = 10 * 60 * 1000;
/// Counters older than `max - REPLAY_WINDOW` are refused outright.
const REPLAY_WINDOW: u64 = 1024;
/// Most senders tracked per room. Only ones whose messages are too old to be
/// replayed are forgotten; past that, new senders are refused.
const MAX_TRACKED_SENDERS: usize = 4096;
/// How much older than the first message accepted from a session a later one
/// of the same session may be (reordering across brokers).
const REORDER_ALLOWANCE_MS: u64 = 30 * 1000;
/// Domain of the LAN beacon, which has its own key too.
const BEACON_AAD_PREFIX: &str = "oxitune-room-v4/beacon:";

pub const CODE_PREFIX: &str = "OXI-";
pub const CODE_ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
pub const CODE_LEN: usize = 52;
/// Code length before protocol 4, only to name that mistake.
const OLD_CODE_LEN: usize = 26;

fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_millis() as u64
}

// ---------------------------------------------------------------------
// Room codes
// ---------------------------------------------------------------------

/// A new room code: 52 × 5 = 260 random bits from the OS RNG.
pub fn generate_room_code() -> String {
    let bytes = crypto::random::<CODE_LEN>();
    let body: String = bytes.iter().map(|b| CODE_ALPHABET[(b & 31) as usize] as char).collect();
    format!("{CODE_PREFIX}{body}")
}

/// The canonical code in `input` (any case, spaces and dashes inside
/// ignored). The error is an i18n key.
pub fn parse_room_code(input: &str) -> Result<String, &'static str> {
    let upper = input.trim().to_ascii_uppercase();
    let rest = upper.strip_prefix(CODE_PREFIX).ok_or("sync.error.badCode")?;
    let body: String = rest.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if !body.bytes().all(|b| CODE_ALPHABET.contains(&b)) {
        return Err("sync.error.badCode");
    }
    match body.len() {
        CODE_LEN => Ok(format!("{CODE_PREFIX}{body}")),
        // Say why, instead of "check the code": it was copied correctly.
        OLD_CODE_LEN => Err("sync.error.oldCode"),
        _ => Err("sync.error.badCode"),
    }
}

// ---------------------------------------------------------------------
// Install identity
// ---------------------------------------------------------------------

/// This install's signing key in rooms.
pub struct Identity {
    key: room::SigningKey,
    client_hash: String,
}

impl Identity {
    fn from_seed(seed: &[u8; room::SEED_LEN]) -> Self {
        let key = room::SigningKey::from_seed(seed);
        let client_hash = client_hash_of_key(key.public_key());
        Self { key, client_hash }
    }

    pub fn generate() -> Self {
        Self::from_seed(&Zeroizing::new(crypto::random()))
    }

    /// Deterministic identity for tests: the same label is the same install.
    #[cfg(test)]
    pub fn for_test(label: &str) -> Self {
        let digest = crypto::hash::sha384(&[b"oxitune-test-identity:", label.as_bytes()]);
        let mut seed = [0u8; room::SEED_LEN];
        seed.copy_from_slice(&digest[..room::SEED_LEN]);
        Self::from_seed(&seed)
    }

    /// The saved identity (`ml-dsa-87:<hex seed>`), or a new one written
    /// there (owner-only on unix) when there is none. A file that exists but
    /// can't be read or parsed is never overwritten: the key in it may be
    /// recoverable, so this run uses a temporary identity instead.
    pub fn load_or_create(path: &Path) -> Self {
        let missing = match std::fs::read_to_string(path) {
            Ok(saved) => {
                let saved = Zeroizing::new(saved);
                if let Some(seed) = parse_identity(saved.trim()) {
                    return Self::from_seed(&seed);
                }
                false
            }
            Err(e) => e.kind() == std::io::ErrorKind::NotFound,
        };
        if !missing {
            log::warn!(
                "Listen Together: the room identity file is unreadable or damaged; \
                 leaving it as is and using a temporary identity"
            );
            return Self::generate();
        }
        let seed = Zeroizing::new(crypto::random::<{ room::SEED_LEN }>());
        let text = Zeroizing::new(format!(
            "{}:{}",
            crypto::Algorithm::MlDsa87.id(),
            crypto::hash::to_hex(seed.as_ref())
        ));
        if let Err(e) = crate::secure_fs::write_private(path, text.as_bytes()) {
            log::warn!("Listen Together: couldn't save the room identity: {e}");
        }
        Self::from_seed(&seed)
    }

    pub fn client_hash(&self) -> &str {
        &self.client_hash
    }

    fn public_key(&self) -> &[u8] {
        self.key.public_key()
    }
}

fn parse_identity(text: &str) -> Option<Zeroizing<[u8; room::SEED_LEN]>> {
    let hex = text.strip_prefix(crypto::Algorithm::MlDsa87.id())?.strip_prefix(':')?;
    if hex.len() != 2 * room::SEED_LEN || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut seed = Zeroizing::new([0u8; room::SEED_LEN]);
    for (i, byte) in seed.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(seed)
}

/// Test installs: the `client_hash` of `Identity::for_test(label)`.
#[cfg(test)]
pub(crate) fn client_hash(label: &str) -> String {
    Identity::for_test(label).client_hash().to_string()
}

/// A cipher for `code` sending as a throwaway test identity.
#[cfg(test)]
pub(crate) fn test_cipher(code: &str) -> RoomCipher {
    RoomCipher::new(code, Arc::new(Identity::generate()))
}

/// Public, stable name of an install in rooms: bans, approvals and roles are
/// keyed by it. Derived from the public key, so it can't be claimed without
/// the matching private key.
pub fn client_hash_of_key(public_key: &[u8]) -> String {
    room::key_fingerprint(public_key)
}

// ---------------------------------------------------------------------
// Sealed, signed messages
// ---------------------------------------------------------------------

#[derive(Serialize, Deserialize)]
struct SignedBody {
    v: u8,
    /// Sender's random session id and message counter, for replay checks.
    sid: u64,
    ctr: u64,
    /// Sender's clock (Unix ms), only for accepting a new session.
    ts: u64,
    msg: WireMessage,
}

/// A message that opened, verified and wasn't a replay.
#[derive(Debug)]
pub(crate) struct Opened {
    pub msg: WireMessage,
    /// `client_hash_of_key` of the key that signed it.
    pub sender: String,
}

#[derive(Default)]
struct SenderWindow {
    sid: u64,
    /// Oldest sender timestamp accepted in this session.
    since: u64,
    /// Newest sender timestamp accepted from this sender in any session.
    latest: u64,
    max: u64,
    /// Bit i set = counter `max - i` seen.
    seen: u128,
    /// Extra bits for the rest of the window.
    older: std::collections::BTreeSet<u64>,
}

impl SenderWindow {
    /// Records `ctr`; false if it was seen or is too old.
    fn accept(&mut self, ctr: u64) -> bool {
        if ctr > self.max {
            let shift = ctr - self.max;
            // Move what falls off the 128-bit map into `older`.
            for i in 0..128u64 {
                if self.seen & (1u128 << i) != 0 && i.saturating_add(shift) >= 128 {
                    self.older.insert(self.max - i);
                }
            }
            self.seen = if shift >= 128 { 0 } else { self.seen << shift };
            self.seen |= 1;
            self.max = ctr;
            let floor = self.max.saturating_sub(REPLAY_WINDOW);
            self.older.retain(|c| *c > floor);
            return true;
        }
        let back = self.max - ctr;
        if back >= REPLAY_WINDOW {
            return false;
        }
        if back < 128 {
            let bit = 1u128 << back;
            if self.seen & bit != 0 {
                return false;
            }
            self.seen |= bit;
            return true;
        }
        self.older.insert(ctr)
    }
}

/// How often (in sender time) a sender's newest timestamp is written, and so
/// the margin added when reading it back.
const REPLAY_SAVE_MS: u64 = 1000;

/// topic id -> sender -> newest accepted timestamp.
type SeenRooms = HashMap<String, HashMap<String, u64>>;

/// `ReplayGuard`s' memory across restarts. Only entries a recording could
/// still pass the clock check with are kept.
pub(crate) struct ReplayStore {
    path: std::path::PathBuf,
    rooms: Mutex<SeenRooms>,
}

impl ReplayStore {
    /// An unreadable file means no memory, as on a first start.
    pub(crate) fn load(path: std::path::PathBuf) -> Self {
        let rooms = std::fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { path, rooms: Mutex::new(rooms) }
    }

    fn save(&self, topic: &str, sender: &str, ts: u64, new_session: bool) {
        let mut rooms = self.rooms.lock();
        let saved = rooms.get(topic).and_then(|r| r.get(sender)).copied();
        if !new_session && saved.is_some_and(|saved| ts < saved + REPLAY_SAVE_MS) {
            return;
        }
        let newest = saved.map_or(ts, |saved| saved.max(ts));
        rooms.entry(topic.to_string()).or_default().insert(sender.to_string(), newest);
        let oldest = now_ms().saturating_sub(MAX_CLOCK_SKEW_MS + REPLAY_SAVE_MS);
        rooms.retain(|_, senders| {
            senders.retain(|_, latest| *latest >= oldest);
            !senders.is_empty()
        });
        let written = serde_json::to_vec(&*rooms)
            .map_err(std::io::Error::from)
            .and_then(|json| crate::secure_fs::write_private(&self.path, &json));
        if let Err(e) = written {
            log::warn!("[Oxitune] couldn't save replay protection state: {e}");
        }
    }
}

/// What has been accepted from each sender in one room.
#[derive(Default)]
pub(crate) struct ReplayGuard(Mutex<HashMap<String, SenderWindow>>, Option<(Arc<ReplayStore>, String)>);

impl ReplayGuard {
    /// The guard of one room, remembering what an earlier run accepted.
    pub(crate) fn stored(store: Arc<ReplayStore>, topic: &str) -> Self {
        let senders = store.rooms.lock().get(topic).map_or_else(HashMap::new, |room| {
            room.iter()
                .map(|(sender, latest)| {
                    // Anything it accepted but didn't write is within the margin.
                    let latest = latest.saturating_add(REPLAY_SAVE_MS);
                    let window = SenderWindow { since: latest.saturating_add(1), latest, ..SenderWindow::default() };
                    (sender.clone(), window)
                })
                .collect()
        });
        Self(Mutex::new(senders), Some((store, topic.to_string())))
    }

    /// Records the message; false if it is a replay or too old to tell.
    fn accept(&self, sender: &str, sid: u64, ctr: u64, ts: u64) -> bool {
        let now = now_ms();
        let mut senders = self.0.lock();
        if let Some(window) = senders.get_mut(sender) {
            if window.sid == sid {
                let ok = ts >= window.since && window.accept(ctr);
                if ok {
                    window.latest = window.latest.max(ts);
                    self.remember(sender, window.latest, false);
                }
                return ok;
            }
        }
        // A new session: only if its clock is about right, and newer than
        // anything this sender sent before.
        let previous = senders.get(sender).map(|w| w.latest);
        if now.abs_diff(ts) > MAX_CLOCK_SKEW_MS || previous.is_some_and(|latest| ts <= latest) {
            return false;
        }
        if previous.is_none() && senders.len() >= MAX_TRACKED_SENDERS {
            senders.retain(|_, w| now.saturating_sub(w.latest) <= MAX_CLOCK_SKEW_MS);
            if senders.len() >= MAX_TRACKED_SENDERS {
                return false;
            }
        }
        let since = ts.saturating_sub(REORDER_ALLOWANCE_MS).max(previous.map_or(0, |latest| latest + 1));
        senders.insert(
            sender.to_string(),
            SenderWindow { sid, since, latest: ts, max: ctr, seen: 1, ..SenderWindow::default() },
        );
        self.remember(sender, ts, true);
        true
    }

    fn remember(&self, sender: &str, ts: u64, new_session: bool) {
        if let Some((store, topic)) = &self.1 {
            store.save(topic, sender, ts, new_session);
        }
    }
}

pub(crate) struct RoomCipher {
    key: room::RoomKey,
    beacon_key: room::RoomKey,
    topic_id: String,
    identity: Arc<Identity>,
    session: u64,
    counter: AtomicU64,
    replay: Arc<ReplayGuard>,
}

impl RoomCipher {
    /// Key and topic id for `room_code` (callers pass a code already checked
    /// by `parse_room_code`), sending as `identity`.
    pub(crate) fn new(room_code: &str, identity: Arc<Identity>) -> Self {
        let code = Zeroizing::new(room_code.trim().to_ascii_uppercase());
        let (key, beacon_key, topic) = room::RoomKey::derive(HKDF_SALT, code.as_bytes());
        Self {
            key,
            beacon_key,
            topic_id: crypto::hash::to_hex(&topic),
            identity,
            session: u64::from_le_bytes(crypto::random()),
            counter: AtomicU64::new(1),
            replay: Arc::default(),
        }
    }

    /// Checks replays against `guard`, shared with earlier ciphers of the room.
    pub(crate) fn with_replay_guard(mut self, guard: Arc<ReplayGuard>) -> Self {
        self.replay = guard;
        self
    }

    /// The LAN beacon body: the host's TCP port, sealed under the beacon key.
    /// Unsigned on purpose, to fit one datagram: it only says where to try.
    /// The host proves its identity in the TCP handshake.
    pub(crate) fn seal_beacon(&self, tcp_port: u16) -> Option<Vec<u8>> {
        self.beacon_key.seal(self.beacon_aad().as_bytes(), tcp_port.to_be_bytes().to_vec())
    }

    pub(crate) fn open_beacon(&self, data: &[u8]) -> Option<u16> {
        let plain = self.beacon_key.open(self.beacon_aad().as_bytes(), data)?;
        Some(u16::from_be_bytes(plain.try_into().ok()?)).filter(|port| *port != 0)
    }

    fn beacon_aad(&self) -> String {
        format!("{BEACON_AAD_PREFIX}{}", self.topic_id)
    }

    /// Public name of the room on brokers and in LAN beacons.
    pub(crate) fn topic_id(&self) -> &str {
        &self.topic_id
    }

    fn aad(&self) -> String {
        format!("{AAD_PREFIX}{}", self.topic_id)
    }

    fn signed_bytes(&self, suite: u8, body: &[u8]) -> Vec<u8> {
        let mut out = SIGN_DOMAIN.to_vec();
        out.extend_from_slice(self.topic_id.as_bytes());
        out.push(0);
        out.push(suite);
        out.extend_from_slice(body);
        out
    }

    /// The signed message, sealed with the room key.
    pub(crate) fn seal_msg(&self, msg: &WireMessage) -> Option<Vec<u8>> {
        let body = serde_json::to_vec(&SignedBody {
            v: WIRE_VERSION,
            sid: self.session,
            ctr: self.counter.fetch_add(1, Ordering::SeqCst),
            ts: now_ms(),
            msg: msg.clone(),
        })
        .ok()?;
        let signature = self.identity.key.sign(&self.signed_bytes(SUITE_ML_DSA_87, &body))?;
        let mut plain = Vec::with_capacity(HEADER_LEN + body.len());
        plain.push(SUITE_ML_DSA_87);
        plain.extend_from_slice(self.identity.public_key());
        plain.extend_from_slice(&signature);
        plain.extend_from_slice(&body);
        self.key.seal(self.aad().as_bytes(), plain)
    }

    /// `None` for anything not sealed with this room's key, not validly
    /// signed, or already seen.
    pub(crate) fn open_msg(&self, data: &[u8]) -> Option<Opened> {
        let plain = self.key.open(self.aad().as_bytes(), data)?;
        self.open_signed(&plain)
    }

    /// The part of `open_msg` behind the AEAD: input from a room member.
    pub(crate) fn open_signed(&self, plain: &[u8]) -> Option<Opened> {
        if plain.len() <= HEADER_LEN || plain[0] != SUITE_ML_DSA_87 {
            return None;
        }
        let (header, body_bytes) = plain.split_at(HEADER_LEN);
        let (public_key, signature) = header[1..].split_at(room::PUBLIC_KEY_LEN);
        if !room::verify(public_key, &self.signed_bytes(plain[0], body_bytes), signature) {
            return None;
        }
        let body: SignedBody = serde_json::from_slice(body_bytes).ok()?;
        if body.v != WIRE_VERSION {
            return None;
        }
        let sender = client_hash_of_key(public_key);
        if !self.replay.accept(&sender, body.sid, body.ctr, body.ts) {
            log::debug!("Listen Together: dropped a replayed or stale message");
            return None;
        }
        Some(Opened { msg: body.msg, sender })
    }

    /// One LAN protocol line: base64 of the sealed message, plus `\n`.
    pub(crate) fn seal_line(&self, msg: &WireMessage) -> Option<String> {
        let mut line = STANDARD.encode(self.seal_msg(msg)?);
        line.push('\n');
        Some(line)
    }

    pub(crate) fn open_line(&self, line: &str) -> Option<Opened> {
        self.open_msg(&STANDARD.decode(line.trim()).ok()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CODE: &str = "OXI-ABCDEFGHJKLMNPQRSTUVWXYZ23456789ABCDEFGHJKLMNPQRSTUV";

    fn cipher(code: &str, who: &str) -> RoomCipher {
        RoomCipher::new(code, Arc::new(Identity::for_test(who)))
    }

    fn hb(id: &str) -> WireMessage {
        WireMessage::Heartbeat { user_id: id.into(), sent_ms: 0, echoes: Vec::new() }
    }

    #[test]
    fn test_a_code_from_an_older_version_is_named_as_such() {
        assert_eq!(parse_room_code(&format!("OXI-{}", "A".repeat(26))), Err("sync.error.oldCode"));
        assert_eq!(parse_room_code(&format!("OXI-{}", "A".repeat(27))), Err("sync.error.badCode"));
        assert_eq!(parse_room_code(&format!("OXI-{}", "0".repeat(26))), Err("sync.error.badCode"));
    }

    #[test]
    fn test_codes_have_260_bits_and_parse_back() {
        let code = generate_room_code();
        assert_eq!(code.len(), CODE_PREFIX.len() + CODE_LEN);
        assert_eq!(parse_room_code(&code), Ok(code.clone()));
        let spaced = format!("  {}  ", code.to_lowercase());
        assert_eq!(parse_room_code(&spaced), Ok(code.clone()));
        let p = CODE_PREFIX.len();
        let grouped = format!("{CODE_PREFIX}{}-{}", &code[p..p + 26], &code[p + 26..]);
        assert_eq!(parse_room_code(&grouped), Ok(code.clone()));
        assert_ne!(generate_room_code(), code);
        // Every alphabet letter is used with equal weight (32 = 2^5).
        assert_eq!(CODE_ALPHABET.len(), 32);
    }

    #[test]
    fn test_malformed_codes_are_refused() {
        let body = &CODE[CODE_PREFIX.len()..];
        assert_eq!(parse_room_code(&CODE.to_lowercase()).unwrap(), CODE);
        assert_eq!(parse_room_code("OXI-ABC"), Err("sync.error.badCode"));
        assert_eq!(parse_room_code(&format!("XYZ-{body}")), Err("sync.error.badCode"));
        assert_eq!(parse_room_code(body), Err("sync.error.badCode"));
        assert_eq!(parse_room_code(&format!("OXI-{}0", &body[1..])), Err("sync.error.badCode"), "0 is not in the alphabet");
        // A 130-bit protocol-3 code is no longer a room code.
        assert_eq!(parse_room_code("OXI-ABCDEFGHJKLMNPQRSTUVWXYZ23"), Err("sync.error.oldCode"));
    }

    #[test]
    fn test_same_code_same_topic_and_messages_open_across_installs() {
        let a = cipher(CODE, "a");
        let b = cipher(&CODE.to_lowercase(), "b");
        assert_eq!(a.topic_id(), b.topic_id());
        assert_eq!(a.topic_id().len(), 32);
        assert!(!a.topic_id().to_uppercase().contains("ABCDEFGHJK"));
        let opened = b.open_msg(&a.seal_msg(&hb("x")).unwrap()).unwrap();
        assert_eq!(opened.sender, Identity::for_test("a").client_hash());
        assert!(matches!(opened.msg, WireMessage::Heartbeat { ref user_id, .. } if user_id == "x"));
    }

    #[test]
    fn test_other_room_tampered_or_truncated_does_not_open() {
        let a = cipher(CODE, "a");
        let other = cipher("OXI-ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ", "b");
        let mut sealed = a.seal_msg(&hb("x")).unwrap();
        assert!(other.open_msg(&sealed).is_none(), "wrong room");
        let last = sealed.len() - 1;
        sealed[last] ^= 1;
        assert!(cipher(CODE, "c").open_msg(&sealed).is_none(), "tampered");
        assert!(a.open_msg(b"short").is_none());
    }

    #[test]
    fn test_nonces_differ_and_plaintext_is_hidden() {
        let c = cipher(CODE, "a");
        let one = c.seal_line(&hb("user-visible")).unwrap();
        let two = c.seal_line(&hb("user-visible")).unwrap();
        assert_ne!(one, two);
        assert!(!one.contains("user-visible"));
        let rx = cipher(CODE, "rx");
        assert!(rx.open_line(&one).is_some());
    }

    #[test]
    fn test_replayed_messages_are_dropped() {
        let tx = cipher(CODE, "tx");
        let rx = cipher(CODE, "rx");
        let first = tx.seal_msg(&hb("x")).unwrap();
        let second = tx.seal_msg(&hb("x")).unwrap();
        assert!(rx.open_msg(&second).is_some());
        assert!(rx.open_msg(&first).is_some(), "out of order within the window is fine");
        assert!(rx.open_msg(&first).is_none(), "but only once");
        assert!(rx.open_msg(&second).is_none());
    }

    #[test]
    fn test_counter_window_slides() {
        let mut w = SenderWindow { sid: 1, max: 1, seen: 1, ..SenderWindow::default() };
        assert!(w.accept(300));
        assert!(w.accept(100), "within the window, not seen");
        assert!(!w.accept(100));
        assert!(w.accept(5000));
        assert!(!w.accept(300), "fell out of the window");
        assert!(!w.accept(5000));
    }

    /// A signature is only valid for its own body: swapping in another
    /// message under someone else's signature (to pose as them) fails.
    #[test]
    fn test_signed_by_someone_else_does_not_verify() {
        let mallory = cipher(CODE, "mallory");
        let host = Identity::for_test("host");
        let body = serde_json::to_vec(&SignedBody {
            v: WIRE_VERSION,
            sid: 1,
            ctr: 1,
            ts: now_ms(),
            msg: WireMessage::Kicked { user_id: "victim".into() },
        })
        .unwrap();
        // Mallory signs with their key but claims the host's public key.
        let signature = mallory.identity.key.sign(&mallory.signed_bytes(SUITE_ML_DSA_87, &body)).unwrap();
        let mut plain = vec![SUITE_ML_DSA_87];
        plain.extend_from_slice(host.public_key());
        plain.extend_from_slice(&signature);
        plain.extend_from_slice(&body);
        let forged = mallory.key.seal(mallory.aad().as_bytes(), plain).unwrap();
        assert!(cipher(CODE, "victim").open_msg(&forged).is_none());
    }

    #[test]
    fn test_unknown_suite_and_protocol_3_are_refused() {
        let tx = cipher(CODE, "tx");
        let rx = cipher(CODE, "rx");
        let sealed = tx.seal_msg(&hb("x")).unwrap();
        let mut plain = tx.key.open(tx.aad().as_bytes(), &sealed).unwrap();
        for suite in [0, 2, 255] {
            plain[0] = suite;
            assert!(rx.open_signed(&plain).is_none(), "suite {suite}");
        }
        // The protocol-3 envelope: JSON `{b, s}`.
        assert!(rx.open_signed(br#"{"b":"AAAA","s":"AAAA"}"#).is_none());
    }

    /// A member holds the room key, so what's behind the AEAD is untrusted:
    /// no input may panic or be accepted.
    #[test]
    fn test_malformed_plaintext_never_opens() {
        let tx = cipher(CODE, "tx");
        let rx = cipher(CODE, "rx");
        let good = tx.key.open(tx.aad().as_bytes(), &tx.seal_msg(&hb("x")).unwrap()).unwrap();
        for n in [0, 1, HEADER_LEN - 1, HEADER_LEN, HEADER_LEN + 1, good.len() - 1] {
            assert!(rx.open_signed(&good[..n]).is_none(), "truncated to {n}");
        }
        for round in 0..256 {
            let mut bad = good.clone();
            let at = u32::from_le_bytes(crypto::random()) as usize % bad.len();
            bad[at] ^= 1 << (round % 8);
            assert!(rx.open_signed(&bad).is_none(), "bit flip at {at}");
        }
        for len in [1, 100, HEADER_LEN, HEADER_LEN + 100] {
            let mut noise: Vec<u8> = (0..len).map(|_| crypto::random::<1>()[0]).collect();
            noise[0] = SUITE_ML_DSA_87;
            assert!(rx.open_signed(&noise).is_none());
        }
        assert!(rx.open_signed(&good).is_some(), "the untouched message still opens");
    }

    #[test]
    #[ignore = "benchmark: cargo test --release -- --ignored --nocapture bench_"]
    fn bench_seal_and_open() {
        use crate::sync_room::SyncPlaybackState;
        let tx = cipher(CODE, "tx");
        let playback = WireMessage::Playback {
            state: SyncPlaybackState {
                video_id: "dQw4w9WgXcQ".into(),
                title: "A song title of ordinary length (Remastered)".into(),
                artist: "An artist of ordinary name".into(),
                current_time_secs: 123.456,
                is_playing: true,
                timestamp_ms: now_ms(),
                host_clock_offset_ms: None,
            },
        };
        const N: u32 = 2000;
        for (name, msg) in [("heartbeat", hb("user-0123456789")), ("playback", playback)] {
            let rx = cipher(CODE, "rx");
            let start = std::time::Instant::now();
            let sealed: Vec<_> = (0..N).map(|_| tx.seal_msg(&msg).unwrap()).collect();
            let seal = start.elapsed() / N;
            let start = std::time::Instant::now();
            sealed.iter().for_each(|m| assert!(rx.open_msg(m).is_some()));
            let open = start.elapsed() / N;
            println!("{name}: seal {seal:?}, open {open:?}, message {} bytes, LAN line {} bytes", sealed[0].len(), tx.seal_line(&msg).unwrap().len());
        }
        println!("beacon {} bytes", tx.seal_beacon(50000).unwrap().len());
        let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
        println!("{}", status.lines().filter(|l| l.starts_with("VmRSS") || l.starts_with("VmHWM")).collect::<Vec<_>>().join(", "));
    }

    #[test]
    fn test_stale_session_is_refused() {
        let rx = ReplayGuard::default();
        let now = now_ms();
        assert!(!rx.accept("someone", 7, 1, now - 2 * MAX_CLOCK_SKEW_MS));
        assert!(rx.accept("someone", 7, 1, now));
        assert!(rx.accept("someone", 7, 2, now), "same session: the counter decides");
        assert!(!rx.accept("someone", 7, 3, now - 2 * REORDER_ALLOWANCE_MS), "older than the session's start");
    }

    /// Regression: only one window per sender was kept, so recorded messages
    /// of an earlier session were accepted again after a newer one.
    #[test]
    fn test_earlier_session_cannot_be_replayed_after_a_newer_one() {
        let rx = ReplayGuard::default();
        let t = now_ms();
        assert!(rx.accept("host", 1, 10, t - 3000));
        assert!(rx.accept("host", 2, 1, t - 2000), "reconnected");
        assert!(!rx.accept("host", 1, 10, t - 3000), "recorded from session 1");
        assert!(!rx.accept("host", 1, 9, t - 3500), "never delivered, but older");
        assert!(!rx.accept("host", 2, 1, t - 2000));
        assert!(rx.accept("host", 1, 11, t), "two live installs sharing a key still get through");
        assert!(!rx.accept("host", 1, 10, t - 3000));
        assert!(!rx.accept("host", 2, 1, t - 2000));
    }

    /// A reconnect or handoff builds a new cipher; what was seen stays seen.
    #[test]
    fn test_replay_state_survives_a_new_cipher() {
        let tx = cipher(CODE, "tx");
        let guard = Arc::new(ReplayGuard::default());
        let sealed = tx.seal_msg(&hb("x")).unwrap();
        assert!(cipher(CODE, "rx").with_replay_guard(guard.clone()).open_msg(&sealed).is_some());
        assert!(cipher(CODE, "rx").with_replay_guard(guard).open_msg(&sealed).is_none());
    }

    /// Regression: a restarted app had no memory, and took a recording of the
    /// session it had just been in.
    #[test]
    fn test_replay_state_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sync_replay.json");
        let restart = || cipher(CODE, "rx").with_replay_guard(Arc::new(ReplayGuard::stored(
            Arc::new(ReplayStore::load(path.clone())),
            cipher(CODE, "rx").topic_id(),
        )));
        let tx = cipher(CODE, "tx");
        let first = restart();
        let recorded: Vec<_> = (0..3).map(|_| tx.seal_msg(&hb("x")).unwrap()).collect();
        assert!(recorded.iter().all(|m| first.open_msg(m).is_some()));
        drop(first);

        let second = restart();
        assert!(recorded.iter().all(|m| second.open_msg(m).is_none()), "recorded before the restart");
        // The sender, still in the same session, gets through again.
        std::thread::sleep(std::time::Duration::from_millis(REPLAY_SAVE_MS + 100));
        assert!(second.open_msg(&tx.seal_msg(&hb("x")).unwrap()).is_some());
        assert!(recorded.iter().all(|m| second.open_msg(m).is_none()));

        // Entries too old to be replayed are dropped from the file.
        let store = ReplayStore::load(path.clone());
        store.save("old room", "someone", now_ms() - 2 * MAX_CLOCK_SKEW_MS, true);
        assert!(!std::fs::read_to_string(&path).unwrap().contains("old room"));
        std::fs::write(&path, b"garbage").unwrap();
        assert!(restart().open_msg(&recorded[0]).is_some(), "a damaged file means no memory");
    }

    #[test]
    fn test_full_sender_table_forgets_only_unreplayable_senders() {
        let rx = ReplayGuard::default();
        let now = now_ms();
        for i in 0..MAX_TRACKED_SENDERS {
            assert!(rx.accept(&format!("s{i}"), 1, 1, now));
        }
        assert!(!rx.accept("one-more", 1, 1, now), "refused rather than forgetting a replayable one");
        assert!(!rx.accept("s0", 1, 1, now));
        rx.0.lock().get_mut("s0").unwrap().latest = now - 2 * MAX_CLOCK_SKEW_MS;
        assert!(rx.accept("one-more", 1, 1, now));
    }

    #[test]
    fn test_beacon_is_small_sealed_and_not_a_message() {
        let host = cipher(CODE, "host");
        let beacon = host.seal_beacon(5555).unwrap();
        assert_eq!(beacon.len(), 12 + 2 + 16);
        assert_eq!(cipher(CODE, "guest").open_beacon(&beacon), Some(5555));
        assert!(cipher(CODE, "guest").open_msg(&beacon).is_none());
        assert!(cipher(CODE, "guest").open_beacon(&host.seal_msg(&hb("x")).unwrap()).is_none());
        let mut bad = beacon.clone();
        bad[13] ^= 1;
        assert!(host.open_beacon(&bad).is_none());
        assert!(host.open_beacon(&host.seal_beacon(0).unwrap()).is_none(), "port 0");
        let other = cipher("OXI-ZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZZ", "x");
        assert!(other.open_beacon(&beacon).is_none());
    }

    #[test]
    fn test_nonces_never_repeat_across_ciphers_of_a_room() {
        let (a, b) = (cipher(CODE, "a"), cipher(CODE, "b"));
        let mut seen = std::collections::HashSet::new();
        for _ in 0..5000 {
            for c in [&a, &b] {
                assert!(seen.insert(c.seal_beacon(1).unwrap()[..12].to_vec()));
            }
        }
    }

    #[test]
    fn test_client_hash_comes_from_the_key() {
        let a = Identity::for_test("a");
        assert_eq!(a.client_hash(), client_hash_of_key(a.public_key()));
        assert_ne!(a.client_hash(), Identity::for_test("b").client_hash());
        assert_eq!(a.client_hash().len(), 64);
    }

    #[test]
    fn test_identity_persists_and_is_private() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sync_identity");
        let first = Identity::load_or_create(&path);
        assert_eq!(Identity::load_or_create(&path).client_hash(), first.client_hash());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        assert!(std::fs::read_to_string(&path).unwrap().starts_with("ml-dsa-87:"));
        // A bare seed (protocol 3's format) or junk is not this identity, and
        // is left on disk for recovery.
        for junk in ["garbage", &"ab".repeat(32), "ml-dsa-87:zz"] {
            std::fs::write(&path, junk).unwrap();
            assert_ne!(Identity::load_or_create(&path).client_hash(), first.client_hash());
            assert_eq!(std::fs::read_to_string(&path).unwrap(), junk, "must not be overwritten");
        }
    }
}
