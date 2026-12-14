//! Begone core: the platform-independent analysis engine.
//!
//! Windows-specific collectors (registry, Prefetch, Steam paths) live in the
//! `begone-cli` crate and produce a [`model::SystemSnapshot`]. Everything that
//! decides *what is safe to reclaim and why* lives here so it can be tested on
//! any OS.

pub mod activity;
pub mod analyze;
pub mod bam;
pub mod cache;
pub mod format;
pub mod inventory;
pub mod launchers;
pub mod model;
pub mod normalize;
pub mod owner;
pub mod paths;
pub mod prefetch;
pub mod protect;
pub mod quarantine;
pub mod report;
pub mod steam;
pub mod userassist;
pub mod vdf;
pub mod walk;
pub mod xpress;

pub use analyze::{analyze, AnalyzeOptions};
pub use model::*;
pub use report::{Finding, FindingKind, Report, SuggestedAction};
