//! Format-neutral codec capability and fidelity vocabulary.
//!
//! This module defines no format table: a format crate declares its
//! [`FormatCaps`], and the capability matrix crate (`eikopixel-caps`) maps
//! format names to those declarations. The shared vocabulary keeps the
//! prediction logic in one place so that a fidelity warning is emitted
//! exactly when the encoder will actually transform or drop something.
//!
//! [`fidelity_warnings`] predicts the warnings for encoding a [`Surface`]
//! (with optional [`SurfaceMetadata`](crate::SurfaceMetadata)) into a format
//! described by [`FormatCaps`]. [`warnings_to_loss_report`] converts them to
//! an [`eikopixel::LossReport`](LossReport) whose entries use the same stable
//! loss codes as the codec crates.

use crate::{ColorType, LossReport, Surface, SurfaceMetadata};

/// Stable loss code: the format cannot be written.
pub const WRITE_UNSUPPORTED: &str = "write_unsupported";
/// Stable loss code: the surface layout has no representation in the format.
pub const UNSUPPORTED_LAYOUT: &str = "unsupported_layout";
/// Stable loss code: the image exceeds the format's maximum dimensions.
pub const DIMENSIONS_EXCEEDED: &str = "dimensions_exceeded";
/// Stable loss code: 16-bit channels were reduced to 8-bit.
pub const BIT_DEPTH_REDUCED: &str = "bit_depth_reduced";
/// Stable loss code: an alpha channel present on the surface was dropped.
pub const ALPHA_DROPPED: &str = "alpha_dropped";
/// Stable loss code: alpha was reduced to fully transparent / fully opaque.
pub const ALPHA_BINARIZED: &str = "alpha_binarized";
/// Stable loss code: a non-RGB colour space (CMYK) was converted to RGB.
pub const COLORSPACE_CONVERTED: &str = "colorspace_converted";
/// Stable loss code: colour data was reduced to grayscale.
pub const COLOR_TO_GRAY: &str = "color_to_gray";
/// Stable loss code: colours were quantised to an indexed palette.
pub const PALETTE_QUANTISATION: &str = "palette_quantisation";
/// Stable loss code: the encoder is lossy.
pub const LOSSY_COMPRESSION: &str = "lossy_compression";
/// Stable loss code: metadata carried by the surface or sidecar was not written.
pub const METADATA_DROPPED: &str = "metadata_dropped";

/// What a format can hold **and** what its eikopixel codec reads and writes.
///
/// [`color_types`](FormatCaps::color_types) lists the pixel layouts that are
/// stored and read back without conversion, the same contract as the
/// capability tables of the raster codec crates. A layout that is not listed
/// is converted by the encoder and predicted by [`fidelity_warnings`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FormatCaps {
    /// Decoding is available.
    pub read: bool,
    /// Encoding is available.
    pub write: bool,
    /// Pixel layouts stored and read back without conversion.
    pub color_types: &'static [ColorType],
    /// The format can carry an alpha channel.
    pub alpha: bool,
    /// ICC colour profiles are preserved.
    pub icc: bool,
    /// EXIF metadata is preserved.
    pub exif: bool,
    /// XMP metadata is preserved.
    pub xmp: bool,
    /// Physical resolution (DPI) is preserved.
    pub dpi: bool,
    /// Free-form key/value text is preserved.
    pub text: bool,
    /// The container can hold animation / multiple frames.
    pub animation: bool,
    /// The default encoder is lossy (JPEG, AVIF, HEIC, GIF).
    pub lossy: bool,
    /// The encoder quantises to an indexed palette (GIF).
    pub palette: bool,
    /// The format stores alpha as on/off transparency only (GIF, BC1).
    pub binary_alpha: bool,
    /// Maximum accepted width and height, when the codec imposes a limit.
    pub max_dimensions: Option<(u32, u32)>,
}

/// A loss that encoding a surface to a format will incur.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum FidelityWarning {
    /// The format cannot be written by the codec.
    WriteUnsupported,
    /// The surface's pixel layout has no representation in the format.
    UnsupportedLayout { from: ColorType },
    /// The image exceeds the format's maximum dimensions; encoding will fail.
    DimensionsExceeded { max_width: u32, max_height: u32 },
    /// 16-bit channels will be reduced to 8-bit.
    DepthReduced { from: ColorType, to: ColorType },
    /// Non-opaque alpha will be discarded.
    AlphaDiscarded,
    /// Alpha will be reduced to fully transparent / fully opaque.
    AlphaBinarized,
    /// Colour data will be reduced to grayscale.
    ColorToGray,
    /// CMYK data will be converted (naively, not colour-managed) to RGB.
    ColorSpaceConverted { to: ColorType },
    /// Colours will be quantised to an indexed palette.
    PaletteQuantised,
    /// The encoder is lossy.
    LossyCompression,
    /// The surface's ICC profile will be dropped.
    IccDropped,
    /// EXIF metadata will be dropped.
    ExifDropped,
    /// XMP metadata will be dropped.
    XmpDropped,
    /// Resolution (DPI) will be dropped.
    DpiDropped,
    /// Free-form text metadata will be dropped.
    TextDropped,
}

