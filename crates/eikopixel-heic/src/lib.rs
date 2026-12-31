//! Eikogram HEIC codec: pure-Rust HEIC (HEVC-coded HEIF) decode and encode
//! over the [`eikopixel`] raster super-model.
//!
//! The crate projects between HEIC streams and [`eikopixel::Surface`]:
//!
//! * [`decode`] decodes the primary image of a HEIC stream to its native
//!   layout — RGB-8 when the stream carries no alpha channel, RGBA-8 when it
//!   does — and returns a [`LossReport`] recording lossy compression (lossless
//!   GBR streams are recognised), any bit-depth reduction from 10-bit sources,
//!   an image sequence reduced to its first frame, and metadata not carried by
//!   the surface;
//! * [`encode`] encodes a surface as HEIC in YCbCr 4:2:0, 4:2:2, 4:4:4 or
//!   lossless GBR, returning the stream and a [`LossReport`] recording the
//!   lossy compression, chroma subsampling, reduced bit depth and colour space
//!   conversion;
//! * [`Heic`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-jpeg` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. Decoding and encoding are provided by `heifer`'s pure-Rust
//! HEVC decoder and encoder, with no C/libheif dependency.
//!
//! # Limitations
//!
//! * Encoding writes 8-bit streams; 16-bit surfaces are reduced to 8-bit with
//!   a [`loss::BIT_DEPTH_REDUCED`] entry.
//! * AV1-coded AVIF streams are refused as unsupported; use `eikopixel-avif`.
//! * Lossless streams that also carry an ICC profile are not recognised as
//!   lossless on decode because the container then has no identity matrix to
//!   inspect.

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

/// Chroma format and coding mode used when encoding HEIC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChromaFormat {
    /// YCbCr 4:2:0, the usual lossy HEIC photo. Default.
    #[default]
    Ycbcr420,
    /// YCbCr 4:2:2, chroma halved horizontally.
    Ycbcr422,
    /// YCbCr 4:4:4, full-resolution chroma.
    Ycbcr444,
    /// GBR 4:4:4 without transform or quantisation: lossless.
    Lossless,
}

impl ChromaFormat {
    /// The human-readable sampling label used in loss messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::Ycbcr420 => "4:2:0",
            Self::Ycbcr422 => "4:2:2",
            Self::Ycbcr444 => "4:4:4",
            Self::Lossless => "lossless",
        }
    }
}

/// Encoding speed / compression trade-off.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EncodeSpeed {
    /// Faster encoding, larger files.
    Fast,
    /// Balanced speed and compression efficiency. Default.
    #[default]
    Medium,
    /// Thorough search, smaller files, slower encoding.
    Slow,
}

/// HEIC encoding options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodeOptions {
    /// Lossy quality from 0 (smallest files) to 100 (best quality). Default
    /// 80. Ignored for [`ChromaFormat::Lossless`].
    pub quality: u8,
    /// Chroma format and coding mode. Default [`ChromaFormat::Ycbcr420`].
    pub chroma_format: ChromaFormat,
    /// Encoder speed preset. Default [`EncodeSpeed::Medium`].
    pub speed: EncodeSpeed,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            quality: 80,
            chroma_format: ChromaFormat::Ycbcr420,
            speed: EncodeSpeed::Medium,
        }
    }
}

/// A decoded HEIC image: dimensions, native pixel layout, ICC profile and the
/// decode loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heic {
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

impl Heic {
    /// Decode a HEIC stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a HEIC stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Heic::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a HEIC stream and report the losses incurred.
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
