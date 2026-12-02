//! The one gate in front of every command that scans a repository (carrick#5321).
//!
//! Carrick builds the index in the cloud. A developer's machine gets it as the
//! hosted copy (`carrick refresh`) and never scans a repository itself. The
//! scans still exist for the machines that build or test the index: the cloud
//! runner, the replay box's kits, this repo's CI and tests. Those set
//! [`ENV`] to `1`; nothing a customer runs does. Without it, `index`,
//! `resume` (and so `index --dispatch`), the hidden `__local-index` and the
//! bare `carrick <path>` scan refuse with [`REFUSAL`] before they write
//! anything, log anything or spawn anything.
//!
//! Edit-time checks are not scans of a repository and are not gated: the
//! re-check after an edit and `check --changed` (owner ruling, 2026-12-02).

/// The internal variable a scanning command must find set to `1`.
pub const ENV: &str = "CARRICK_INTERNAL_SCAN";

/// What a refused scan says, after `carrick <command>: `. Customer-facing:
/// worded by the copy pass.
pub const REFUSAL: &str = "Carrick builds your index in the cloud and does not scan this machine. \
                           Run `carrick refresh` to download it.";

/// Whether this process may scan a repository.
pub fn allowed() -> bool {
    std::env::var(ENV).as_deref() == Ok("1")
}
