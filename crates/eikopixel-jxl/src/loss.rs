//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry begins with one of these codes, optionally followed by `": "`
//! and a human-readable detail. Use [`has_loss`] to test a report for a code.

use ::eikopixel::LossReport;

/// Lossy JPEG XL compression (VarDCT, or an XYB-coded frame) approximates the
/// source pixels; also recorded on encode when `distance > 0`.
pub const LOSSY_COMPRESSION: &str = "lossy_compression";

/// 16-bit channels were reduced to 8-bit.
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";

/// Metadata carried by the source or surface was not represented.
pub const METADATA_DROPPED: &str = "metadata_dropped";

/// A colour space (for example CMYK) was converted to RGB.
pub const COLORSPACE_CONVERTED: &str = "colorspace_converted";

/// An animated JPEG XL image was reduced to its first keyframe.
pub const ANIMATION_FIRST_FRAME_ONLY: &str = "animation_first_frame_only";

/// An alpha channel present on the stream was dropped (for example a CMYKA
/// stream decoded to a CMYK-8 surface).
pub const ALPHA_DROPPED: &str = "alpha_dropped";

/// Whether `report` contains an entry for the given loss code.
pub fn has_loss(report: &LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}
