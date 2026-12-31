//! Eikogram JPEG XL codec: pure-Rust JPEG XL decode and encode over the
//! [`eikopixel`] raster super-model.
//!
//! The crate projects between JPEG XL streams and [`eikopixel::Surface`]:
//!
//! * [`decode`] decodes the first frame of a JPEG XL stream — bare codestream
//!   or ISOBMFF container — to its native layout: 8-bit or 16-bit gray, gray +
//!   alpha, RGB or RGBA, and CMYK-8 for CMYK colour encodings. It returns a
//!   [`LossReport`] recording lossy compression (VarDCT or XYB-coded frames),
//!   an animation reduced to its first keyframe, reduced bit depth, dropped
//!   alpha and metadata not carried by the surface;
//! * [`encode`] encodes a surface losslessly at distance 0 (the default) or
//!   with lossy VarDCT compression at a positive butteraugli distance,
//!   returning the stream and a [`LossReport`] recording the lossy
//!   compression, dropped ICC profile, reduced bit depth and colour space
//!   conversion;
//! * [`Jxl`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-jpeg` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. Decoding is `jxl-oxide`, a pure-Rust JPEG XL decoder;
//! encoding is `jixel`, a pure-Rust JPEG XL encoder supporting lossless
//! Modular and lossy VarDCT coding. (`jxl-encoder`, the other pure-Rust
//! encoder, is licensed AGPL-3.0-only or commercial and is therefore not a
//! permissible dependency.)
//!
//! # Limitations
//!
//! * The encoder writes single-frame images only and does not embed ICC
//!   profiles; a surface carrying one records [`loss::METADATA_DROPPED`].
//! * 16-bit surfaces are reduced to 8-bit on encode with a
//!   [`loss::BIT_DEPTH_REDUCED`] entry; on decode, streams deeper than 8 bits
//!   produce 16-bit surfaces.
//! * The encoder disables the encoder's function-field coding because
//!   `jxl-oxide` 0.12.6 does not decode that syntax correctly.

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

/// Maximum encoder effort accepted by [`EncodeOptions::effort`].
pub const MAX_EFFORT: u8 = 6;

/// JPEG XL encoding options.
#[derive(Clone, Debug, PartialEq)]
pub struct EncodeOptions {
    /// Butteraugli distance. `0.0` (the default) encodes losslessly through
    /// the Modular coder; a positive value encodes lossily through VarDCT.
    pub distance: f32,
    /// Encoder effort from 0 (fastest) to [`MAX_EFFORT`] (slowest, best
    /// compression). Default 2.
    pub effort: u8,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            distance: 0.0,
            effort: 2,
        }
    }
}

/// A decoded JPEG XL image: dimensions, native pixel layout, ICC profile and
/// the decode loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jxl {
    pub width: u32,
    pub height: u32,
    /// `Rgb8`, `Rgba8`, `Gray8`, `GrayAlpha8`, `Rgb16`, `Rgba16`, `Gray16`,
    /// `GrayAlpha16` or `Cmyk8`.
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Jxl {
    /// Decode a JPEG XL stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a JPEG XL stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Jxl::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a JPEG XL stream and report the losses incurred.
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
