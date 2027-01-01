//! Eikogram raster codec capability matrix and fidelity warnings.
//!
//! This crate maps format names to the format-neutral [`FormatCaps`]
//! declarations of [`eikopixel`] and predicts the losses of encoding a
//! surface into each format as a [`LossReport`]:
//!
//! * [`caps`] returns what a format can hold and what its eikopixel codec
//!   reads and writes;
//! * [`fidelity_warnings`] predicts the losses of the default encoding of a
//!   surface, and [`fidelity_warnings_with_metadata`] adds the optional
//!   [`SurfaceMetadata`] sidecar;
//! * [`Format`] carries stable format names, extensions, MIME types, lookup by
//!   extension or name, and magic-number detection ([`detect`]).
//!
//! The format-name constants in each codec crate (for example
//! `eikopixel_pnm::FORMAT_NAME`) match [`Format::name`], and each codec's
//! `CAPS` matches [`caps`].
//!
//! # Example
//!
//! ```
//! use eikopixel::Surface;
//! use eikopixel_caps::{caps, fidelity_warnings, Format};
//!
//! let surface = Surface::from_rgba8(1, 1, vec![1, 2, 3, 128]).unwrap();
//! assert!(caps(Format::Qoi).write);
//! let report = fidelity_warnings(&surface, Format::Qoi);
//! assert!(report.is_faithful());
//! let report = fidelity_warnings(&surface, Format::Jpeg);
//! assert!(!report.is_faithful());
//! ```

use eikopixel::{ColorType, LossReport, Surface};

pub use eikopixel::{AnnotatedSurface, FidelityWarning, FormatCaps, SurfaceMetadata};

/// Every raster format the capability matrix knows.
///
/// `Png` and `Dib` describe the separate `eikopixel-png` / `eikopixel-dib`
/// format models; the remaining formats match the workspace codec crates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Format {
    /// PNG (Portable Network Graphics).
    Png,
    /// DIB (device-independent bitmap).
    Dib,
    /// JPEG.
    Jpeg,
    /// WebP.
    Webp,
    /// TIFF.
    Tiff,
    /// GIF.
    Gif,
    /// BMP.
    Bmp,
    /// Netpbm: PBM/PGM/PPM (P1–P6), PAM (P7) and PFM (`PF`/`Pf`).
    Pnm,
    /// Targa (TGA).
    Tga,
    /// QOI (Quite OK Image).
    Qoi,
    /// DirectDraw Surface (DDS).
    Dds,
    /// AVIF.
    Avif,
    /// JPEG XL (JXL).
    Jxl,
    /// HEIC (HEVC-coded HEIF).
    Heic,
}

const RGB_GRAY_8: &[ColorType] = &[
    ColorType::Gray8,
    ColorType::GrayAlpha8,
    ColorType::Rgb8,
    ColorType::Rgba8,
];

impl Format {
    /// Every format known to the capability matrix.
    pub const ALL: [Format; 14] = [
        Format::Png,
        Format::Dib,
        Format::Jpeg,
        Format::Webp,
        Format::Tiff,
        Format::Gif,
        Format::Bmp,
        Format::Pnm,
        Format::Tga,
        Format::Qoi,
        Format::Dds,
        Format::Avif,
        Format::Jxl,
        Format::Heic,
    ];

