//! Eikogram TIFF codec: pure-Rust baseline TIFF decode and encode over the
//! [`eikopixel`] raster super-model.
//!
//! * [`decode`] decodes the first page of a TIFF stream into its native
//!   layout — 8-bit RGB, RGBA, gray, gray+alpha or CMYK, with 16-bit samples
//!   reduced to 8-bit and reported — returning a [`LossReport`] recording
//!   multi-page truncation, bit-depth reduction, associated alpha and
//!   undecodable metadata;
//! * [`encode`] writes uncompressed, LZW or Deflate TIFF from a surface,
//!   returning the stream and a [`LossReport`];
//! * [`Tiff`] is the decoded-page model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side, [`MAX_PIXELS`]
//! pixels in total, a [`MAX_DECODE_BYTES`] decoded buffer, a
//! [`MAX_INTERMEDIATE_BYTES`] strip/tile buffer and [`MAX_METADATA_BYTES`] per
//! IFD tag value. Multi-page TIFFs decode their first page only; palette,
//! YCbCr, Lab, CMYKA and floating-point TIFFs are not supported.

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
/// Maximum decoded image buffer size accepted by the reader (256 MiB).
pub const MAX_DECODE_BYTES: u64 = 256 * 1024 * 1024;
/// Maximum intermediate strip/tile buffer size accepted by the reader (64 MiB).
pub const MAX_INTERMEDIATE_BYTES: u64 = 64 * 1024 * 1024;
/// Maximum IFD tag value size accepted by the reader (16 MiB).
pub const MAX_METADATA_BYTES: u32 = 16 * 1024 * 1024;

/// TIFF compression scheme used when encoding.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum TiffCompression {
    /// No compression (baseline TIFF).
    #[default]
    Uncompressed,
    /// LZW compression.
    Lzw,
    /// Deflate (zlib) compression.
    Deflate,
}

/// TIFF encoding options.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EncodeOptions {
    /// Compression scheme. Default uncompressed.
    pub compression: TiffCompression,
}

/// A decoded TIFF page: dimensions, native pixel layout, ICC profile and the
/// decode loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tiff {
    pub width: u32,
    pub height: u32,
    /// `Rgb8`, `Rgba8`, `Gray8`, `GrayAlpha8` or `Cmyk8`.
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Tiff {
    /// Decode the first page of a TIFF stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode the first page of a TIFF stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Tiff::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a TIFF stream and report the losses incurred.
pub fn encode(surface: &Surface, options: &EncodeOptions) -> Result<(Vec<u8>, LossReport), Error> {
    encode::encode_surface(surface, options.compression)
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
