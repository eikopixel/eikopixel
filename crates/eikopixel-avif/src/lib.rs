//! Eikogram AVIF codec: pure-Rust AVIF decode and encode over the
//! [`eikopixel`] raster super-model.
//!
//! The crate projects between AVIF (AV1 Image File Format) streams and
//! [`eikopixel::Surface`]:
//!
//! * [`decode`] decodes an AVIF stream to its native layout — RGB-8 when the
//!   stream carries no alpha channel, RGBA-8 when it does — and returns a
//!   [`LossReport`] recording the lossy compression, any bit-depth reduction
//!   from 10/12-bit sources, an image sequence reduced to its primary still
//!   image, and metadata not carried by the surface;
//! * [`encode`] encodes a surface as AVIF with configurable quality and
//!   encoder speed, returning the stream and a [`LossReport`] recording the
//!   lossy compression, any dropped ICC profile, reduced bit depth and colour
//!   space conversion;
//! * [`Avif`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-jpeg` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total, matching the phase-1 codec crates. The decoder is
//! `heifer`'s pure-Rust AV1 decoder and the encoder is `ravif` over `rav1e`;
//! both are pure Rust with no C toolchain dependency (the `rav1e` assembly
//! features are disabled).
//!
//! # Limitations
//!
//! * The encoder always produces lossy AVIF (no lossless mode), in 8-bit
//!   depth; 16-bit surfaces are reduced to 8-bit with a
//!   [`loss::BIT_DEPTH_REDUCED`] entry.
//! * ICC profiles are not embedded by the encoder; a surface carrying one
//!   records [`loss::METADATA_DROPPED`].
//! * Animated AVIF image sequences (`.avis`) are not decoded; a HEIF file that
//!   carries both a still primary image and a sequence track decodes its
//!   primary image and records [`loss::ANIMATION_FIRST_FRAME_ONLY`].

mod decode;
pub mod eikopixel;
mod encode;
mod error;
pub mod loss;

pub use error::Error;

use ::eikopixel::{IccProfile, LossReport, Surface, ToSurface};

/// Maximum accepted image width or height, in pixels.
pub const MAX_DIMENSION: u32 = 16_384;
/// Maximum accepted total pixel count.
pub const MAX_PIXELS: u64 = 64 * 1024 * 1024;
/// Maximum number of bytes of ICC profile metadata retained while decoding.
pub const MAX_METADATA_BYTES: u32 = 16 * 1024 * 1024;

/// AVIF encoding options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodeOptions {
    /// Lossy quality from 1 (lowest) to 100 (highest). Default 80.
    pub quality: u8,
    /// Encoder speed from 1 (slowest, best compression) to 10 (fastest).
    /// Default 6.
    pub speed: u8,
    /// Quality for the alpha channel from 1 to 100. Default 80. Ignored for
    /// images without transparency.
    pub alpha_quality: u8,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            quality: 80,
            speed: 6,
            alpha_quality: 80,
        }
    }
}

/// A decoded AVIF image: dimensions, native pixel layout, ICC profile and the
/// decode loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Avif {
    pub width: u32,
    pub height: u32,
    /// `Rgb8` when the stream has no alpha channel, `Rgba8` otherwise.
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Avif {
    /// Decode an AVIF stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode an AVIF stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Avif::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as an AVIF stream and report the losses incurred.
pub fn encode(surface: &Surface, options: &EncodeOptions) -> Result<(Vec<u8>, LossReport), Error> {
    encode::encode_surface(surface, options)
}

pub(crate) fn validate_dimensions(width: u32, height: u32) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::Format(format!(
            "zero image dimension ({width}x{height})"
        )));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(Error::LimitsExceeded(format!(
            "{width}x{height} exceeds the maximum {MAX_DIMENSION} pixels per side"
        )));
    }
    let pixels = u64::from(width) * u64::from(height);
    if pixels > MAX_PIXELS {
        return Err(Error::LimitsExceeded(format!(
            "{pixels} pixels exceeds the maximum {MAX_PIXELS}"
        )));
    }
    Ok(())
}
