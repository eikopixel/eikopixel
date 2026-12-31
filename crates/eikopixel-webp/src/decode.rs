//! WebP decoding into the eikopixel super-model.

use crate::loss;
use crate::{error::Error, Webp, MAX_DIMENSION, MAX_METADATA_BYTES};
use ::eikopixel::{IccProfile, LossReport};
use image_webp::{DecodingError, WebPDecoder};
use std::io::Cursor;

fn map_decoding_error(error: DecodingError) -> Error {
    match error {
        DecodingError::UnsupportedFeature(message) => {
            Error::Unsupported(format!("WebP feature is not supported: {message}"))
        }
        DecodingError::ImageTooLarge => {
            Error::LimitsExceeded("WebP image is too large".to_string())
        }
        DecodingError::MemoryLimitExceeded => {
            Error::LimitsExceeded("WebP chunk exceeds the memory limit".to_string())
        }
        other => Error::Format(format!("{other}")),
    }
}

/// Decode a static or animated WebP stream into the decoded-image model.
/// Animated streams yield their first frame.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Webp, Error> {
    let mut decoder = WebPDecoder::new(Cursor::new(bytes)).map_err(map_decoding_error)?;
    decoder.set_memory_limit(MAX_METADATA_BYTES as usize);

    let (width, height) = decoder.dimensions();
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(Error::LimitsExceeded(format!(
            "{width}x{height} exceeds the maximum {MAX_DIMENSION} pixels per side"
        )));
    }
    crate::validate_dimensions(width, height)?;

    let lossy = decoder.is_lossy();
    let animated = decoder.is_animated();
    let frames = decoder.num_frames();
    let has_alpha = decoder.has_alpha();

    let icc_profile = decoder
        .icc_profile()
        .map_err(map_decoding_error)?
        .map(IccProfile::new);
    let has_exif = decoder
        .exif_metadata()
        .map_err(map_decoding_error)?
        .is_some();
    let has_xmp = decoder
        .xmp_metadata()
        .map_err(map_decoding_error)?
        .is_some();

    let size = decoder
        .output_buffer_size()
        .ok_or_else(|| Error::LimitsExceeded("WebP output buffer size overflows".to_string()))?;
    let channels = if has_alpha { 4 } else { 3 };
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(channels))
        .ok_or_else(|| Error::LimitsExceeded("WebP pixel buffer size overflows".to_string()))?;
    if size != expected {
        return Err(Error::Format(format!(
            "WebP output buffer is {size} bytes, expected {expected}"
        )));
    }

    let mut pixels = vec![0u8; size];
    decoder
        .read_image(&mut pixels)
        .map_err(map_decoding_error)?;

    let mut report = LossReport::new();
    if lossy {
        report.push(format!(
            "{}: WebP lossy (VP8) compression; decoded pixels approximate the source image",
            loss::LOSSY_COMPRESSION
        ));
    }
    if animated {
        report.push(format!(
            "{}: animated WebP carries {frames} frame(s); only the first frame was decoded",
            loss::ANIMATION_FIRST_FRAME_ONLY
        ));
    }
    if has_exif || has_xmp {
        let mut present = Vec::new();
        if has_exif {
            present.push("EXIF");
        }
        if has_xmp {
            present.push("XMP");
        }
        report.push(format!(
            "{}: {} metadata are not carried by eikopixel::Surface",
            loss::METADATA_DROPPED,
            present.join("/")
        ));
    }

    Ok(Webp {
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
