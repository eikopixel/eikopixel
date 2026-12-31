//! Eikogram GIF codec: pure-Rust first-frame decode and single-frame indexed
//! encode over the [`eikopixel`] raster super-model.
//!
//! * [`decode`] decodes the first frame of a GIF stream (composited onto the
//!   logical-screen canvas) to an RGBA-8 surface, returning a [`LossReport`]
//!   that records animated streams reduced to their first frame and metadata
//!   not carried by the surface;
//! * [`encode`] encodes a surface as a single-frame GIF with an exact palette
//!   when the surface has at most 256 (255 with transparency) colours, or a
//!   deterministic NeuQuant-quantised palette otherwise, returning the stream
//!   and a [`LossReport`] recording palette quantisation, alpha binarisation,
//!   bit-depth reduction and dropped metadata;
//! * [`Gif`] is the decoded-frame model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits and limitations
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. Animated GIFs decode their first frame only; encoding
//! produces a single-frame GIF (no animation); GIF transparency is 1-bit.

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
/// Maximum RGBA frame buffer size accepted by the decoder (256 MiB).
pub const MAX_FRAME_BYTES: u64 = MAX_PIXELS * 4;

/// GIF encoding options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EncodeOptions {
    /// NeuQuant sampling factor from 1 (best quality, slowest) to 30
    /// (fastest). Default 10. Only used when the palette must be quantised.
    pub speed: u8,
    /// Alpha value below which a pixel becomes the transparent index, from 1
    /// to 255. Default 128. Pixels at or above the threshold are opaque.
    pub alpha_threshold: u8,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self {
            speed: 10,
            alpha_threshold: 128,
        }
    }
}

/// A decoded GIF frame: dimensions, RGBA-8 pixels, ICC profile and the decode
/// loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gif {
    pub width: u32,
    pub height: u32,
    /// Tightly packed RGBA-8 pixels composited onto the logical screen.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Gif {
    /// Decode the first frame of a GIF stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode the first frame of a GIF stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Gif::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a single-frame GIF stream and report the losses
/// incurred.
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