impl FidelityWarning {
    /// The stable loss code recorded in a [`LossReport`] entry for this
    /// warning.
    pub fn loss_code(&self) -> &'static str {
        match self {
            Self::WriteUnsupported => WRITE_UNSUPPORTED,
            Self::UnsupportedLayout { .. } => UNSUPPORTED_LAYOUT,
            Self::DimensionsExceeded { .. } => DIMENSIONS_EXCEEDED,
            Self::DepthReduced { .. } => BIT_DEPTH_REDUCED,
            Self::AlphaDiscarded => ALPHA_DROPPED,
            Self::AlphaBinarized => ALPHA_BINARIZED,
            Self::ColorToGray => COLOR_TO_GRAY,
            Self::ColorSpaceConverted { .. } => COLORSPACE_CONVERTED,
            Self::PaletteQuantised => PALETTE_QUANTISATION,
            Self::LossyCompression => LOSSY_COMPRESSION,
            Self::IccDropped
            | Self::ExifDropped
            | Self::XmpDropped
            | Self::DpiDropped
            | Self::TextDropped => METADATA_DROPPED,
        }
    }

    /// Whether this warning makes encoding fail outright.
    pub fn is_fatal(&self) -> bool {
        matches!(
            self,
            Self::WriteUnsupported
                | Self::UnsupportedLayout { .. }
                | Self::DimensionsExceeded { .. }
        )
    }

    /// The loss report entry for this warning: `code: description`.
    pub fn into_loss(self) -> String {
        let code = self.loss_code();
        format!("{code}: {self}")
    }
}

impl std::fmt::Display for FidelityWarning {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::WriteUnsupported => write!(f, "the format cannot be written"),
            Self::UnsupportedLayout { from } => {
                write!(
                    f,
                    "{} pixels have no representation in the format",
                    from.label()
                )
            }
            Self::DimensionsExceeded {
                max_width,
                max_height,
            } => write!(
                f,
                "image exceeds the format maximum of {max_width}x{max_height}"
            ),
            Self::DepthReduced { from, to } => write!(
                f,
                "{}-bit samples will be reduced to {}-bit ({})",
                from.channel_bits(),
                to.channel_bits(),
                to.label()
            ),
            Self::AlphaDiscarded => write!(f, "alpha will be discarded"),
            Self::AlphaBinarized => {
                write!(f, "alpha will be reduced to on/off transparency")
            }
            Self::ColorToGray => write!(f, "colour will be converted to grayscale"),
            Self::ColorSpaceConverted { to } => write!(
                f,
                "CMYK will be converted to {} (not colour-managed)",
                to.label()
            ),
            Self::PaletteQuantised => {
                write!(f, "colours will be quantised to an indexed palette")
            }
            Self::LossyCompression => write!(f, "the encoder is lossy"),
            Self::IccDropped => write!(f, "ICC profile not supported; it will be dropped"),
            Self::ExifDropped => write!(f, "EXIF not supported; it will be dropped"),
            Self::XmpDropped => write!(f, "XMP not supported; it will be dropped"),
            Self::DpiDropped => write!(f, "resolution (DPI) not supported; it will be dropped"),
            Self::TextDropped => write!(f, "text metadata not supported; it will be dropped"),
        }
    }
}

/// Convert fidelity warnings into a [`LossReport`].
pub fn warnings_to_loss_report(warnings: Vec<FidelityWarning>) -> LossReport {
    let mut report = LossReport::new();
    for warning in warnings {
        report.push(warning.into_loss());
    }
    report
}

/// Predict the warnings for encoding `surface` (with optional `metadata`) in a
/// format described by `caps`, and return them as a [`LossReport`].
pub fn fidelity_loss_report(
    surface: &Surface,
    metadata: &SurfaceMetadata,
    caps: &FormatCaps,
) -> LossReport {
    warnings_to_loss_report(fidelity_warnings(surface, metadata, caps))
}

