//! Eikogram TGA codec: pure-Rust uncompressed and RLE Targa decode and encode
//! over the [`eikopixel`] raster super-model.
//!
//! * [`decode`] decodes uncompressed and run-length encoded Targa images:
//!   grayscale (8/16-bit), true-color (15/16/24/32-bit, common BGR and BGRA
//!   layouts with 1-bit or 8-bit alpha) and color-mapped images (8/16-bit
//!   indices), honouring all four origin corners, returning a [`LossReport`];
//! * [`encode`] writes run-length encoded Targa (types 10 and 11, rows
//!   bottom-up, alpha bits in the descriptor, TGA 2.0 footer) or uncompressed
//!   Targa (types 2 and 3) when [`EncodeOptions::rle`] is false, returning the
//!   stream and a [`LossReport`];
//! * [`Tga`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits and limitations
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. The TGA encoder is ported from `craft-image-codecs`
//! (`crates/image-codecs/src/codecs/tga.rs`); the decoder is implemented
//! clean-room from the Truevision TGA 2.0 specification. See the repository
//! `NOTICE`.

mod decode;
pub mod eikopixel;
mod encode;
mod error;
pub mod loss;

pub use error::Error;

use ::eikopixel::{FormatCaps, IccProfile, LossReport, Surface, ToSurface};

/// Canonical format name used in capability lookups and loss reports.
pub const FORMAT_NAME: &str = "TGA";
/// Recognised file extensions (lowercase, without dot); the first is the
/// preferred extension when writing.
pub const FORMAT_EXTENSIONS: &[&str] = &["tga", "icb", "vda", "vst"];
/// MIME type of Targa images.
pub const FORMAT_MIME_TYPE: &str = "image/x-tga";
/// Maximum accepted image width or height, in pixels.
pub const MAX_DIMENSION: u32 = 16_384;
/// Maximum accepted total pixel count.
pub const MAX_PIXELS: u64 = 64 * 1024 * 1024;

/// Capability declaration for this codec.
pub const CAPS: FormatCaps = FormatCaps {
    read: true,
    write: true,
    color_types: &[
        ::eikopixel::ColorType::Gray8,
        ::eikopixel::ColorType::GrayAlpha8,
        ::eikopixel::ColorType::Rgb8,
        ::eikopixel::ColorType::Rgba8,
    ],
    alpha: true,
    icc: false,
    exif: false,
    xmp: false,
    dpi: false,
    text: false,
    animation: false,
    lossy: false,
    palette: false,
    binary_alpha: false,
    max_dimensions: Some((MAX_DIMENSION, MAX_DIMENSION)),
};

/// The capability declaration of the TGA codec.
pub fn caps() -> FormatCaps {
    CAPS
}

/// Predict the losses of encoding `surface` as TGA (default RLE) as a
/// [`LossReport`].
pub fn fidelity_warnings(surface: &Surface) -> LossReport {
    ::eikopixel::fidelity_loss_report(surface, &::eikopixel::SurfaceMetadata::default(), &CAPS)
}

/// TGA encoding options.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EncodeOptions {
    /// Write run-length encoded Targa (types 10 and 11). Default true; when
    /// false, uncompressed Targa (types 2 and 3) is written.
    pub rle: bool,
}

impl Default for EncodeOptions {
    fn default() -> Self {
        Self { rle: true }
    }
}

/// A decoded TGA image: dimensions, native pixel layout and the decode loss
/// report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tga {
    pub width: u32,
    pub height: u32,
    /// Decoded layout: `Gray8`, `GrayAlpha8`, `Rgb8` or `Rgba8`.
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Tga {
    /// Decode a TGA stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a TGA stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Tga::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a TGA stream and report the losses incurred.
pub fn encode(surface: &Surface, options: &EncodeOptions) -> Result<(Vec<u8>, LossReport), Error> {
    encode::encode_surface(surface, options.rle)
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
