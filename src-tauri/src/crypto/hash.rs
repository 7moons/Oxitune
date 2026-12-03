//! Hashes. SHA-384 for anything Oxitune defines; SHA-256 only where a format
//! fixes it (registry index entries, published checksum files). SHA-256 keeps
//! 128-bit preimage strength against a quantum computer, so those stay.

use super::{allow, Algorithm};
use aws_lc_rs::digest;

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn sha384(parts: &[&[u8]]) -> [u8; 48] {
    assert!(allow(Algorithm::Sha384), "SHA-384 is disabled");
    let mut ctx = digest::Context::new(&digest::SHA384);
    parts.iter().for_each(|p| ctx.update(p));
    ctx.finish().as_ref().try_into().expect("SHA-384 is 48 bytes")
}

/// Incremental SHA-256, for downloads.
pub struct Sha256(digest::Context);

impl Sha256 {
    pub fn start() -> Self {
        assert!(allow(Algorithm::Sha256), "SHA-256 is disabled");
        Self(digest::Context::new(&digest::SHA256))
    }

    pub fn update(&mut self, data: &[u8]) {
        self.0.update(data);
    }

    pub fn finish_hex(self) -> String {
        to_hex(self.0.finish().as_ref())
    }
}

pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::start();
    hasher.update(data);
    hasher.finish_hex()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// FIPS 180-4 example "abc".
    #[test]
    fn test_known_answers() {
        assert_eq!(
            to_hex(&sha384(&[b"a", b"bc"])),
            "cb00753f45a35e8bb5a03d699ac65007272c32ab0eded1631a8b605a43ff5bed8086072ba1e7cc2358baeca134c825a7"
        );
        assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