/// Predict the warnings for encoding `surface` (with optional `metadata`) in a
/// format described by `caps`.
pub fn fidelity_warnings(
    surface: &Surface,
    metadata: &SurfaceMetadata,
    caps: &FormatCaps,
) -> Vec<FidelityWarning> {
    let mut warnings = Vec::new();
    if !caps.write {
        warnings.push(FidelityWarning::WriteUnsupported);
        return warnings;
    }
    if let Some((max_width, max_height)) = caps.max_dimensions {
        if surface.width > max_width || surface.height > max_height {
            warnings.push(FidelityWarning::DimensionsExceeded {
                max_width,
                max_height,
            });
        }
    }
    let effective = effective_layout(surface);
    let target = if caps.color_types.contains(&surface.color_type) {
        Some(surface.color_type)
    } else {
        planned_color_type(effective, caps)
    };
    let Some(target) = target else {
        warnings.push(FidelityWarning::UnsupportedLayout {
            from: surface.color_type,
        });
        return warnings;
    };

    if effective.channel_bits() > target.channel_bits() {
        warnings.push(FidelityWarning::DepthReduced {
            from: effective,
            to: target,
        });
    }
    let source_has_alpha = has_alpha_channel(effective);
    // An indexed target stores alpha in its palette entries.
    let target_has_alpha = has_alpha_channel(target) || target == ColorType::Indexed8;
    if source_has_alpha && !target_has_alpha && has_translucency(surface, effective) {
        warnings.push(FidelityWarning::AlphaDiscarded);
    }
    if caps.binary_alpha && source_has_alpha && has_semi_transparency(surface, effective) {
        warnings.push(FidelityWarning::AlphaBinarized);
    }
    if effective == ColorType::Cmyk8 && target != ColorType::Cmyk8 {
        warnings.push(FidelityWarning::ColorSpaceConverted { to: target });
    }
    if !is_gray(effective) && is_gray(target) {
        warnings.push(FidelityWarning::ColorToGray);
    }
    if caps.palette {
        warnings.push(FidelityWarning::PaletteQuantised);
    } else if caps.lossy {
        warnings.push(FidelityWarning::LossyCompression);
    }

    if surface.icc_profile.is_some() && !caps.icc {
        warnings.push(FidelityWarning::IccDropped);
    }
    if metadata.exif.is_some() && !caps.exif {
        warnings.push(FidelityWarning::ExifDropped);
    }
    if metadata.xmp.is_some() && !caps.xmp {
        warnings.push(FidelityWarning::XmpDropped);
    }
    if metadata.dpi.is_some() && !caps.dpi {
        warnings.push(FidelityWarning::DpiDropped);
    }
    if !metadata.text.is_empty() && !caps.text {
        warnings.push(FidelityWarning::TextDropped);
    }
    warnings
}

fn is_gray(color_type: ColorType) -> bool {
    matches!(
        color_type,
        ColorType::Gray8 | ColorType::Gray16 | ColorType::GrayAlpha8 | ColorType::GrayAlpha16
    )
}

fn has_alpha_channel(color_type: ColorType) -> bool {
    matches!(
        color_type,
        ColorType::Rgba8 | ColorType::Rgba16 | ColorType::GrayAlpha8 | ColorType::GrayAlpha16
    )
}

fn palette_has_alpha(surface: &Surface) -> bool {
    surface.palette.iter().any(|entry| entry.alpha != 255)
}

/// The layout an indexed surface expands to before the target layout is
/// chosen: RGBA-8 when the palette carries translucency, RGB-8 otherwise.
fn effective_layout(surface: &Surface) -> ColorType {
    match surface.color_type {
        ColorType::Indexed8 if palette_has_alpha(surface) => ColorType::Rgba8,
        ColorType::Indexed8 => ColorType::Rgb8,
        other => other,
    }
}

