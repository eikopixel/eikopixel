//! TIFF decoding into the eikopixel super-model.

use crate::loss;
use crate::{error::Error, Tiff, MAX_DECODE_BYTES, MAX_INTERMEDIATE_BYTES, MAX_METADATA_BYTES};
use ::eikopixel::{IccProfile, LossReport};
use std::io::Cursor;
use tiff::decoder::{Decoder, DecodingResult, Limits};
use tiff::tags::Tag;
use tiff::{ColorType, TiffError};

fn map_tiff_error(error: TiffError) -> Error {
    match &error {
        TiffError::UnsupportedError(_) => Error::Unsupported(format!("{error}")),
        TiffError::LimitsExceeded | TiffError::IntSizeError => {
            Error::LimitsExceeded(format!("{error}"))
        }
        TiffError::FormatError(_) => Error::Format(format!("{error}")),
        TiffError::IoError(_) | TiffError::UsageError(_) => Error::Format(format!("{error}")),
    }
}

fn high_bytes_u16(data: &[u16]) -> Vec<u8> {
    data.iter().map(|value| (value >> 8) as u8).collect()
}

fn check_len<T>(
    data: &[T],
    expected: usize,
    label: &str,
    width: u32,
    height: u32,
) -> Result<(), Error> {
    if data.len() != expected {
        return Err(Error::Format(format!(
            "decoded TIFF {label} image is {} bytes, expected {expected} for {width}x{height}",
            data.len()
        )));
    }
    Ok(())
}

/// Decode the first page of a TIFF stream into the decoded-image model.
pub(crate) fn decode_model(bytes: &[u8]) -> Result<Tiff, Error> {
    if bytes.len() < 8 {
        return Err(Error::Format(
            "TIFF stream is shorter than an 8-byte header".to_string(),
        ));
    }
    let decoder = Decoder::new(Cursor::new(bytes)).map_err(map_tiff_error)?;
    let mut limits = Limits::default();
    limits.decoding_buffer_size = MAX_DECODE_BYTES as usize;
    limits.ifd_value_size = MAX_METADATA_BYTES as usize;
    limits.intermediate_buffer_size = MAX_INTERMEDIATE_BYTES as usize;
    let mut decoder = decoder.with_limits(limits);

    let (width, height) = decoder.dimensions().map_err(map_tiff_error)?;
    crate::validate_dimensions(width, height)?;
    let color_type = decoder.colortype().map_err(map_tiff_error)?;
    let multi_page = decoder.more_images();
    // TIFF ExtraSamples: 1 = associated (premultiplied) alpha, 2 = unassociated.
    let associated_alpha = matches!(
        decoder.find_tag_unsigned_vec::<u16>(Tag::ExtraSamples),
        Ok(Some(samples)) if samples.first() == Some(&1)
    );

    let mut report = LossReport::new();
    let icc_profile = match decoder.find_tag(Tag::IccProfile) {
        Ok(Some(value)) => match value.into_u8_vec() {
            Ok(data) if !data.is_empty() => Some(IccProfile::new(data)),
            Ok(_) => None,
            Err(_) => {
                report.push(format!(
                    "{}: embedded ICC profile tag could not be decoded",
                    loss::METADATA_DROPPED
                ));
                None
            }
        },
        Ok(None) => None,
        Err(_) => {
            report.push(format!(
                "{}: embedded ICC profile tag could not be read",
                loss::METADATA_DROPPED
            ));
            None
        }
    };

    let decoded = decoder.read_image().map_err(map_tiff_error)?;
    let pixels = width as usize * height as usize;

    let (layout, pixels): (::eikopixel::ColorType, Vec<u8>) = match (color_type, decoded) {
        (ColorType::RGB(8), DecodingResult::U8(data)) => {
            check_len(&data, pixels * 3, "RGB-8", width, height)?;
            (::eikopixel::ColorType::Rgb8, data)
        }
        (ColorType::RGBA(8), DecodingResult::U8(data)) => {
            check_len(&data, pixels * 4, "RGBA-8", width, height)?;
            (::eikopixel::ColorType::Rgba8, data)
        }
        (ColorType::Gray(8), DecodingResult::U8(data)) => {
            check_len(&data, pixels, "gray-8", width, height)?;
            (::eikopixel::ColorType::Gray8, data)
        }
        (
            ColorType::Multiband {
                bit_depth: 8,
                num_samples: 2,
            },
            DecodingResult::U8(data),
        ) => {
            check_len(&data, pixels * 2, "gray+alpha-8", width, height)?;
            (::eikopixel::ColorType::GrayAlpha8, data)
        }
        (ColorType::CMYK(8), DecodingResult::U8(data)) => {
            check_len(&data, pixels * 4, "CMYK-8", width, height)?;
            (::eikopixel::ColorType::Cmyk8, data)
        }
        (ColorType::RGB(16), DecodingResult::U16(data)) => {
            check_len(&data, pixels * 3, "RGB-16", width, height)?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            (::eikopixel::ColorType::Rgb8, high_bytes_u16(&data))
        }
        (ColorType::RGBA(16), DecodingResult::U16(data)) => {
            check_len(&data, pixels * 4, "RGBA-16", width, height)?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            (::eikopixel::ColorType::Rgba8, high_bytes_u16(&data))
        }
        (ColorType::Gray(16), DecodingResult::U16(data)) => {
            check_len(&data, pixels, "gray-16", width, height)?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            (::eikopixel::ColorType::Gray8, high_bytes_u16(&data))
        }
        (
            ColorType::Multiband {
                bit_depth: 16,
                num_samples: 2,
            },
            DecodingResult::U16(data),
        ) => {
            check_len(&data, pixels * 2, "gray+alpha-16", width, height)?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            (::eikopixel::ColorType::GrayAlpha8, high_bytes_u16(&data))
        }
        (ColorType::CMYK(16), DecodingResult::U16(data)) => {
            check_len(&data, pixels * 4, "CMYK-16", width, height)?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            (::eikopixel::ColorType::Cmyk8, high_bytes_u16(&data))
        }
        (other, _) => {
            return Err(Error::Unsupported(format!(
                "TIFF colour type {other:?} is not supported (8-bit or 16-bit RGB/RGBA/gray/gray+alpha/CMYK)"
            )));
        }
    };

    if multi_page {
        report.push(format!(
            "{}: TIFF carries additional pages; only the first page was decoded",
            loss::MULTI_PAGE_FIRST_PAGE_ONLY
        ));
    }
    if associated_alpha {
        report.push(format!(
            "{}: associated (premultiplied) alpha samples are passed through without unpremultiplication",
            loss::ASSOCIATED_ALPHA
        ));
    }

    Ok(Tiff {
        width,
        height,
        color_type: layout,
        pixels,
        icc_profile,
        loss: report,
    })
}
