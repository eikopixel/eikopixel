//! AVIF encoding from an eikopixel surface.

use crate::loss;
use crate::{error::Error, EncodeOptions};
use ::eikopixel::{ColorType, LossReport, Surface};
use ravif::{BitDepth, Encoder, Img, RGB8, RGBA8};
use std::borrow::Cow;

/// Packed input handed to the AVIF encoder.
enum EncoderInput<'a> {
    Rgb(Cow<'a, [u8]>),
    Rgba(Cow<'a, [u8]>),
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

fn gray_to_rgb(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() * 3);
    for &value in data {
        out.extend_from_slice(&[value, value, value]);
    }
    out
}

fn gray_alpha_to_rgba(data: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(data.len() / 2 * 4);
    for pixel in data.chunks_exact(2) {
        out.extend_from_slice(&[pixel[0], pixel[0], pixel[0], pixel[1]]);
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
        ColorType::Gray8 => {
            let data = surface
                .gray8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            Ok(EncoderInput::Rgb(Cow::Owned(gray_to_rgb(data))))
        }
        ColorType::GrayAlpha8 => {
            let data = surface
                .gray_alpha8_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            Ok(EncoderInput::Rgba(Cow::Owned(gray_alpha_to_rgba(data))))
        }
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
            Ok(EncoderInput::Rgb(Cow::Owned(gray_to_rgb(&high_bytes(
                data, 1, 1,
            )))))
        }
        ColorType::GrayAlpha16 => {
            let data = surface
                .gray_alpha16_pixels()
                .map_err(|error| Error::InvalidSurface(error.to_string()))?;
            report.push(format!(
                "{}: 16-bit channels were reduced to 8-bit",
                loss::BIT_DEPTH_REDUCED
            ));
            Ok(EncoderInput::Rgba(Cow::Owned(gray_alpha_to_rgba(
                &high_bytes(data, 2, 2),
            ))))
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

fn base_encoder(options: &EncodeOptions) -> Encoder<'static> {
    Encoder::new()
        .with_quality(f32::from(options.quality))
        .with_alpha_quality(f32::from(options.alpha_quality))
        .with_speed(options.speed)
        .with_bit_depth(BitDepth::Eight)
        .with_num_threads(Some(1))
}

/// Encode a surface as an AVIF stream.
pub(crate) fn encode_surface(
    surface: &Surface,
    options: &EncodeOptions,
) -> Result<(Vec<u8>, LossReport), Error> {
    if !(1..=100).contains(&options.quality) {
        return Err(Error::Encode(format!(
            "quality {} is out of range (must be 1..=100)",
            options.quality
        )));
    }
    if !(1..=100).contains(&options.alpha_quality) {
        return Err(Error::Encode(format!(
            "alpha quality {} is out of range (must be 1..=100)",
            options.alpha_quality
        )));
    }
    if !(1..=10).contains(&options.speed) {
        return Err(Error::Encode(format!(
            "speed {} is out of range (must be 1..=10)",
            options.speed
        )));
    }
    crate::validate_dimensions(surface.width, surface.height)?;

    let mut report = LossReport::new();
    report.push(format!(
        "{}: AVIF is a lossy format (quality {}, speed {})",
        loss::LOSSY_COMPRESSION,
        options.quality,
        options.speed
    ));

    let input = prepare_input(surface, &mut report)?;
    if surface.icc_profile.is_some() {
        report.push(format!(
            "{}: the AVIF encoder does not embed ICC profiles; the profile was dropped",
            loss::METADATA_DROPPED
        ));
    }

    let width = surface.width as usize;
    let height = surface.height as usize;
    let encoder = base_encoder(options);
    let avif_file = match input {
        EncoderInput::Rgb(data) => {
            let pixels: Vec<RGB8> = data
                .chunks_exact(3)
                .map(|pixel| RGB8 {
                    r: pixel[0],
                    g: pixel[1],
                    b: pixel[2],
                })
                .collect();
            encoder
                .encode_rgb(Img::new(pixels.as_slice(), width, height))
                .map_err(|error| Error::Encode(format!("{error}")))?
                .avif_file
        }
        EncoderInput::Rgba(data) => {
            let pixels: Vec<RGBA8> = data
                .chunks_exact(4)
                .map(|pixel| RGBA8 {
                    r: pixel[0],
                    g: pixel[1],
                    b: pixel[2],
                    a: pixel[3],
                })
                .collect();
            encoder
                .encode_rgba(Img::new(pixels.as_slice(), width, height))
                .map_err(|error| Error::Encode(format!("{error}")))?
                .avif_file
        }
    };

    Ok((avif_file, report))
}
