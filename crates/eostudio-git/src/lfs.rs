//! Compare Git LFS worktree content with an LFS pointer without starting an
//! external filter program.
//!
//! Pointer format from the Git LFS specification: `version
//! https://git-lfs.github.com/spec/v1`, `oid sha256:<64 hex>` and `size <n>`.

use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LfsPointer {
    pub oid: String,
    pub size: u64,
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Parses an LFS pointer blob, returning `None` when the bytes are ordinary
/// file content or a malformed pointer.
pub fn parse_pointer(bytes: &[u8]) -> Option<LfsPointer> {
    let text = std::str::from_utf8(bytes).ok()?;
    let mut lines = text.lines().map(|line| line.trim_end_matches('\r'));
    let first = lines.next()?;
    if first != "version https://git-lfs.github.com/spec/v1" {
        return None;
    }
    let mut oid = None;
    let mut size = None;
    for line in lines {
        if let Some(value) = line.strip_prefix("oid sha256:") {
            let value = value.trim();
            if value.len() != 64 || !value.bytes().all(|b| b.is_ascii_hexdigit()) {
                return None;
            }
            oid = Some(value.to_ascii_lowercase());
        } else if let Some(value) = line.strip_prefix("size ") {
            size = Some(value.trim().parse::<u64>().ok()?);
        }
    }
    Some(LfsPointer {
        oid: oid?,
        size: size?,
    })
}

/// Whether `pointer` describes `content` as an LFS pointer (sha256 and size).
pub fn matches(pointer: &[u8], content: &[u8]) -> bool {
    let Some(pointer) = parse_pointer(pointer) else {
        return false;
    };
    pointer.size == content.len() as u64 && pointer.oid == sha256_hex(content)
}

/// The canonical pointer bytes for `content`, used for diff comparison.
pub fn pointer_bytes(content: &[u8]) -> Vec<u8> {
    format!(
        "version https://git-lfs.github.com/spec/v1\noid sha256:{}\nsize {}\n",
        sha256_hex(content),
        content.len()
    )
    .into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pointer_matches_its_content_and_not_other_content() {
        let content = b"hello lfs";
        let pointer = pointer_bytes(content);
        assert!(matches(&pointer, content));
        assert!(!matches(&pointer, b"hello lfs changed"));
        assert!(!matches(b"not a pointer", content));
        let parsed = parse_pointer(&pointer).expect("parse pointer");
        assert_eq!(parsed.size, content.len() as u64);
        assert_eq!(parsed.oid, sha256_hex(content));
    }
}
