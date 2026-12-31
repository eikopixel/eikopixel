//! Eikogram BMP codec: pure-Rust 24/32-bit BMP file decode and encode over
//! the [`eikopixel`] raster super-model.
//!
//! The crate owns the 14-byte BMP file header and its BITMAPINFOHEADER /
//! BITMAPV4HEADER layouts; the DIB body is deliberately handled here for the
//! BMP container rather than delegated to `eikopixel-dib`, so a BMP file is
//! never mistaken for a bare DIB stream.
//!
//! * [`decode`] decodes 24-bit BI_RGB RGB and 32-bit BI_RGB / BI_BITFIELDS
//!   RGBA bitmaps (bottom-up or top-down), returning the surface and a
//!   [`LossReport`];
//! * [`encode`] writes 24-bit BI_RGB RGB or 32-bit BITMAPV4HEADER
//!   BI_BITFIELDS RGBA bitmaps, returning the stream and a [`LossReport`];
//! * [`Bmp`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits and limitations
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. Only 24-bit and 32-bit uncompressed/bitfield BMPs are
//! supported: 1/4/8/16-bit, RLE, JPEG/PNG-embedded BMPs and palette bitmaps
//! are refused as unsupported.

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

/// Output pixel depth chosen when encoding BMP.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum BmpBitDepth {
    /// 24-bit RGB for opaque surfaces, 32-bit RGBA when any pixel is not
    /// opaque.
    #[default]
    Auto,
    /// Force 24-bit BI_RGB RGB (drops any alpha channel).
    Rgb24,
    /// Force 32-bit BITMAPV4HEADER BI_BITFIELDS RGBA.
    Rgba32,
}

/// BMP encoding options.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EncodeOptions {
    /// Output pixel depth. Default [`BmpBitDepth::Auto`].
    pub bit_depth: BmpBitDepth,
}

/// A decoded BMP image: dimensions, native pixel layout, ICC profile and the
/// decode loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bmp {
    pub width: u32,
    pub height: u32,
    /// `Rgb8` for 24-bit BMPs, `Rgba8` for 32-bit BMPs.
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Bmp {
    /// Decode a BMP stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a BMP stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Bmp::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a BMP stream and report the losses incurred.
pub fn encode(surface: &Surface, options: &EncodeOptions) -> Result<(Vec<u8>, LossReport), Error> {
    encode::encode_surface(surface, options.bit_depth)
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
