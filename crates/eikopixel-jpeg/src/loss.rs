//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry begins with one of these codes, optionally followed by `": "`
//! and a human-readable detail. Use [`has_loss`] to test a report for a code.

use ::eikopixel::LossReport;

/// JPEG is a lossy format: encoded or decoded pixels approximate the source.
pub const LOSSY_COMPRESSION: &str = "lossy_compression";

/// An alpha channel present on the surface was dropped (JPEG has no alpha).
pub const ALPHA_DROPPED: &str = "alpha_dropped";

/// Chroma channels were subsampled (4:2:0 / 4:2:2 / 4:4:0).
pub const CHROMA_SUBSAMPLING: &str = "chroma_subsampling";

/// Metadata carried by the source or surface was not represented.
pub const METADATA_DROPPED: &str = "metadata_dropped";

/// 16-bit channels were reduced to 8-bit.
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";

/// Whether `report` contains an entry for the given loss code.
pub fn has_loss(report: &LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}
