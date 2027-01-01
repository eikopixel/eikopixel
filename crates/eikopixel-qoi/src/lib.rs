//! Eikogram QOI codec: pure-Rust Quite OK Image decode and encode over the
//! [`eikopixel`] raster super-model.
//!
//! * [`decode`] decodes a QOI stream (RGB 3-channel or RGBA 4-channel) to its
//!   native layout and returns a [`LossReport`];
//! * [`encode`] encodes a surface losslessly as a QOI stream, returning the
//!   stream and a [`LossReport`] recording any layout conversion, bit-depth
//!   reduction, colour-space conversion and dropped metadata;
//! * [`Qoi`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits and limitations
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. The QOI codec is implemented clean-room from the Quite OK
//! Image format specification (<https://qoiformat.org/qoi-specification.pdf>);
//! it carries no third-party code. QOI has no metadata and stores 8-bit RGB
//! or RGBA only. A QOI header marking linear colour space maps to
//! [`eikopixel::ColorSpace::Unspecified`], because [`eikopixel::ColorSpace`]
//! has no linear variant.

mod decode;
pub mod eikopixel;
mod encode;
mod error;
pub mod loss;

pub use error::Error;

use ::eikopixel::{FormatCaps, IccProfile, LossReport, Surface, ToSurface};

/// Canonical format name used in capability lookups and loss reports.
pub const FORMAT_NAME: &str = "QOI";
/// Recognised file extensions (lowercase, without dot); the first is the
/// preferred extension when writing.
pub const FORMAT_EXTENSIONS: &[&str] = &["qoi"];
/// MIME type of QOI images.
pub const FORMAT_MIME_TYPE: &str = "image/qoi";
/// Maximum accepted image width or height, in pixels.
pub const MAX_DIMENSION: u32 = 16_384;
/// Maximum accepted total pixel count.
pub const MAX_PIXELS: u64 = 64 * 1024 * 1024;

/// Capability declaration for this codec.
pub const CAPS: FormatCaps = FormatCaps {
    read: true,
    write: true,
    color_types: &[::eikopixel::ColorType::Rgb8, ::eikopixel::ColorType::Rgba8],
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

/// The capability declaration of the QOI codec.
pub fn caps() -> FormatCaps {
    CAPS
}

/// Predict the losses of encoding `surface` as QOI as a [`LossReport`].
pub fn fidelity_warnings(surface: &Surface) -> LossReport {
    ::eikopixel::fidelity_loss_report(surface, &::eikopixel::SurfaceMetadata::default(), &CAPS)
}

/// QOI encoding options (the format has no tunable parameters).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EncodeOptions {}

/// A decoded QOI image: dimensions, native pixel layout and the decode loss
/// report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Qoi {
    pub width: u32,
    pub height: u32,
    /// `Rgb8` for a 3-channel stream, `Rgba8` for a 4-channel stream.
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Colour space declared by the QOI header: `Srgb` (header flag 0) or
    /// `Unspecified` (header flag 1, all channels linear).
    pub color_space: ::eikopixel::ColorSpace,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Qoi {
    /// Decode a QOI stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a QOI stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Qoi::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a QOI stream and report the losses incurred.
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