    /// Stable format name (matches the codec crates' `FORMAT_NAME`).
    pub fn name(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Dib => "DIB",
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
            Self::Tiff => "TIFF",
            Self::Gif => "GIF",
            Self::Bmp => "BMP",
            Self::Pnm => "PNM",
            Self::Tga => "TGA",
            Self::Qoi => "QOI",
            Self::Dds => "DDS",
            Self::Avif => "AVIF",
            Self::Jxl => "JXL",
            Self::Heic => "HEIC",
        }
    }

    /// Recognised file extensions (lowercase, without dot); the first is the
    /// preferred extension for writing.
    pub fn extensions(self) -> &'static [&'static str] {
        match self {
            Self::Png => &["png", "apng"],
            Self::Dib => &["dib"],
            Self::Jpeg => &["jpg", "jpeg", "jpe", "jfif"],
            Self::Webp => &["webp"],
            Self::Tiff => &["tif", "tiff"],
            Self::Gif => &["gif"],
            Self::Bmp => &["bmp"],
            Self::Pnm => &["pnm", "pbm", "pgm", "ppm", "pam", "pfm"],
            Self::Tga => &["tga", "icb", "vda", "vst"],
            Self::Qoi => &["qoi"],
            Self::Dds => &["dds"],
            Self::Avif => &["avif"],
            Self::Jxl => &["jxl"],
            Self::Heic => &["heic", "heif", "hif"],
        }
    }

    /// MIME type of the format.
    pub fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Dib => "image/x-dib",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
            Self::Tiff => "image/tiff",
            Self::Gif => "image/gif",
            Self::Bmp => "image/bmp",
            Self::Pnm => "image/x-portable-anymap",
            Self::Tga => "image/x-tga",
            Self::Qoi => "image/qoi",
            Self::Dds => "image/vnd-ms.dds",
            Self::Avif => "image/avif",
            Self::Jxl => "image/jxl",
            Self::Heic => "image/heif",
        }
    }

    /// The capability declaration of this format's eikopixel codec.
    pub fn caps(self) -> FormatCaps {
        caps(self)
    }
}

/// Look up a format by its stable name (case-insensitive).
pub fn from_name(name: &str) -> Option<Format> {
    Format::ALL
        .into_iter()
        .find(|format| format.name().eq_ignore_ascii_case(name))
}

/// Look up a format by file extension (case-insensitive, with or without a
/// leading dot, or a full file name/path).
pub fn from_extension(extension: &str) -> Option<Format> {
    let extension = extension
        .rsplit(['.', '/', '\\'])
        .next()
        .unwrap_or(extension)
        .to_ascii_lowercase();
    Format::ALL
        .into_iter()
        .find(|format| format.extensions().contains(&extension.as_str()))
}

