//! AVIF decoding into the eikopixel super-model.

use crate::loss;
use crate::{error::Error, Avif, MAX_METADATA_BYTES};
use ::eikopixel::{IccProfile, LossReport};
use heifer::{FileKind, Options};

fn map_heifer_error(error: heifer::Error) -> Error {
    match error {
        heifer::Error::Unsupported(message) => Error::Unsupported(message),
        heifer::Error::Invalid(message) => Error::Format(message.to_string()),
        other => Error::Format(other.to_string()),
    }
}

/// Decode an AVIF stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Avif, Error> {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return Err(Error::Format(
            "ISO-BMFF ftyp box is missing (not an AVIF/HEIF stream)".to_string(),
        ));
    }

    let info = heifer::read_info(bytes).map_err(map_heifer_error)?;
    if matches!(info.kind, FileKind::Heic)
        || matches!(&info.major_brand.0, b"heic" | b"heix" | b"hevc" | b"hevx")
        || matches!(&info.item_type.0, b"hvc1" | b"hev1")
    {
        return Err(Error::Unsupported(format!(
            "HEVC-coded HEIF ({} brand, {} item) is not AVIF",
            info.major_brand, info.item_type
        )));
    }
    crate::validate_dimensions(info.width, info.height)?;

    if info.has_sequence && !info.has_primary_image {
        return Err(Error::Unsupported(
            "animated AVIF image sequences are not supported; only still AVIF images decode"
                .to_string(),
        ));
    }

    let options = Options::new()
        .with_max_pixels(crate::MAX_PIXELS)
        .with_max_threads(1);
    let image = heifer::decode_with_options(bytes, &options).map_err(map_heifer_error)?;

    let width = image.width;
    let height = image.height;
    crate::validate_dimensions(width, height)?;

    let bit_depth = image.bit_depth;
    if !(1..=16).contains(&bit_depth) {
        return Err(Error::Format(format!(
            "AVIF stream declares {bit_depth} bits per sample"
        )));
    }
    let pixels_in = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| Error::LimitsExceeded("decoded pixel buffer size overflows".to_string()))?;
    if image.data.len() != pixels_in {
        return Err(Error::Format(format!(
            "decoder produced {} samples for a {width}x{height} RGBA image (expected {pixels_in})",
            image.data.len()
        )));
    }

    let max = if bit_depth >= 16 {
        u32::from(u16::MAX)
    } else {
        (1u32 << bit_depth) - 1
    };
    let scale = |value: u16| -> u8 {
        if bit_depth <= 8 {
            value.min(255) as u8
        } else {
            ((u32::from(value) * 255 + max / 2) / max) as u8
        }
    };

    let has_alpha = image.has_alpha;
    let channels = if has_alpha { 4 } else { 3 };
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(channels))
        .ok_or_else(|| Error::LimitsExceeded("decoded pixel buffer size overflows".to_string()))?;
    let mut pixels = Vec::with_capacity(expected);
    for pixel in image.data.chunks_exact(4) {
        for &channel in &pixel[..channels] {
            pixels.push(scale(channel));
        }
    }
    debug_assert_eq!(pixels.len(), expected);

    let mut report = LossReport::new();
    report.push(format!(
        "{}: AVIF is a lossy format; decoded pixels approximate the source image",
        loss::LOSSY_COMPRESSION
    ));
    if info.has_sequence {
        report.push(format!(
            "{}: the file carries an image sequence; only its primary still image was decoded",
            loss::ANIMATION_FIRST_FRAME_ONLY
        ));
    }
    if bit_depth > 8 {
        report.push(format!(
            "{}: {bit_depth}-bit channels were reduced to 8-bit",
            loss::BIT_DEPTH_REDUCED
        ));
    }

    let mut icc_profile = None;
    if let Ok(metadata) = heifer::read_metadata(bytes) {
        if let Some(profile) = metadata.icc_profile {
            if profile.is_empty() {
                // An empty profile carries nothing; ignore it.
            } else if profile.len() <= MAX_METADATA_BYTES as usize {
                icc_profile = Some(IccProfile::new(profile));
            } else {
                report.push(format!(
                    "{}: ICC profile of {} bytes exceeds the {MAX_METADATA_BYTES}-byte limit",
                    loss::METADATA_DROPPED,
                    profile.len()
                ));
            }
        }
        if metadata.exif.is_some() || metadata.xmp.is_some() {
            let mut present = Vec::new();
            if metadata.exif.is_some() {
                present.push("EXIF");
            }
            if metadata.xmp.is_some() {
                present.push("XMP");
            }
            report.push(format!(
                "{}: {} metadata are not carried by eikopixel::Surface",
                loss::METADATA_DROPPED,
                present.join("/")
            ));
        }
    }

    Ok(Avif {
        width,
        height,
        color_type: if has_alpha {
            ::eikopixel::ColorType::Rgba8
        } else {
            ::eikopixel::ColorType::Rgb8
        },
        pixels,
        icc_profile,
        loss: report,
    })
}