/// Preference order for the layout an encoder picks when the source layout is
/// not stored natively: same layout and depth first, then the closest layout
/// at the same depth, then the 8-bit forms.
fn layout_preference(source: ColorType) -> &'static [ColorType] {
    const RGBA8: &[ColorType] = &[
        ColorType::Rgba8,
        ColorType::Rgb8,
        ColorType::Rgba16,
        ColorType::Rgb16,
        ColorType::GrayAlpha8,
        ColorType::Gray8,
        ColorType::GrayAlpha16,
        ColorType::Gray16,
    ];
    const RGB8: &[ColorType] = &[
        ColorType::Rgb8,
        ColorType::Rgba8,
        ColorType::Rgb16,
        ColorType::Rgba16,
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Gray16,
        ColorType::GrayAlpha16,
    ];
    const GRAY8: &[ColorType] = &[
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Rgb8,
        ColorType::Rgba8,
        ColorType::Gray16,
        ColorType::GrayAlpha16,
        ColorType::Rgb16,
        ColorType::Rgba16,
    ];
    const GRAY_ALPHA8: &[ColorType] = &[
        ColorType::GrayAlpha8,
        ColorType::Rgba8,
        ColorType::Gray8,
        ColorType::Rgb8,
        ColorType::GrayAlpha16,
        ColorType::Rgba16,
        ColorType::Gray16,
        ColorType::Rgb16,
    ];
    const RGBA16: &[ColorType] = &[
        ColorType::Rgba16,
        ColorType::Rgb16,
        ColorType::Rgba8,
        ColorType::Rgb8,
        ColorType::GrayAlpha16,
        ColorType::Gray16,
        ColorType::GrayAlpha8,
        ColorType::Gray8,
    ];
    const RGB16: &[ColorType] = &[
        ColorType::Rgb16,
        ColorType::Rgba16,
        ColorType::Rgb8,
        ColorType::Rgba8,
        ColorType::Gray16,
        ColorType::GrayAlpha16,
        ColorType::Gray8,
        ColorType::GrayAlpha8,
    ];
    const GRAY16: &[ColorType] = &[
        ColorType::Gray16,
        ColorType::GrayAlpha16,
        ColorType::Rgb16,
        ColorType::Rgba16,
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Rgb8,
        ColorType::Rgba8,
    ];
    const GRAY_ALPHA16: &[ColorType] = &[
        ColorType::GrayAlpha16,
        ColorType::Rgba16,
        ColorType::Gray16,
        ColorType::Rgb16,
        ColorType::GrayAlpha8,
        ColorType::Rgba8,
        ColorType::Gray8,
        ColorType::Rgb8,
    ];
    const CMYK8: &[ColorType] = &[
        ColorType::Cmyk8,
        ColorType::Rgb8,
        ColorType::Rgba8,
        ColorType::Rgb16,
        ColorType::Rgba16,
        ColorType::Gray8,
        ColorType::GrayAlpha8,
        ColorType::Gray16,
        ColorType::GrayAlpha16,
    ];
    match source {
        ColorType::Rgba8 => RGBA8,
        ColorType::Rgb8 => RGB8,
        ColorType::Gray8 => GRAY8,
        ColorType::GrayAlpha8 => GRAY_ALPHA8,
        ColorType::Rgba16 => RGBA16,
        ColorType::Rgb16 => RGB16,
        ColorType::Gray16 => GRAY16,
        ColorType::GrayAlpha16 => GRAY_ALPHA16,
        ColorType::Cmyk8 => CMYK8,
        ColorType::Indexed8 => RGB8,
    }
}

/// The layout an encoder will store `source` in, given the format's
/// capability declaration. `None` when no stored layout is available.
pub fn planned_color_type(source: ColorType, caps: &FormatCaps) -> Option<ColorType> {
    if caps.color_types.contains(&source) {
        return Some(source);
    }
    layout_preference(source)
        .iter()
        .copied()
        .find(|candidate| caps.color_types.contains(candidate))
}

fn has_translucency(surface: &Surface, effective: ColorType) -> bool {
    alpha_scan(surface, effective, false)
}

fn has_semi_transparency(surface: &Surface, effective: ColorType) -> bool {
    alpha_scan(surface, effective, true)
}

/// Whether any pixel carries non-opaque alpha (`semi_only` restricts the scan
/// to alpha values other than 0 and 255).
fn alpha_scan(surface: &Surface, effective: ColorType, semi_only: bool) -> bool {
    match surface.color_type {
        ColorType::Rgba8 => match surface.rgba8_pixels() {
            Ok(pixels) => pixels.chunks_exact(4).any(|pixel| {
                let alpha = pixel[3];
                if semi_only {
                    alpha != 0 && alpha != 255
                } else {
                    alpha != 255
                }
            }),
            Err(_) => false,
        },
        ColorType::Rgba16 => match surface.rgba16_pixels() {
            Ok(pixels) => pixels.chunks_exact(8).any(|pixel| {
                let alpha = u16::from_be_bytes([pixel[6], pixel[7]]);
                if semi_only {
                    alpha != 0 && alpha != 0xffff
                } else {
                    alpha != 0xffff
                }
            }),
            Err(_) => false,
        },
        ColorType::GrayAlpha8 => match surface.gray_alpha8_pixels() {
            Ok(pixels) => pixels.chunks_exact(2).any(|pixel| {
                let alpha = pixel[1];
                if semi_only {
                    alpha != 0 && alpha != 255
                } else {
                    alpha != 255
                }
            }),
            Err(_) => false,
        },
        ColorType::GrayAlpha16 => match surface.gray_alpha16_pixels() {
            Ok(pixels) => pixels.chunks_exact(4).any(|pixel| {
                let alpha = u16::from_be_bytes([pixel[2], pixel[3]]);
                if semi_only {
                    alpha != 0 && alpha != 0xffff
                } else {
                    alpha != 0xffff
                }
            }),
            Err(_) => false,
        },
        ColorType::Indexed8 => {
            if effective == ColorType::Rgb8 {
                // The palette is opaque.
                return false;
            }
            surface.palette.iter().any(|entry| {
                let alpha = entry.alpha;
                if semi_only {
                    alpha != 0 && alpha != 255
                } else {
                    alpha != 255
                }
            })
        }
        _ => false,
    }
}
