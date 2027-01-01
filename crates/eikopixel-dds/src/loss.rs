//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry begins with one of these codes, optionally followed by `": "`
//! and a human-readable detail. Use [`has_loss`] to test a report for a code.

use ::eikopixel::LossReport;

/// An alpha channel present on the surface was dropped.
pub const ALPHA_DROPPED: &str = "alpha_dropped";

/// 16-bit channels were reduced to 8-bit.
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";

/// A non-RGB colour space was converted to RGB.
pub const COLORSPACE_CONVERTED: &str = "colorspace_converted";

/// Metadata carried by the source or surface was not represented.
pub const METADATA_DROPPED: &str = "metadata_dropped";

/// Only the top mip level was decoded; lower levels were not represented.
pub const MIP_LEVELS_DROPPED: &str = "mip_levels_dropped";

/// Whether `report` contains an entry for the given loss code.
pub fn has_loss(report: &LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}
