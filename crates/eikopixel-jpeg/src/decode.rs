//! JPEG decoding into the eikopixel super-model.

use crate::loss;
use crate::{error::Error, Jpeg, MAX_DIMENSION, MAX_METADATA_BYTES};
use ::eikopixel::{IccProfile, LossReport};
use zune_jpeg::errors::DecodeErrors;
use zune_jpeg::zune_core::bytestream::ZCursor;
use zune_jpeg::zune_core::colorspace::ColorSpace;
use zune_jpeg::zune_core::options::DecoderOptions;
use zune_jpeg::{JpegDecoder, SampleRatios};

fn map_decode_error(error: DecodeErrors) -> Error {
    match error {
        DecodeErrors::Unsupported(scheme) => {
            Error::Unsupported(format!("JPEG coding scheme is not supported: {scheme:?}"))
        }
        DecodeErrors::LargeDimensions(dimensions) => Error::LimitsExceeded(format!(
            "image declares {dimensions} pixels, above the configured maximum"
        )),
        other => Error::Format(format!("{other}")),
    }
}

fn chroma_label(ratio: SampleRatios) -> Option<String> {
    match ratio {
        SampleRatios::None => None,
        SampleRatios::HV => Some("4:2:0".to_string()),
        SampleRatios::H => Some("4:2:2".to_string()),
        SampleRatios::V => Some("4:4:0".to_string()),
        SampleRatios::Generic(h, v) => Some(format!("{h}x{v}")),
    }
}

fn base_options() -> DecoderOptions {
    DecoderOptions::new_safe()
        .set_max_width(MAX_DIMENSION as usize)
        .set_max_height(MAX_DIMENSION as usize)
        .set_strict_mode(true)
        .jpeg_set_max_scans(64)
        .jpeg_set_max_metadata_size(MAX_METADATA_BYTES as usize)
}

/// Decode a JPEG stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Jpeg, Error> {
    if bytes.len() < 2 || bytes[0] != 0xff || bytes[1] != 0xd8 {
        return Err(Error::Format(
            "JPEG start-of-image marker (FF D8) is missing".to_string(),
        ));
    }

    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(bytes), base_options());
    decoder.decode_headers().map_err(map_decode_error)?;

    let info = decoder
        .info()
        .ok_or_else(|| Error::Format("JPEG headers were not parsed".to_string()))?;
    let width = u32::from(info.width);
    let height = u32::from(info.height);
    crate::validate_dimensions(width, height)?;

    let components = usize::from(info.components);
    let (output_colorspace, color_type) = match components {
        1 => (ColorSpace::Luma, ::eikopixel::ColorType::Gray8),
        3 => (ColorSpace::RGB, ::eikopixel::ColorType::Rgb8),
        4 => (ColorSpace::CMYK, ::eikopixel::ColorType::Cmyk8),
        other => {
            return Err(Error::Unsupported(format!(
                "JPEG with {other} colour components is not supported"
            )));
        }
    };

    let options = base_options().jpeg_set_out_colorspace(output_colorspace);
    if output_colorspace != ColorSpace::RGB {
        decoder.set_options(options);
    }

    let icc_profile = decoder.icc_profile().map(IccProfile::new);
    let has_exif = decoder.exif().is_some();
    let has_xmp = decoder.xmp().is_some();
    let has_iptc = decoder.iptc().is_some();

    let pixels = decoder.decode().map_err(map_decode_error)?;

    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|pixels| pixels.checked_mul(color_type.channels()))
        .ok_or_else(|| Error::LimitsExceeded("decoded pixel buffer size overflows".to_string()))?;
    if pixels.len() != expected {
        return Err(Error::Format(format!(
            "decoder produced {} bytes for a {width}x{height} {} image (expected {expected})",
            pixels.len(),
            color_type.label()
        )));
    }

    let mut report = LossReport::new();
    report.push(format!(
        "{}: JPEG is a lossy format; decoded pixels approximate the source image",
        loss::LOSSY_COMPRESSION
    ));
    if components > 1 {
        if let Some(label) = chroma_label(info.sample_ratio) {
            report.push(format!(
                "{}: {label} chroma subsampling",
                loss::CHROMA_SUBSAMPLING
            ));
        }
    }
    if has_exif || has_xmp || has_iptc {
        let mut present = Vec::new();
        if has_exif {
            present.push("EXIF");
        }
        if has_xmp {
            present.push("XMP");
        }
        if has_iptc {
            present.push("IPTC");
        }
        report.push(format!(
            "{}: {} metadata are not carried by eikopixel::Surface",
            loss::METADATA_DROPPED,
            present.join("/")
        ));
    }

    Ok(Jpeg {
        width,
        height,
        color_type,
        pixels,
        icc_profile,
        loss: report,
    })
}
