//! A service's position-rows record (carrick#3086): the compiler walk's rows
//! file, stored as its own object beside the index blob, byte for byte.
//!
//! A scan that carries a service, or a pull request scan that re-reads one,
//! can take main's rows instead of walking the service again, when the rows
//! are exactly what a walk would write ([`crate::position_rows::kept_rows`]).
//! Like the type-reach record ([`super::type_reach`]) it is never inside the
//! blob, which every blob reader loads whole; the blob names it with
//! [`PositionRowsRef`], set by the store only after the object is written
//! and checked. Unlike it, the bytes are the walk's own file: nothing is
//! added inside, and the two strings that say what walked it ride beside the
//! digest. The wire is pinned in carrick-cloud `lambdas/check-or-upload/
//! record_kinds.ts`.

use super::ScannerBuild;
use serde::{Deserialize, Serialize};
use std::io::BufRead;
use std::path::Path;

/// The largest gzipped record either side stores. Over it the scanner stores
/// none and says so; the cloud refuses the stamp.
pub const POSITION_ROWS_CAP_BYTES: usize = 32 * 1024 * 1024;

/// What a blob says about its service's rows: the gzipped object's
/// lowercase-hex SHA-256 and length as stored, and the two lines of the
/// walk's `.at` record ([`crate::position_rows::record_walked_at`]).
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct PositionRowsRef {
    pub sha256: String,
    pub bytes: u64,
    /// `.at` line 1: the build that walked, `<version> <commit>`.
    pub walked_by: String,
    /// `.at` line 2: the commit whose inputs the walk was of (40 hex).
    pub walked_at: String,
}

/// A record as it is stored: the gzipped bytes and the reference that names
/// them, carried beside the service's blob to its store.
#[derive(Debug, Clone, PartialEq)]
pub struct PositionRowsObject {
    gz: Vec<u8>,
    reference: PositionRowsRef,
    /// The rows file's own file count, for the store's log line; 0 when its
    /// header does not read.
    files: usize,
}

/// Why a rows file is not sent as a record.
#[derive(Debug, PartialEq, Eq)]
pub enum NotSent {
    /// This build is unstamped or from a dirty tree: nothing says which code
    /// walked the rows.
    UnstampedBuild,
    /// The walk wrote no record of what it was a walk of (a dirty tree).
    NoWalkRecord,
    /// The rows file cannot be read.
    Unreadable(String),
    /// The gzipped file is over [`POSITION_ROWS_CAP_BYTES`].
    OverCap(usize),
}

impl PositionRowsObject {
    /// The record for a rows file a walk wrote, read with its `.at` record.
    /// `build` is the running binary's ([`ScannerBuild::current`]); only a
    /// stamped, clean build sends.
    pub fn from_walk(rows: &Path, build: Option<&ScannerBuild>) -> Result<Self, NotSent> {
        if !build.is_some_and(|build| !build.dirty) {
            return Err(NotSent::UnstampedBuild);
        }
        let record = std::fs::read_to_string(crate::position_rows::walked_at_path(rows))
            .map_err(|_| NotSent::NoWalkRecord)?;
        let mut lines = record.lines();
        let (Some(walked_by), Some(walked_at)) = (lines.next(), lines.next()) else {
            return Err(NotSent::NoWalkRecord);
        };
        let gz = std::fs::read(rows).map_err(|e| NotSent::Unreadable(e.to_string()))?;
        if gz.len() > POSITION_ROWS_CAP_BYTES {
            return Err(NotSent::OverCap(gz.len()));
        }
        Ok(Self::new(gz, walked_by, walked_at))
    }

    /// A record from bytes already checked against `reference`'s digest
    /// (a stored object read back for a restamp), with its stored strings.
    pub fn from_stored(gz: Vec<u8>, reference: &PositionRowsRef) -> Self {
        Self::new(gz, &reference.walked_by, &reference.walked_at)
    }

    fn new(gz: Vec<u8>, walked_by: &str, walked_at: &str) -> Self {
        let (sha256, bytes) = crate::analysis_job::digest(&gz);
        let files = header_files(&gz).unwrap_or(0);
        Self {
            gz,
            reference: PositionRowsRef {
                sha256,
                bytes: bytes as u64,
                walked_by: walked_by.to_string(),
                walked_at: walked_at.to_string(),
            },
            files,
        }
    }

    /// The bytes to store.
    pub fn gz(&self) -> &[u8] {
        &self.gz
    }

    /// What the blob names the stored bytes by.
    pub fn reference(&self) -> &PositionRowsRef {
        &self.reference
    }

    /// How many source files the rows cover.
    pub fn files(&self) -> usize {
        self.files
    }
}

