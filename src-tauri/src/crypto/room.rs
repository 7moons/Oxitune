//! Primitives for Listen Together: the room key (HKDF-SHA-384, AES-256-GCM)
//! and each install's ML-DSA-87 signing key (FIPS 204). The wire format and
//! replay protection are in `sync_crypto.rs`.

use super::{allow, hash, random, Algorithm};
use aws_lc_rs::aead::{Aad, LessSafeKey, Nonce, UnboundKey, AES_256_GCM, NONCE_LEN};
use aws_lc_rs::hkdf;
use aws_lc_rs::signature::{KeyPair, PqdsaKeyPair, UnparsedPublicKey, ML_DSA_87, ML_DSA_87_SIGNING};
use zeroize::Zeroizing;

pub const PUBLIC_KEY_LEN: usize = 2592;
pub const SIGNATURE_LEN: usize = 4627;
pub const SEED_LEN: usize = 32;

/// An ML-DSA-87 key made from a 32-byte seed (the stored form).
pub struct SigningKey(PqdsaKeyPair);

impl SigningKey {
    pub fn from_seed(seed: &[u8; SEED_LEN]) -> Self {
        Self(PqdsaKeyPair::from_seed(&ML_DSA_87_SIGNING, seed).expect("32-byte ML-DSA seed"))
    }

    pub fn public_key(&self) -> &[u8] {
        self.0.public_key().as_ref()
    }

    pub fn sign(&self, message: &[u8]) -> Option<[u8; SIGNATURE_LEN]> {
        if !allow(Algorithm::MlDsa87) {
            return None;
        }
        let mut signature = [0u8; SIGNATURE_LEN];
        let written = self.0.sign(message, &mut signature).ok()?;
        (written == SIGNATURE_LEN).then_some(signature)
    }
}

pub fn verify(public_key: &[u8], message: &[u8], signature: &[u8]) -> bool {
    allow(Algorithm::MlDsa87)
        && public_key.len() == PUBLIC_KEY_LEN
        && signature.len() == SIGNATURE_LEN
        && UnparsedPublicKey::new(&ML_DSA_87, public_key).verify(message, signature).is_ok()
}

struct Len(usize);

impl hkdf::KeyType for Len {
    fn len(&self) -> usize {
        self.0
    }
}

fn expand(prk: &hkdf::Prk, label: &[u8], out: &mut [u8]) {
    prk.expand(&[label], Len(out.len())).and_then(|okm| okm.fill(out)).expect("HKDF output fits");
}

/// The AES-256-GCM key of one room.
pub struct RoomKey(LessSafeKey);

impl RoomKey {
    /// The message key, the LAN beacon key and the public topic id, derived
    /// from `secret` under separate labels.
    pub fn derive(salt: &[u8], secret: &[u8]) -> (Self, Self, [u8; 16]) {
        assert!(allow(Algorithm::HkdfSha384), "HKDF-SHA-384 is disabled");
        let prk = hkdf::Salt::new(hkdf::HKDF_SHA384, salt).extract(secret);
        let mut topic = [0u8; 16];
        expand(&prk, b"topic-id", &mut topic);
        let key = |label: &[u8]| {
            let mut key = Zeroizing::new([0u8; 32]);
            expand(&prk, label, key.as_mut());
            Self(LessSafeKey::new(UnboundKey::new(&AES_256_GCM, key.as_ref()).expect("32-byte key")))
        };
        (key(b"room-key"), key(b"beacon-key"), topic)
    }

    /// `nonce || ciphertext || tag`, with a fresh random 96-bit nonce.
    pub fn seal(&self, aad: &[u8], mut plaintext: Vec<u8>) -> Option<Vec<u8>> {
        if !allow(Algorithm::Aes256Gcm) {
            return None;
        }
        let nonce = random::<NONCE_LEN>();
        self.0
            .seal_in_place_append_tag(Nonce::assume_unique_for_key(nonce), Aad::from(aad), &mut plaintext)
            .ok()?;
        let mut out = nonce.to_vec();
        out.append(&mut plaintext);
        Some(out)
    }

    pub fn open(&self, aad: &[u8], data: &[u8]) -> Option<Vec<u8>> {
        if !allow(Algorithm::Aes256Gcm) || data.len() < NONCE_LEN {
            return None;
        }
        let (nonce, sealed) = data.split_at(NONCE_LEN);
        let nonce = Nonce::try_assume_unique_for_key(nonce).ok()?;
        let mut in_out = sealed.to_vec();
        let len = self.0.open_in_place(nonce, Aad::from(aad), &mut in_out).ok()?.len();
        in_out.truncate(len);
        Some(in_out)
    }
}

/// A public, stable name for a signing key.
pub fn key_fingerprint(public_key: &[u8]) -> String {
    hash::to_hex(&hash::sha384(&[b"oxitune-client-key:", public_key])[..32])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> Vec<u8> {
        std::fs::read(format!("{}/tests/fixtures/pqc/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// Interop with OpenSSL's FIPS 204: the same seed gives the same public
    /// key, and its signature verifies here.
    #[test]
    fn test_ml_dsa_87_agrees_with_openssl() {
        let seed: [u8; 32] = std::array::from_fn(|i| i as u8);
        let key = SigningKey::from_seed(&seed);
        assert_eq!(key.public_key(), fixture("ml-dsa-87.pub"));
        let sig = fixture("ml-dsa-87.sig");
        let msg = fixture("message.txt");
        assert!(verify(key.public_key(), &msg, &sig));
        assert!(verify(key.public_key(), &msg, &key.sign(&msg).unwrap()));
        assert!(!verify(key.public_key(), b"another message", &sig));
        for i in [0, sig.len() / 2, sig.len() - 1] {
            let mut bad = sig.clone();
            bad[i] ^= 1;
            assert!(!verify(key.public_key(), &msg, &bad), "flipped byte {i}");
        }
        assert!(!verify(key.public_key(), &msg, &sig[1..]));
        assert!(!verify(&key.public_key()[1..], &msg, &sig));
        assert!(!verify(SigningKey::from_seed(&[9; 32]).public_key(), &msg, &sig));
    }

    /// HKDF-SHA-384 checked against OpenSSL's `kdf HKDF`.
    #[test]
    fn test_hkdf_known_answer() {
        let (_, _, topic) = RoomKey::derive(b"salt", b"secret");
        assert_eq!(hash::to_hex(&topic), String::from_utf8(fixture("hkdf-topic.hex")).unwrap().trim());
    }

    #[test]
    fn test_seal_binds_key_and_aad() {
        let (key, beacon, _) = RoomKey::derive(b"salt", b"secret");
        let sealed = key.seal(b"aad", b"hello".to_vec()).unwrap();
        assert_eq!(key.open(b"aad", &sealed).unwrap(), b"hello");
        assert!(key.open(b"other", &sealed).is_none());
        assert!(RoomKey::derive(b"salt", b"secre7").0.open(b"aad", &sealed).is_none());
        assert!(beacon.open(b"aad", &sealed).is_none(), "the beacon key is a different key");
        for n in 0..sealed.len() {
            assert!(key.open(b"aad", &sealed[..n]).is_none(), "truncated to {n}");
        }
    }
}
