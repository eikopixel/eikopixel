//! Eikogram WebP codec: pure-Rust static WebP decode and encode over the
//! [`eikopixel`] raster super-model.
//!
//! * [`decode`] decodes a WebP stream (lossy VP8 or lossless VP8L) to its
//!   native layout — RGB-8 when the stream has no alpha, RGBA-8 when it does —
//!   returning a [`LossReport`] recording lossy compression, animated streams
//!   reduced to their first frame, and metadata not carried by the surface;
//! * [`encode`] encodes a surface as lossless or lossy WebP with configurable
//!   quality, returning the stream and a [`LossReport`] recording the losses
//!   incurred;
//! * [`Webp`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. Animated WebP streams decode their first frame only;
//! encoding produces a single static image.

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
/// Maximum number of bytes of metadata chunks read while decoding.
pub const MAX_METADATA_BYTES: u32 = 16 * 1024 * 1024;

/// WebP encoding options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodeOptions {
    /// Encode with lossy VP8 compression. Default false (lossless VP8L).
    pub lossy: bool,
    /// Lossy quality from 0 (lowest) to 100 (highest). Default 90. Ignored
    /// when `lossy` is false.
    pub quality: u8,
    /// Use the lossless predictor transform. Default true.
    pub use_predictor_transform: bool,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            lossy: false,
            quality: 90,
            use_predictor_transform: true,
        }
    }
}

/// A decoded WebP image: dimensions, native pixel layout, ICC profile and the
/// decode loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Webp {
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

impl Webp {
    /// Decode a WebP stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a WebP stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Webp::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a WebP stream and report the losses incurred.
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
