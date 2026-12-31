//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry begins with one of these codes, optionally followed by `": "`
//! and a human-readable detail. Use [`has_loss`] to test a report for a code.

use ::eikopixel::LossReport;

/// An animated GIF was reduced to its first frame.
pub const ANIMATION_FIRST_FRAME_ONLY: &str = "animation_first_frame_only";

/// The surface's colours did not fit a 256-entry GIF palette and were
/// quantised.
pub const PALETTE_QUANTISATION: &str = "palette_quantisation";

/// Semi-transparent alpha was reduced to GIF's 1-bit transparency.
pub const ALPHA_BINARIZED: &str = "alpha_binarized";

/// Metadata carried by the source or surface was not represented.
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
