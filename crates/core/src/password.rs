//! Password hashing for the client's per-user lock.
//!
//! Passwords are never stored; only a PBKDF2-HMAC-SHA256 digest with a random
//! per-user salt is kept in the client database. The stored form is
//! `pbkdf2$<iterations>$<salt hex>$<hash hex>` so the parameters travel with
//! the digest and can be raised later without breaking existing users.

use hmac::Hmac;
use sha2::Sha256;

/// PBKDF2-HMAC-SHA256.
type HmacSha256 = Hmac<Sha256>;

/// Work factor. Raising it later is safe: the value is stored with the digest.
const ITERATIONS: u32 = 120_000;
/// Salt length in bytes.
const SALT_LEN: usize = 16;
/// Derived key length in bytes.
const KEY_LEN: usize = 32;

/// Hash `password`, returning the storable digest string.
pub fn hash(password: &str) -> String {
    let salt = random_bytes(SALT_LEN);
    let digest = derive(password, &salt, ITERATIONS);
    format!("pbkdf2${ITERATIONS}${}${}", to_hex(&salt), to_hex(&digest))
}

/// Check `password` against a digest produced by [`hash`].
///
/// A malformed stored value is treated as "does not match" rather than an
/// error, so a corrupt row cannot lock the user out of the UI itself.
pub fn verify(stored: &str, password: &str) -> bool {
    let mut parts = stored.split('$');
    let (Some("pbkdf2"), Some(iterations), Some(salt), Some(expected)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    let (Ok(iterations), Some(salt), Some(expected)) = (
        iterations.parse::<u32>(),
        from_hex(salt),
        from_hex(expected),
    ) else {
        return false;
    };
    if expected.len() != KEY_LEN {
        return false;
    }
    constant_time_eq(&derive(password, &salt, iterations), &expected)
}

fn derive(password: &str, salt: &[u8], iterations: u32) -> Vec<u8> {
    let mut key = vec![0u8; KEY_LEN];
    pbkdf2::pbkdf2::<HmacSha256>(password.as_bytes(), salt, iterations, &mut key)
        .expect("PBKDF2 output length is valid");
    key
}

/// Fill `len` bytes from the OS CSPRNG.
fn random_bytes(len: usize) -> Vec<u8> {
    use rand::RngCore as _;
    let mut bytes = vec![0u8; len];
    rand::rng().fill_bytes(&mut bytes);
    bytes
}

fn to_hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    bytes.iter().fold(String::new(), |mut out, b| {
        let _ = write!(out, "{b:02x}");
        out
    })
}

fn from_hex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Compare two byte slices without leaking where they differ.
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_then_verify_roundtrips() {
        let stored = hash("correct horse battery staple");
        assert!(verify(&stored, "correct horse battery staple"));
        assert!(!verify(&stored, "wrong password"));
    }

    #[test]
    fn each_hash_uses_a_fresh_salt() {
        let a = hash("same");
        let b = hash("same");
        assert_ne!(a, b);
        assert!(verify(&a, "same") && verify(&b, "same"));
    }

    #[test]
    fn malformed_digests_do_not_match() {
        assert!(!verify("", "x"));
        assert!(!verify("pbkdf2$abc$zz$zz", "x"));
        assert!(!verify("md5$1$00$00", "x"));
    }
}
