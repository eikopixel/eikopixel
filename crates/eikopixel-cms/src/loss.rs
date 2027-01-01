//! Stable loss codes recorded in [`eikopixel::LossReport`] entries.
//!
//! Every entry recorded by the Surface colour helpers begins with one of these
//! codes, optionally followed by `": "` and a human-readable detail. Use
//! [`has_loss`] to test a report for a code.

use eikopixel::LossReport;

/// The surface carries no ICC profile; a built-in profile was assumed from
/// its [`eikopixel::ColorSpace`] (or the conversion was refused when the
/// colour space is unspecified). The detail names the assumed profile.
pub const PROFILE_MISSING: &str = "profile_missing";

/// The embedded ICC profile is not valid ICC data (truncated, wrong
/// signature, or malformed).
pub const PROFILE_INVALID: &str = "profile_invalid";

/// The profile or profile pair cannot perform the requested conversion: an
/// unsupported colour space or feature, a channel-count mismatch with the
/// surface layout, or a destination the profile has no path to.
pub const PROFILE_UNSUPPORTED: &str = "profile_unsupported";

/// Pixels were converted between colour spaces (for example CMYK to sRGB or
/// gray to RGB).
pub const COLORSPACE_CONVERTED: &str = "colorspace_converted";

/// 16-bit channels were reduced to 8 bits.
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";

/// An alpha channel was present and is not represented in the converted
/// surface.
pub const ALPHA_DROPPED: &str = "alpha_dropped";

/// Indexed pixels were expanded through the palette into colour channels.
pub const PALETTE_EXPANDED: &str = "palette_expanded";

/// Whether `report` contains an entry for the given loss code.
pub fn has_loss(report: &LossReport, code: &str) -> bool {
    report
        .losses()
        .iter()
        .any(|entry| entry == code || entry.starts_with(&format!("{code}:")))
}
