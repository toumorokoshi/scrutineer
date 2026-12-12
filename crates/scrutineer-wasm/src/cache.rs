use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

pub const DEFAULT_CACHE_DIR: &str = ".scrutineer/cache";
pub const DEFAULT_WORLD_NAME: &str = "rule-world";
pub const CWASM_EXTENSION: &str = "cwasm";
pub const CACHE_FORMAT_VERSION: &str = "v1";

/// Pure function computing a deterministic content-addressed cache key for a `.cwasm` artifact.
pub fn compute_cache_key(
    rule_source: &[u8],
    wit_source: &[u8],
    extra_inputs: &[&[u8]],
    target_triple: &str,
) -> String {
    let mut hasher = Sha256::new();
    hasher.update(CACHE_FORMAT_VERSION.as_bytes());
    hasher.update(b"\0");
    hasher.update(target_triple.as_bytes());
    hasher.update(b"\0");
    hasher.update(wit_source);
    hasher.update(b"\0");
    hasher.update(rule_source);
    for extra in extra_inputs {
        hasher.update(b"\0");
        hasher.update(extra);
    }
    let digest = hasher.finalize();
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Pure function computing the `.cwasm` cache file path for a given cache key.
pub fn cache_cwasm_path(cache_dir: &Path, cache_key: &str) -> PathBuf {
    cache_dir.join(format!("{cache_key}.{CWASM_EXTENSION}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_key_changes_when_source_changes() {
        let k1 = compute_cache_key(b"rule a", b"wit", &[], "x86_64-unknown-linux-gnu");
        let k2 = compute_cache_key(b"rule b", b"wit", &[], "x86_64-unknown-linux-gnu");
        assert_ne!(k1, k2);
    }

    #[test]
    fn cache_key_is_deterministic() {
        let k1 = compute_cache_key(b"rule a", b"wit", &[b"sdk"], "x86_64-unknown-linux-gnu");
        let k2 = compute_cache_key(b"rule a", b"wit", &[b"sdk"], "x86_64-unknown-linux-gnu");
        assert_eq!(k1, k2);
        assert_eq!(k1.len(), 64);
    }

    #[test]
    fn cache_path_uses_cwasm_extension() {
        let path = cache_cwasm_path(Path::new("/tmp/cache"), "abc123");
        assert_eq!(path, PathBuf::from("/tmp/cache/abc123.cwasm"));
    }
}
