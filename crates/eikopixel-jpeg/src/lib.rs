//! Eikogram JPEG codec: pure-Rust JPEG decode and encode over the
//! [`eikopixel`] raster super-model.
//!
//! The crate projects between JPEG streams and [`eikopixel::Surface`]:
//!
//! * [`decode`] decodes a JPEG stream to its native layout — RGB-8 for colour
//!   JPEGs, gray-8 for grayscale JPEGs, CMYK-8 for four-component JPEGs — and
//!   returns a [`LossReport`] recording the lossy compression, chroma
//!   subsampling and any metadata that is not carried;
//! * [`encode`] encodes a surface with configurable quality and chroma
//!   subsampling, returning the stream and a [`LossReport`] recording the
//!   lossy compression, dropped alpha channel, chroma subsampling and reduced
//!   bit depth;
//! * [`Jpeg`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total, matching the decoder's safety limits. Streams are decoded
//! in strict mode so truncated or non-conformant data is refused rather than
//! silently guessed.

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

/// Chroma subsampling used when encoding colour JPEGs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ChromaSubsampling {
    /// 4:4:4 — no chroma subsampling.
    R444,
    /// 4:2:2 — chroma halved horizontally.
    R422,
    /// 4:2:0 — chroma halved horizontally and vertically.
    R420,
}

impl ChromaSubsampling {
    /// The human-readable sampling label used in loss messages.
    pub fn label(self) -> &'static str {
        match self {
            Self::R444 => "4:4:4",
            Self::R422 => "4:2:2",
            Self::R420 => "4:2:0",
        }
    }
}

/// JPEG encoding options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodeOptions {
    /// Quality from 1 (lowest) to 100 (highest). Default 85.
    pub quality: u8,
    /// Chroma subsampling for RGB inputs. Default 4:2:0. Ignored for
    /// grayscale and CMYK inputs.
    pub chroma_subsampling: ChromaSubsampling,
    /// Write a progressive JPEG. Default false (baseline).
    pub progressive: bool,
    /// Build optimized Huffman tables. Default true.
    pub optimize_huffman_tables: bool,
    /// Insert restart markers every `n` MCUs, when set.
    pub restart_interval: Option<u16>,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            quality: 85,
            chroma_subsampling: ChromaSubsampling::R420,
            progressive: false,
            optimize_huffman_tables: true,
            restart_interval: None,
        }
    }
}

/// A decoded JPEG image: dimensions, native pixel layout, ICC profile and the
/// decode loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Jpeg {
    pub width: u32,
    pub height: u32,
    /// `Rgb8`, `Gray8` or `Cmyk8`.
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Jpeg {
    /// Decode a JPEG stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a JPEG stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Jpeg::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a JPEG stream and report the losses incurred.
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