/// Capability table: what each format can hold and what its eikopixel codec
/// reads and writes.
///
/// `color_types` lists the layouts stored and read back without conversion.
/// `lossy` marks the formats whose default encode is lossy (JPEG, AVIF, HEIC,
/// GIF); WebP, JPEG XL and DDS also have lossy modes selected through their
/// encode options.
pub fn caps(format: Format) -> FormatCaps {
    let limited = Some((16_384, 16_384));
    match format {
        Format::Png => FormatCaps {
            read: true,
            write: true,
            color_types: &[
                ColorType::Gray8,
                ColorType::GrayAlpha8,
                ColorType::Rgb8,
                ColorType::Rgba8,
                ColorType::Gray16,
                ColorType::GrayAlpha16,
                ColorType::Rgb16,
                ColorType::Rgba16,
            ],
            alpha: true,
            icc: true,
            exif: true,
            xmp: true,
            dpi: true,
            text: true,
            animation: true,
            lossy: false,
            palette: false,
            binary_alpha: false,
            max_dimensions: None,
        },
        Format::Dib => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Indexed8, ColorType::Rgb8, ColorType::Rgba8],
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
            max_dimensions: None,
        },
        Format::Jpeg => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Gray8, ColorType::Rgb8, ColorType::Cmyk8],
            alpha: false,
            icc: true,
            exif: false,
            xmp: false,
            dpi: false,
            text: false,
            animation: false,
            lossy: true,
            palette: false,
            binary_alpha: false,
            max_dimensions: limited,
        },
        Format::Webp => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Rgb8, ColorType::Rgba8],
            alpha: true,
            icc: true,
            exif: false,
            xmp: false,
            dpi: false,
            text: false,
            animation: true,
            lossy: false,
            palette: false,
            binary_alpha: false,
            max_dimensions: limited,
        },
        Format::Tiff => FormatCaps {
            read: true,
            write: true,
            color_types: &[
                ColorType::Gray8,
                ColorType::GrayAlpha8,
                ColorType::Rgb8,
                ColorType::Rgba8,
                ColorType::Cmyk8,
            ],
            alpha: true,
            icc: true,
            exif: false,
            xmp: false,
            dpi: false,
            text: false,
            animation: false,
            lossy: false,
            palette: false,
            binary_alpha: false,
            max_dimensions: limited,
        },
        Format::Gif => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Rgba8],
            alpha: true,
            icc: false,
            exif: false,
            xmp: false,
            dpi: false,
            text: false,
            animation: true,
            lossy: true,
            palette: true,
            binary_alpha: true,
            max_dimensions: limited,
        },
        Format::Bmp => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Rgb8, ColorType::Rgba8],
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
            max_dimensions: limited,
        },
        Format::Pnm => FormatCaps {
            read: true,
            write: true,
            color_types: &[
                ColorType::Gray8,
                ColorType::GrayAlpha8,
                ColorType::Rgb8,
                ColorType::Rgba8,
                ColorType::Gray16,
                ColorType::GrayAlpha16,
                ColorType::Rgb16,
                ColorType::Rgba16,
                ColorType::Cmyk8,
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
            max_dimensions: limited,
        },
        Format::Tga => FormatCaps {
            read: true,
            write: true,
            color_types: RGB_GRAY_8,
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
            max_dimensions: limited,
        },
        Format::Qoi => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Rgb8, ColorType::Rgba8],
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
            max_dimensions: limited,
        },
        Format::Dds => FormatCaps {
            read: true,
            write: true,
            color_types: RGB_GRAY_8,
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
            max_dimensions: limited,
        },
        Format::Avif => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Rgb8, ColorType::Rgba8],
            alpha: true,
            icc: false,
            exif: false,
            xmp: false,
            dpi: false,
            text: false,
            animation: true,
            lossy: true,
            palette: false,
            binary_alpha: false,
            max_dimensions: limited,
        },
        Format::Jxl => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Gray8, ColorType::Rgb8, ColorType::Rgba8],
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
            max_dimensions: limited,
        },
        Format::Heic => FormatCaps {
            read: true,
            write: true,
            color_types: &[ColorType::Rgb8, ColorType::Rgba8],
            alpha: true,
            icc: true,
            exif: false,
            xmp: false,
            dpi: false,
            text: false,
            animation: false,
            lossy: true,
            palette: false,
            binary_alpha: false,
            max_dimensions: limited,
        },
    }
}

/// Predict the losses of encoding `surface` as `format` with default
/// encoding options, as a [`LossReport`].
pub fn fidelity_warnings(surface: &Surface, format: Format) -> LossReport {
    fidelity_warnings_with_metadata(surface, &SurfaceMetadata::default(), format)
}

/// Predict the losses of encoding `surface` and its optional `metadata`
/// sidecar as `format`, as a [`LossReport`].
pub fn fidelity_warnings_with_metadata(
    surface: &Surface,
    metadata: &SurfaceMetadata,
    format: Format,
) -> LossReport {
    eikopixel::fidelity_loss_report(surface, metadata, &caps(format))
}

/// The fidelity warnings for encoding `surface` and its optional `metadata`
/// sidecar as `format`, as structured [`FidelityWarning`] values.
pub fn fidelity_warning_list(
    surface: &Surface,
    metadata: &SurfaceMetadata,
    format: Format,
) -> Vec<FidelityWarning> {
    eikopixel::fidelity_warnings(surface, metadata, &caps(format))
}

