//! Small shared helpers.

/// Stable 12-hex-char hash (FNV-1a 64) used to disambiguate sanitized
/// identifiers that contain non-ASCII or path characters. Stable across runs
/// and Rust versions (unlike `DefaultHasher`).
pub fn short_hash(input: &str) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in input.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{hash:016x}")[..12].to_string()
}
