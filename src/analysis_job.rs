//! The name a model prompt goes by in the cloud's analysis cache, and the
//! digest the cloud checks a stored object against.
//!
//! A prompt's name is the hex sha256 of its bytes AFTER the framework-guidance
//! prefix: the same slice the cloud's analysis cache hashes for its own key, so
//! `scanner id == cloud bodySha` for the same bytes. It is deliberately not the
//! whole message: the prefix is not key material on either side, and keying on
//! it would make a release that reworded the guidance renderer miss every
//! answer the cache holds. [`body_id`] is that hash, and one test pins it.

use sha2::{Digest, Sha256};

/// Name the prompt body the way both sides name it.
///
/// Hex sha256 of the body bytes — everything after the guidance prefix, and
/// nothing else. The cloud computes
/// `sha256(utf8Bytes(userMessage).subarray(guidancePrefixBytes))` for its cache
/// key; this is the same digest over the same bytes, so a row's `id` is the
/// name the answer already has on the other side.
pub fn body_id(body: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(body.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Hex sha256 and byte length of an object, for the integrity check the cloud
/// performs on what it was told to expect.
pub fn digest(bytes: &[u8]) -> (String, usize) {
    let mut hasher = Sha256::new();
    hasher.update(bytes);
    (format!("{:x}", hasher.finalize()), bytes.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The cross-repo invariant: `scanner id == cloud bodySha`.
    ///
    /// The expected digest was computed over the same bytes the cloud's
    /// `analysis_cache.js` hashes for a `guidance`-mode key —
    /// `sha256(utf8Bytes(message).subarray(prefix_bytes))` — and is written
    /// here as a constant so a change on either side has to move a number
    /// somebody reads. The same triple belongs in the cloud's own test.
    #[test]
    fn the_row_id_is_the_body_after_the_guidance_prefix() {
        let guidance = "## FRAMEWORK GUIDANCE\nexpress routes\n";
        let body = "### FILE CONTENT\nconst a = 1;\n";
        let message = format!("{guidance}{body}");
        let prefix_bytes = guidance.len();

        assert_eq!(prefix_bytes, 37, "the fixture the cloud's test shares");
        assert_eq!(message.len(), 67);
        assert_eq!(
            body_id(&message[prefix_bytes..]),
            "c3856653017da3866d41a3bad561fe22f902cc6fe9b8a79e2b283334eae2655a",
            "the id names the body bytes; if this moved, the cloud's bodySha \
             moved with it or the two have diverged"
        );
    }

    /// The prefix is not key material, on either side. A release that rewords
    /// the guidance renderer must not miss every answer the cache holds.
    #[test]
    fn a_different_guidance_block_leaves_the_id_alone() {
        let body = "### FILE CONTENT\nconst a = 1;\n";
        let one = format!("{}{body}", "## GUIDANCE\nshort\n");
        let other = format!("{}{body}", "## GUIDANCE\nquite a lot longer, reworded\n");
        let first = one.len() - body.len();
        let second = other.len() - body.len();
        assert_eq!(body_id(&one[first..]), body_id(&other[second..]));
    }

    /// One byte of the body is a different question and must be a different
    /// name, or the cache would answer a prompt with somebody else's answer.
    #[test]
    fn one_byte_of_the_body_changes_the_id() {
        assert_ne!(body_id("const a = 1;"), body_id("const a = 2;"));
    }

    /// A multi-byte prefix is counted in BYTES, not characters: the cloud
    /// slices a byte array, and a character offset would cut a different
    /// place in a file whose guidance names a non-ASCII framework.
    #[test]
    fn the_prefix_is_counted_in_bytes() {
        let guidance = "## GUIDANCE — ✓\n";
        let body = "### FILE CONTENT\n";
        let message = format!("{guidance}{body}");
        assert_eq!(&message.as_bytes()[guidance.len()..], body.as_bytes());
        assert_eq!(body_id(&message[guidance.len()..]), body_id(body));
    }
}
