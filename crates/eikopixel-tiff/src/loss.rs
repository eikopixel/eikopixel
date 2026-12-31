//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry begins with one of these codes, optionally followed by `": "`
//! and a human-readable detail. Use [`has_loss`] to test a report for a code.

use ::eikopixel::LossReport;

/// A multi-page TIFF was reduced to its first page.
pub const MULTI_PAGE_FIRST_PAGE_ONLY: &str = "multi_page_first_page_only";

/// 16-bit channels were reduced to 8-bit.
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";

/// Metadata carried by the source was not represented.
pub const METADATA_DROPPED: &str = "metadata_dropped";

/// Associated (premultiplied) alpha samples were passed through without
/// unpremultiplication.
pub const ASSOCIATED_ALPHA: &str = "associated_alpha";

/// Whether `report` contains an entry for the given loss code.
pub fn has_loss(report: &LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}