/// The file count in a rows file's header line, read without decompressing
/// the rest.
fn header_files(gz: &[u8]) -> Option<usize> {
    let mut first = String::new();
    std::io::BufReader::new(flate2::read::GzDecoder::new(gz))
        .read_line(&mut first)
        .ok()?;
    serde_json::from_str::<crate::position_rows::Header>(&first)
        .ok()
        .map(|header| header.files)
}

/// Whether stored bytes are what `expected` names: the digest and length
/// the blob carries. The bytes are not parsed: the walk's reader does that
/// ([`crate::position_rows::kept_rows`]).
pub fn position_rows_match(stored: &[u8], expected: &PositionRowsRef) -> bool {
    let (sha256, bytes) = crate::analysis_job::digest(stored);
    bytes as u64 == expected.bytes && sha256 == expected.sha256
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn clean() -> ScannerBuild {
        ScannerBuild {
            commit: "a".repeat(40),
            dirty: false,
        }
    }

    /// A rows file with a header naming `files` files, and its `.at` record.
    fn walked(dir: &Path, files: usize, record: Option<(&str, &str)>) -> std::path::PathBuf {
        let path = dir.join("api.jsonl.gz");
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        writeln!(
            encoder,
            r#"{{"v":7,"typescript":"5.0.0","service":"api","files":{files}}}"#
        )
        .unwrap();
        std::fs::write(&path, encoder.finish().unwrap()).unwrap();
        if let Some((by, at)) = record {
            std::fs::write(
                crate::position_rows::walked_at_path(&path),
                format!("{by}\n{at}\n"),
            )
            .unwrap();
        }
        path
    }

    #[test]
    fn a_walked_file_is_sent_byte_for_byte_with_its_record_strings() {
        let dir = tempfile::tempdir().unwrap();
        let at = "b".repeat(40);
        let rows = walked(dir.path(), 3, Some(("0.3.198 abc", &at)));
        let object = PositionRowsObject::from_walk(&rows, Some(&clean())).unwrap();
        assert_eq!(object.gz(), std::fs::read(&rows).unwrap());
        assert_eq!(object.files(), 3);
        let reference = object.reference();
        assert_eq!(reference.bytes, object.gz().len() as u64);
        assert_eq!(reference.sha256.len(), 64);
        assert_eq!(reference.walked_by, "0.3.198 abc");
        assert_eq!(reference.walked_at, at);
        assert!(position_rows_match(object.gz(), reference));
    }

    #[test]
    fn a_dirty_or_unstamped_build_or_a_walk_without_a_record_sends_none() {
        let dir = tempfile::tempdir().unwrap();
        let at = "b".repeat(40);
        let rows = walked(dir.path(), 1, Some(("0.3.198 abc", &at)));
        let dirty = ScannerBuild {
            dirty: true,
            ..clean()
        };
        assert_eq!(
            PositionRowsObject::from_walk(&rows, Some(&dirty)),
            Err(NotSent::UnstampedBuild)
        );
        assert_eq!(
            PositionRowsObject::from_walk(&rows, None),
            Err(NotSent::UnstampedBuild)
        );
        let bare = tempfile::tempdir().unwrap();
        let no_record = walked(bare.path(), 1, None);
        assert_eq!(
            PositionRowsObject::from_walk(&no_record, Some(&clean())),
            Err(NotSent::NoWalkRecord)
        );
    }

    #[test]
    fn bytes_that_disagree_with_the_reference_do_not_match() {
        let dir = tempfile::tempdir().unwrap();
        let at = "b".repeat(40);
        let rows = walked(dir.path(), 1, Some(("0.3.198 abc", &at)));
        let object = PositionRowsObject::from_walk(&rows, Some(&clean())).unwrap();
        let mut wrong_digest = object.reference().clone();
        wrong_digest.sha256 = "0".repeat(64);
        assert!(!position_rows_match(object.gz(), &wrong_digest));
        let mut wrong_length = object.reference().clone();
        wrong_length.bytes += 1;
        assert!(!position_rows_match(object.gz(), &wrong_length));
    }

    #[test]
    fn the_reference_writes_the_pinned_names() {
        let reference = PositionRowsRef {
            sha256: "ab".repeat(32),
            bytes: 912,
            walked_by: "0.3.198 abc".to_string(),
            walked_at: "c".repeat(40),
        };
        let json = serde_json::to_value(&reference).unwrap();
        for key in ["sha256", "bytes", "walked_by", "walked_at"] {
            assert!(json.get(key).is_some(), "{key} missing from {json}");
        }
        assert_eq!(
            serde_json::from_value::<PositionRowsRef>(json).unwrap(),
            reference
        );
    }
}
