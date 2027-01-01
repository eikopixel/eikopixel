//! Eikogram DDS codec: pure-Rust DirectDraw Surface decode and uncompressed
//! encode over the [`eikopixel`] raster super-model.
//!
//! Decoding reads the top mip level of a 2D texture, either uncompressed
//! (8 to 32 bits per pixel described by channel masks, RGB or luminance, or
//! 16 bits per channel `R16_UNORM`, `R16G16_UNORM`, `R16G16B16A16_UNORM`) or
//! block-compressed BC1/BC2/BC3 (DXT1/DXT3/DXT5) or unsigned BC4/BC5
//! (ATI1/ATI2), with or without the DX10 header. BC4 opens as gray, and BC5
//! and `R16G16_UNORM` as RGB with blue 0: they store only red and green.
//! Cubemaps, texture arrays and volume textures are refused rather than
//! flattened to one face or slice, and signed (SNORM) BC4/BC5 is refused too.
//!
//! Encoding writes an uncompressed 2D texture: luminance with or without
//! alpha, BGRX or BGRA. Block-compressed encoding is not provided.
//!
//! * [`decode`] returns the surface and a [`LossReport`] recording any
//!   reduced 16-bit channels and lower mip levels not decoded;
//! * [`encode`] returns the stream and a [`LossReport`] recording any layout
//!   conversion, bit-depth reduction and dropped metadata;
//! * [`Dds`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits and limitations
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. The DDS header parser and block decoders are ported from
//! `craft-dds` (`crates/dds/src/lib.rs` and `src/bc.rs` in craft-libs),
//! Copyright (c) 2026 ArtCraft Team and the craft-libs contributors, licensed
//! MIT OR Apache-2.0; the uncompressed encoder is adapted from the same
//! crate's legacy pixel-format table. See the repository `NOTICE`.

mod bc;
mod decode;
pub mod eikopixel;
mod encode;
mod error;
pub mod loss;

pub use error::Error;

use ::eikopixel::{FormatCaps, IccProfile, LossReport, Surface, ToSurface};

/// Canonical format name used in capability lookups and loss reports.
pub const FORMAT_NAME: &str = "DDS";
/// Recognised file extensions (lowercase, without dot); the first is the
/// preferred extension when writing.
pub const FORMAT_EXTENSIONS: &[&str] = &["dds"];
/// MIME type of DirectDraw Surface textures.
pub const FORMAT_MIME_TYPE: &str = "image/vnd-ms.dds";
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
    // Uncompressed encoding is lossless; block-compressed decoding reads
    // lossy-compressed textures.
    lossy: false,
    palette: false,
    binary_alpha: false,
    max_dimensions: Some((MAX_DIMENSION, MAX_DIMENSION)),
};

/// The capability declaration of the DDS codec.
pub fn caps() -> FormatCaps {
    CAPS
}

/// Predict the losses of encoding `surface` as an uncompressed DDS texture
/// as a [`LossReport`].
pub fn fidelity_warnings(surface: &Surface) -> LossReport {
    ::eikopixel::fidelity_loss_report(surface, &::eikopixel::SurfaceMetadata::default(), &CAPS)
}

/// How a DDS texture stores its pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DdsCompression {
    /// Uncompressed pixels described by channel masks.
    None,
    /// BC1 (DXT1): 4 bits per pixel, one-bit alpha.
    Bc1,
    /// BC2 (DXT3): 8 bits per pixel, four bits of explicit alpha per texel.
    Bc2,
    /// BC3 (DXT5): 8 bits per pixel, interpolated alpha.
    Bc3,
    /// BC4 (ATI1): 4 bits per pixel, one channel (read as gray).
    Bc4,
    /// BC5 (ATI2): 8 bits per pixel, red and green (read as RGB with blue 0).
    Bc5,
}

impl DdsCompression {
    /// The short name used in loss messages and diagnostics.
    pub fn name(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Bc1 => "bc1",
            Self::Bc2 => "bc2",
            Self::Bc3 => "bc3",
            Self::Bc4 => "bc4",
            Self::Bc5 => "bc5",
        }
    }
}

/// DDS encoding options (uncompressed encoding only).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct EncodeOptions {}

/// A decoded DDS texture: dimensions, native pixel layout, compression and
/// the decode loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dds {
    pub width: u32,
    pub height: u32,
    /// `Gray8`, `GrayAlpha8`, `Rgb8` or `Rgba8`.
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    /// How the source texture stored its pixels.
    pub compression: DdsCompression,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Dds {
    /// Decode a DDS stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a DDS stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Dds::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as an uncompressed DDS stream and report the losses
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
