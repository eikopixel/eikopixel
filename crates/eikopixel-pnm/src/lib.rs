//! Eikogram Netpbm codec: pure-Rust PBM/PGM/PPM/PAM/PFM decode and encode
//! over the [`eikopixel`] raster super-model.
//!
//! * [`decode`] decodes every Netpbm subtype — P1 (ASCII PBM), P2/P3 (ASCII
//!   PGM/PPM), P4/P5/P6 (binary PBM/PGM/PPM), P7 (PAM, including `CMYK` and
//!   `CMYK_ALPHA` tuple types) and PFM (`PF` colour / `Pf` gray float) — to
//!   the surface layout the file stores, returning a [`LossReport`];
//! * [`encode`] writes binary P5/P6 or PAM P7 by default, ASCII P2/P3 when
//!   [`PnmFlavor::Ascii`] is selected, and PFM when [`PnmFlavor::Float`] is
//!   selected, returning the stream and a [`LossReport`];
//! * [`Pnm`] is the decoded-image model and implements [`ToSurface`] /
//!   [`FromSurface`] following the `eikopixel-png` contract.
//!
//! Loss codes are documented in [`loss`].
//!
//! # Limits and limitations
//!
//! Images are limited to [`MAX_DIMENSION`] pixels per side and [`MAX_PIXELS`]
//! pixels in total. The Netpbm module is ported from `craft-image-codecs`
//! (`crates/image-codecs/src/codecs/pnm.rs`); see the repository `NOTICE`.
//!
//! PFM samples are IEEE 754 `f32`, which [`eikopixel::Surface`] cannot carry:
//! PFM decodes to 16-bit normalized gray/RGB with a
//! [`loss::PRECISION_REDUCED`] entry (and `range_clamped`/`non_finite_values`
//! when a sample needs it). 16-bit CMYK and `CMYK_ALPHA` PAM images decode to
//! 8-bit with a reported bit-depth/colour-space loss.

mod decode;
pub mod eikopixel;
mod encode;
mod error;
pub mod loss;

pub use error::Error;

use ::eikopixel::{FormatCaps, IccProfile, LossReport, Surface, ToSurface};

/// Canonical format name used in capability lookups and loss reports.
pub const FORMAT_NAME: &str = "PNM";
/// Recognised file extensions (lowercase, without dot); the first is the
/// preferred extension when writing.
pub const FORMAT_EXTENSIONS: &[&str] = &["pnm", "pbm", "pgm", "ppm", "pam", "pfm"];
/// MIME type of the Netpbm family.
pub const FORMAT_MIME_TYPE: &str = "image/x-portable-anymap";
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
        ::eikopixel::ColorType::Gray16,
        ::eikopixel::ColorType::GrayAlpha16,
        ::eikopixel::ColorType::Rgb16,
        ::eikopixel::ColorType::Rgba16,
        ::eikopixel::ColorType::Cmyk8,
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

/// The capability declaration of the Netpbm codec.
pub fn caps() -> FormatCaps {
    CAPS
}

/// Predict the losses of encoding `surface` as Netpbm (default binary
/// flavor) as a [`LossReport`].
pub fn fidelity_warnings(surface: &Surface) -> LossReport {
    ::eikopixel::fidelity_loss_report(surface, &::eikopixel::SurfaceMetadata::default(), &CAPS)
}

/// Output flavor chosen when encoding Netpbm.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PnmFlavor {
    /// Binary P5/P6 for gray and RGB, PAM P7 for layouts with alpha or CMYK.
    /// This is the default.
    #[default]
    Auto,
    /// ASCII P2/P3 for gray and RGB. PAM P7 has no ASCII form, so layouts with
    /// alpha or CMYK stay in PAM.
    Ascii,
    /// PFM (`PF` colour / `Pf` gray) little-endian float samples, written
    /// rows bottom-to-top from gray or RGB surfaces.
    Float,
}

/// Netpbm encoding options.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct EncodeOptions {
    /// Output flavor. Default [`PnmFlavor::Auto`].
    pub flavor: PnmFlavor,
}

/// A decoded Netpbm image: dimensions, native pixel layout and the decode
/// loss report.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pnm {
    pub width: u32,
    pub height: u32,
    /// The layout stored by the file (PBM/PGM gray-8, PPM RGB-8, PAM tuple
    /// layout, PFM normalized 16-bit gray/RGB).
    pub color_type: ::eikopixel::ColorType,
    /// Tightly packed pixels in `color_type`'s layout.
    pub pixels: Vec<u8>,
    pub icc_profile: Option<IccProfile>,
    /// Losses incurred while decoding.
    pub loss: LossReport,
}

impl Pnm {
    /// Decode a Netpbm stream into the model.
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        decode::decode_model(bytes)
    }
}

/// Decode a Netpbm stream into a surface and its loss report.
pub fn decode(bytes: &[u8]) -> Result<(Surface, LossReport), Error> {
    let model = Pnm::decode(bytes)?;
    let report = model.loss.clone();
    let surface = model
        .to_surface()
        .map_err(|error| Error::Format(format!("decoded surface is inconsistent: {error}")))?;
    Ok((surface, report))
}

/// Encode a surface as a Netpbm stream and report the losses incurred.
pub fn encode(surface: &Surface, options: &EncodeOptions) -> Result<(Vec<u8>, LossReport), Error> {
    encode::encode_surface(surface, options.flavor)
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