/// Identify a format from the leading bytes of a file (magic numbers). TGA has
/// no magic and is recognised last by header plausibility.
pub fn detect(bytes: &[u8]) -> Option<Format> {
    let b = bytes;
    if b.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Some(Format::Png);
    }
    if b.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some(Format::Jpeg);
    }
    if b.starts_with(&[0xFF, 0x0A]) || b.starts_with(b"\0\0\0\x0cJXL \r\n\x87\n") {
        return Some(Format::Jxl);
    }
    if b.starts_with(b"II*\0")
        || b.starts_with(b"MM\0*")
        || b.starts_with(b"II+\0")
        || b.starts_with(b"MM\0+")
    {
        return Some(Format::Tiff);
    }
    if b.len() >= 12 && &b[0..4] == b"RIFF" && &b[8..12] == b"WEBP" {
        return Some(Format::Webp);
    }
    if b.starts_with(b"GIF87a") || b.starts_with(b"GIF89a") {
        return Some(Format::Gif);
    }
    if b.starts_with(b"qoif") {
        return Some(Format::Qoi);
    }
    if b.starts_with(b"DDS ") {
        return Some(Format::Dds);
    }
    if b.len() >= 12 && &b[4..8] == b"ftyp" {
        let prefix = &b[..b.len().min(4096)];
        if ftyp_brands(prefix).any(|brand| brand == b"avif" || brand == b"avis") {
            return Some(Format::Avif);
        }
        if ftyp_brands(prefix).any(|brand| {
            matches!(
                brand,
                b"heic"
                    | b"heix"
                    | b"heim"
                    | b"heis"
                    | b"hevc"
                    | b"hevx"
                    | b"mif1"
                    | b"msf1"
                    | b"miaf"
            )
        }) {
            return Some(Format::Heic);
        }
    }
    if b.len() >= 14 && b.starts_with(b"BM") {
        return Some(Format::Bmp);
    }
    if b.len() >= 3
        && b[0] == b'P'
        && matches!(b[1], b'1'..=b'7' | b'F' | b'f')
        && b[2].is_ascii_whitespace()
    {
        return Some(Format::Pnm);
    }
    if looks_like_tga(b) {
        return Some(Format::Tga);
    }
    None
}

/// The major brand and complete compatible brands in a leading ISO-BMFF
/// `ftyp` box, bounded to the prefix inspected.
fn ftyp_brands(prefix: &[u8]) -> impl Iterator<Item = &[u8]> {
    let brands: &[u8] = match prefix.get(..12) {
        Some(header) if &header[4..8] == b"ftyp" => {
            let size = u32::from_be_bytes([header[0], header[1], header[2], header[3]]) as usize;
            let end = size.max(12).min(prefix.len());
            &prefix[8..end]
        }
        _ => &[],
    };
    brands
        .chunks_exact(4)
        .enumerate()
        .filter(|(index, _)| *index != 1)
        .map(|(_, brand)| brand)
}

fn looks_like_tga(b: &[u8]) -> bool {
    if b.len() < 18 {
        return false;
    }
    if b.len() >= 26 && &b[b.len() - 18..] == b"TRUEVISION-XFILE.\0" {
        return true;
    }
    let cmap_type = b[1];
    let img_type = b[2];
    let cmap_len = u16::from_le_bytes([b[5], b[6]]);
    let cmap_depth = b[7];
    let w = u16::from_le_bytes([b[12], b[13]]);
    let h = u16::from_le_bytes([b[14], b[15]]);
    let depth = b[16];
    let desc = b[17];
    let type_ok = matches!(img_type, 1 | 2 | 3 | 9 | 10 | 11);
    let cmap_ok = match cmap_type {
        0 => cmap_len == 0 && cmap_depth == 0 && !matches!(img_type, 1 | 9),
        1 => matches!(img_type, 1 | 9) && cmap_len > 0 && matches!(cmap_depth, 15 | 16 | 24 | 32),
        _ => false,
    };
    let depth_ok = match img_type {
        1 | 9 => depth == 8,
        3 | 11 => matches!(depth, 8 | 16),
        _ => matches!(depth, 15 | 16 | 24 | 32),
    };
    type_ok && cmap_ok && depth_ok && w > 0 && h > 0 && desc & 0xC0 == 0
}
