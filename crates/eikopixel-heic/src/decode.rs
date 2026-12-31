//! HEIC decoding into the eikopixel super-model.

use crate::loss;
use crate::{error::Error, Heic, MAX_METADATA_BYTES};
use ::eikopixel::{IccProfile, LossReport};
use heifer::heifer_isobmff::boxes::{ColorInfo, Property};
use heifer::heifer_isobmff::HeifFile;
use heifer::{FileKind, Options};

fn map_heifer_error(error: heifer::Error) -> Error {
    match error {
        heifer::Error::Unsupported(message) => Error::Unsupported(message),
        heifer::Error::Invalid(message) => Error::Format(message.to_string()),
        other => Error::Format(other.to_string()),
    }
}

/// Whether the primary image is lossless GBR, signalled by an `nclx` property
/// with the identity matrix.
fn is_lossless_gbr(bytes: &[u8]) -> bool {
    let Ok(file) = HeifFile::parse(bytes) else {
        return false;
    };
    let Ok(properties) = file.item_properties(file.primary_id) else {
        return false;
    };
    for property in properties {
        if matches!(property, Property::Color(ColorInfo::Nclx { matrix: 0, .. })) {
            return true;
        }
    }
    false
}

/// Decode a HEIC stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Heic, Error> {
    if bytes.len() < 12 || &bytes[4..8] != b"ftyp" {
        return Err(Error::Format(
            "ISO-BMFF ftyp box is missing (not a HEIC/HEIF stream)".to_string(),
        ));
    }

    let info = heifer::read_info(bytes).map_err(map_heifer_error)?;
    if matches!(info.kind, FileKind::Avif)
        || matches!(&info.major_brand.0, b"avif" | b"avis")
        || matches!(&info.item_type.0, b"av01")
    {
        return Err(Error::Unsupported(format!(
            "AV1-coded AVIF ({} brand, {} item) is not HEIC; use eikopixel-avif",
            info.major_brand, info.item_type
        )));
    }
    crate::validate_dimensions(info.width, info.height)?;

    let options = Options::new()
        .with_max_pixels(crate::MAX_PIXELS)
        .with_max_threads(1);

    let mut report = LossReport::new();
    let (image, lossless) = if info.has_sequence {
        let frame_count = match heifer::read_sequence(bytes) {
            Ok(Some(sequence)) => sequence.frames.len(),
            _ => 0,
        };
        let image = if info.has_primary_image {
            heifer::decode_with_options(bytes, &options)
        } else {
            heifer::decode_sequence_frame_with_options(bytes, 0, &options)
        }
        .map_err(map_heifer_error)?;
        if frame_count > 1 {
            report.push(format!(
                "{}: the image sequence carries {frame_count} frames; only the first frame was decoded",
                loss::ANIMATION_FIRST_FRAME_ONLY
            ));
        }
        (image, false)
    } else {
        let lossless = is_lossless_gbr(bytes);
        let image = heifer::decode_with_options(bytes, &options).map_err(map_heifer_error)?;
        (image, lossless)
    };

    let width = image.width;
    let height = image.height;
    crate::validate_dimensions(width, height)?;

    let bit_depth = image.bit_depth;
    if !(1..=16).contains(&bit_depth) {
        return Err(Error::Format(format!(
            "HEIC stream declares {bit_depth} bits per sample"
        )));
    }
    let samples_in = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(4))
        .ok_or_else(|| Error::LimitsExceeded("decoded pixel buffer size overflows".to_string()))?;
    if image.data.len() != samples_in {
        return Err(Error::Format(format!(
            "decoder produced {} samples for a {width}x{height} RGBA image (expected {samples_in})",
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

    if !lossless {
        report.push(format!(
            "{}: HEIC lossy compression; decoded pixels approximate the source image",
            loss::LOSSY_COMPRESSION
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

    Ok(Heic {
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
