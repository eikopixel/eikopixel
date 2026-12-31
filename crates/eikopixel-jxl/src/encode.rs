//! JPEG XL encoding from an eikopixel surface.

use crate::loss;
use crate::{error::Error, EncodeOptions, MAX_EFFORT};
use ::eikopixel::{ColorType, LossReport, Surface};
use jixel::{EncodeConfig, Speed};
use std::borrow::Cow;

/// Packed input handed to the JPEG XL encoder.
enum EncoderInput<'a> {
    Rgb(Cow<'a, [u8]>),
    Rgba(Cow<'a, [u8]>),
    Gray(Cow<'a, [u8]>),
    GrayAlpha(Cow<'a, [u8]>),
}

fn high_bytes(pixels: &[u8], input_channels: usize, output_channels: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(pixels.len() / 2 / input_channels * output_channels);
    for pixel in pixels.chunks_exact(input_channels * 2) {
        for channel in 0..output_channels {
            out.push(pixel[channel * 2]);
        }
    }
    out
}

fn indexed_to_packed(surface: &Surface) -> Result<(Vec<u8>, bool), Error> {
    let indices = surface
        .indexed8_pixels()
        .map_err(|error| Error::InvalidSurface(error.to_string()))?;
    if surface.palette.is_empty() && !indices.is_empty() {
        return Err(Error::InvalidSurface(
            "indexed surface has pixels but an empty palette".to_string(),
        ));
    }
    let has_alpha = surface.palette.iter().any(|entry| entry.alpha != 255);
    let mut out = Vec::with_capacity(indices.len() * if has_alpha { 4 } else { 3 });
    for &index in indices {
        let entry = surface.palette.get(usize::from(index)).ok_or_else(|| {
            Error::InvalidSurface(format!(
                "indexed surface references palette entry {index} but the palette has {} entries",
                surface.palette.len()
            ))
        })?;
        out.extend_from_slice(&[entry.red, entry.green, entry.blue]);
        if has_alpha {
            out.push(entry.alpha);
        }
    }
    Ok((out, has_alpha))
}

fn cmyk_to_rgb(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 4 * 3);
    for pixel in data.chunks_exact(4) {
        let k = u16::from(pixel[3]);
        for channel in &pixel[..3] {
            let value = u16::from(255 - channel) * (255 - k) / 255;
            out.push(value as u8);
        }
    }
    out
}

fn prepare_input<'a>(
    surface: &'a Surface,
    report: &mut LossReport,
) -> Result<EncoderInput<'a>, Error> {
    match surface.color_type {
        ColorType::Rgb8 => Ok(EncoderInput::Rgb(Cow::Borrowed(
            surface
                .rgb8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?,
        ))),
        ColorType::Rgba8 => Ok(EncoderInput::Rgba(Cow::Borrowed(
            surface
                .rgba8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?,
        ))),
        ColorType::Gray8 => Ok(EncoderInput::Gray(Cow::Borrowed(
            surface
                .gray8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?,
        ))),
        ColorType::GrayAlpha8 => Ok(EncoderInput::GrayAlpha(Cow::Borrowed(
            surface
                .gray_alpha8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?,
        ))),
        ColorType::Rgb16 => {
            let data = surface
                .rgb16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput::Rgb(Cow::Owned(high_bytes(data, 3, 3))))
        }
        ColorType::Rgba16 => {
            let data = surface
                .rgba16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput::Rgba(Cow::Owned(high_bytes(data, 4, 4))))
        }
        ColorType::Gray16 => {
            let data = surface
                .gray16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput::Gray(Cow::Owned(high_bytes(data, 1, 1))))
        }
        ColorType::GrayAlpha16 => {
            let data = surface
                .gray_alpha16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput::GrayAlpha(Cow::Owned(high_bytes(data, 2, 2))))
        }
        ColorType::Indexed8 => {
            let (data, has_alpha) = indexed_to_packed(surface)?;
            Ok(if has_alpha {
                EncoderInput::Rgba(Cow::Owned(data))
            } else {
                EncoderInput::Rgb(Cow::Owned(data))
            })
        }
        ColorType::Cmyk8 => {
            let data = surface
                .cmyk8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: CMYK was converted to RGB",
                loss::COLORSPACE_CONVERTED
            ));
            Ok(EncoderInput::Rgb(Cow::Owned(cmyk_to_rgb(data))))
        }
    }
}

fn speed_for(effort: u8) -> Speed {
    match effort {
        0 => Speed::UltraFast,
        1 => Speed::Fastest,
        2 => Speed::Fast,
        3 => Speed::Medium,
        4 => Speed::MediumSlow,
        5 => Speed::Slow,
        _ => Speed::ExtraSlow,
    }
}

/// Encode a surface as a JPEG XL stream.
pub(crate) fn encode_surface(
    surface: &Surface,
    options: &EncodeOptions,
) -> Result<(Vec<u8>, LossReport), Error> {
    if !options.distance.is_finite() || options.distance < 0.0 {
        return Err(Error::Encode(format!(
            "distance {} must be a finite, non-negative number",
            options.distance
        )));
    }
    if options.effort > MAX_EFFORT {
        return Err(Error::Encode(format!(
            "effort {} is out of range (must be 0..={MAX_EFFORT})",
            options.effort
        )));
    }
    crate::validate_dimensions(surface.width, surface.height)?;

    let lossless = options.distance == 0.0;
    let mut report = LossReport::new();
    if !lossless {
        report.push(format!(
            "{}: JPEG XL lossy compression at distance {}",
            loss::LOSSY_COMPRESSION,
            options.distance
        ));
    }

    let input = prepare_input(surface, &mut report)?;
    if surface.icc_profile.is_some() {
        report.push(format!(
            "{}: the JPEG XL encoder does not embed ICC profiles; the profile was dropped",
            loss::METADATA_DROPPED
        ));
    }

    let config = EncodeConfig::default()
        .with_num_threads(1)
        .with_speed(speed_for(options.effort))
        .with_function_fields(false)
        .with_lossless(lossless)
        .with_distance(if lossless { 1.0 } else { options.distance });

    let width = surface.width as usize;
    let height = surface.height as usize;
    let bytes = match input {
        EncoderInput::Rgb(data) => jixel::encode_image(&data, width, height, &config),
        EncoderInput::Rgba(data) => jixel::encode_image_with_alpha(&data, width, height, &config),
        EncoderInput::Gray(data) => jixel::encode_image_gray(&data, width, height, &config),
        EncoderInput::GrayAlpha(data) => {
            jixel::encode_image_gray_alpha(&data, width, height, &config)
        }
    }
    .map_err(|error| Error::Encode(format!("{error}")))?;

    Ok((bytes, report))
}
