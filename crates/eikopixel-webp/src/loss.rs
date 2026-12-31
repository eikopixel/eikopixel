//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry begins with one of these codes, optionally followed by `": "`
//! and a human-readable detail. Use [`has_loss`] to test a report for a code.

use ::eikopixel::LossReport;

/// WebP lossy (VP8) compression approximates the source pixels.
pub const LOSSY_COMPRESSION: &str = "lossy_compression";

/// An animated WebP was reduced to its first frame.
pub const ANIMATION_FIRST_FRAME_ONLY: &str = "animation_first_frame_only";

/// Metadata carried by the source was not represented.
pub const METADATA_DROPPED: &str = "metadata_dropped";

/// 16-bit channels were reduced to 8-bit.
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";

/// A non-RGB colour space was converted to RGB.
pub const COLORSPACE_CONVERTED: &str = "colorspace_converted";

/// Whether `report` contains an entry for the given loss code.
pub fn has_loss(report: &LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}
