//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry begins with one of these codes, optionally followed by `": "`
//! and a human-readable detail. Use [`has_loss`] to test a report for a code.

use ::eikopixel::LossReport;

/// HEIC lossy compression approximates the source pixels.
pub const LOSSY_COMPRESSION: &str = "lossy_compression";

/// An alpha channel present on the surface was dropped. HEIC encoding and
/// decoding both carry alpha, so this crate does not normally emit it; the
/// code is kept for callers matching the phase-1 loss vocabulary.
pub const ALPHA_DROPPED: &str = "alpha_dropped";

/// Chroma channels were subsampled (4:2:0 / 4:2:2).
pub const CHROMA_SUBSAMPLING: &str = "chroma_subsampling";

/// 10/16-bit channels were reduced to 8-bit.
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";

/// Metadata carried by the source or surface was not represented.
pub const METADATA_DROPPED: &str = "metadata_dropped";

/// A colour space (for example CMYK) was converted to RGB.
pub const COLORSPACE_CONVERTED: &str = "colorspace_converted";

/// An image sequence was reduced to its first frame.
pub const ANIMATION_FIRST_FRAME_ONLY: &str = "animation_first_frame_only";

/// Whether `report` contains an entry for the given loss code.
pub fn has_loss(report: &LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}
