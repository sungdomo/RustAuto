//! Re-exported pure-Rust, zero-dependency FIPS 180-4 SHA-256 implementation
//! from [`rustauto_targets::sha256`].

pub use rustauto_targets::sha256::{SHA256_LEN, Sha256, format_digest_hex, sha256};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reexported_sha256_api_is_compatible() {
        const MODULE_HASHER: Sha256 = Sha256::new();
        const ROOT_HASHER: crate::Sha256 = crate::Sha256::new();

        assert_eq!(SHA256_LEN, 32);
        assert_eq!(MODULE_HASHER.finalize(), sha256(b""));
        assert_eq!(ROOT_HASHER.finalize(), sha256(b""));
        assert_eq!(
            format_digest_hex(&sha256(b"abc")),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }
}
